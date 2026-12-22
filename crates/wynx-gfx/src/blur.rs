use bytemuck::{Pod, Zeroable};
use wgpu::util::DeviceExt;

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct BlurUniform {
    texel_size: [f32; 2],
    offset: f32,
    _pad: f32,
}

struct MipTarget {
    width: u32,
    height: u32,
    _tex: wgpu::Texture,
    view: wgpu::TextureView,
    uniform_buf: wgpu::Buffer,
    src_bg: wgpu::BindGroup,
}

/// 4-level Dual-Kawase downsample/upsample pyramid generating wide, artifact-free frosted blur.
pub struct DualKawasePyramid {
    down_pipeline: wgpu::RenderPipeline,
    up_pipeline: wgpu::RenderPipeline,
    bgl: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    format: wgpu::TextureFormat,
    down_mips: Vec<MipTarget>,
    up_mips: Vec<MipTarget>,
}

impl DualKawasePyramid {
    pub fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        width: u32,
        height: u32,
        scene_view: &wgpu::TextureView,
    ) -> Self {
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("wynx_kawase_sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });

        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("wynx_kawase_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });

        let pl_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("wynx_kawase_pl_layout"),
            bind_group_layouts: &[&bgl],
            push_constant_ranges: &[],
        });

        let down_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("kawase_down_shader"),
            source: wgpu::ShaderSource::Wgsl(
                include_str!("../../../assets/shaders/kawase_down.wgsl").into(),
            ),
        });
        let up_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("kawase_up_shader"),
            source: wgpu::ShaderSource::Wgsl(
                include_str!("../../../assets/shaders/kawase_up.wgsl").into(),
            ),
        });

        let down_pipeline = create_fullscreen_pipeline(device, &pl_layout, &down_shader, format, "kawase_down");
        let up_pipeline = create_fullscreen_pipeline(device, &pl_layout, &up_shader, format, "kawase_up");

        let mut pyramid = Self {
            down_pipeline,
            up_pipeline,
            bgl,
            sampler,
            format,
            down_mips: Vec::new(),
            up_mips: Vec::new(),
        };
        pyramid.rebuild(device, width, height, scene_view);
        pyramid
    }

    pub fn rebuild(
        &mut self,
        device: &wgpu::Device,
        width: u32,
        height: u32,
        scene_view: &wgpu::TextureView,
    ) {
        self.down_mips.clear();
        self.up_mips.clear();

        // 4 downsample levels: 1/2, 1/4, 1/8, 1/16
        let mut dims = [(0u32, 0u32); 4];
        let mut w = width.max(2);
        let mut h = height.max(2);
        for d in &mut dims {
            w = (w / 2).max(1);
            h = (h / 2).max(1);
            *d = (w, h);
        }

        let mut prev_view: Option<&wgpu::TextureView> = None;
        for (idx, &(mw, mh)) in dims.iter().enumerate() {
            let (tex, view) = create_rt(device, mw, mh, self.format, &format!("kawase_down_{idx}"));
            let src_w = if idx == 0 { width } else { dims[idx - 1].0 };
            let src_h = if idx == 0 { height } else { dims[idx - 1].1 };
            let ubuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("kawase_down_ubuf"),
                contents: bytemuck::bytes_of(&BlurUniform {
                    texel_size: [1.0 / src_w.max(1) as f32, 1.0 / src_h.max(1) as f32],
                    offset: 1.0,
                    _pad: 0.0,
                }),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            });
            let src_ref = prev_view.unwrap_or(scene_view);
            let src_bg = self.make_bg(device, src_ref, &ubuf);
            self.down_mips.push(MipTarget {
                width: mw,
                height: mh,
                _tex: tex,
                view,
                uniform_buf: ubuf,
                src_bg,
            });
            prev_view = Some(&self.down_mips.last().unwrap().view);
        }

        // 3 upsample levels: 1/8 (from down[3]), 1/4 (from up[0]), 1/2 (from up[1])
        let up_dims = [dims[2], dims[1], dims[0]];
        let up_src_dims = [dims[3], dims[2], dims[1]];
        for idx in 0..3 {
            let (mw, mh) = up_dims[idx];
            let (sw, sh) = up_src_dims[idx];
            let (tex, view) = create_rt(device, mw, mh, self.format, &format!("kawase_up_{idx}"));
            let ubuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("kawase_up_ubuf"),
                contents: bytemuck::bytes_of(&BlurUniform {
                    texel_size: [1.0 / sw.max(1) as f32, 1.0 / sh.max(1) as f32],
                    offset: 1.0,
                    _pad: 0.0,
                }),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            });
            let src_ref = if idx == 0 {
                &self.down_mips[3].view
            } else {
                &self.up_mips[idx - 1].view
            };
            let src_bg = self.make_bg(device, src_ref, &ubuf);
            self.up_mips.push(MipTarget {
                width: mw,
                height: mh,
                _tex: tex,
                view,
                uniform_buf: ubuf,
                src_bg,
            });
        }
    }

    /// Executes the downsample + upsample blur pyramid and returns the final blurred `TextureView`.
    pub fn execute<'a>(
        &'a self,
        encoder: &mut wgpu::CommandEncoder,
        queue: &wgpu::Queue,
        blur_offset: f32,
        active_levels: usize,
        scene_view: &'a wgpu::TextureView,
    ) -> &'a wgpu::TextureView {
        self.execute_split(
            encoder,
            queue,
            blur_offset,
            blur_offset,
            active_levels,
            scene_view,
        )
    }

    /// Executes the downsample + upsample blur pyramid using `first_offset` for level 1 and
    /// `rest_offset` for deeper frosted blur levels.
    pub fn execute_split<'a>(
        &'a self,
        encoder: &mut wgpu::CommandEncoder,
        queue: &wgpu::Queue,
        first_offset: f32,
        rest_offset: f32,
        active_levels: usize,
        scene_view: &'a wgpu::TextureView,
    ) -> &'a wgpu::TextureView {
        let levels = active_levels.min(4);
        if levels == 0 || self.down_mips.len() < 4 || self.up_mips.len() < 3 {
            return scene_view;
        }

        // Update offsets dynamically for live blur slider tuning.
        for (i, mip) in self.down_mips.iter().take(levels).enumerate() {
            let src_w = if i == 0 {
                mip.width * 2
            } else {
                self.down_mips[i - 1].width
            };
            let src_h = if i == 0 {
                mip.height * 2
            } else {
                self.down_mips[i - 1].height
            };
            let level_offset = if i == 0 { first_offset } else { rest_offset };
            queue.write_buffer(
                &mip.uniform_buf,
                0,
                bytemuck::bytes_of(&BlurUniform {
                    texel_size: [1.0 / src_w.max(1) as f32, 1.0 / src_h.max(1) as f32],
                    offset: level_offset,
                    _pad: 0.0,
                }),
            );
            run_pass(encoder, &mip.view, &self.down_pipeline, &mip.src_bg, "kawase_down");
        }

        if levels < 4 {
            return &self.down_mips[levels - 1].view;
        }

        for (i, mip) in self.up_mips.iter().enumerate() {
            let (sw, sh) = if i == 0 {
                (self.down_mips[3].width, self.down_mips[3].height)
            } else {
                (self.up_mips[i - 1].width, self.up_mips[i - 1].height)
            };
            queue.write_buffer(
                &mip.uniform_buf,
                0,
                bytemuck::bytes_of(&BlurUniform {
                    texel_size: [1.0 / sw.max(1) as f32, 1.0 / sh.max(1) as f32],
                    offset: rest_offset,
                    _pad: 0.0,
                }),
            );
            run_pass(encoder, &mip.view, &self.up_pipeline, &mip.src_bg, "kawase_up");
        }

        &self.up_mips.last().unwrap().view
    }

    pub fn output_view(&self) -> Option<&wgpu::TextureView> {
        self.up_mips.last().map(|m| &m.view)
    }

    pub fn view_for_levels<'a>(
        &'a self,
        levels: usize,
        scene_view: &'a wgpu::TextureView,
    ) -> &'a wgpu::TextureView {
        match levels.min(4) {
            0 => scene_view,
            l @ 1..=3 if self.down_mips.len() >= l => &self.down_mips[l - 1].view,
            _ => self.output_view().unwrap_or(scene_view),
        }
    }

    fn make_bg(
        &self,
        device: &wgpu::Device,
        src: &wgpu::TextureView,
        ubuf: &wgpu::Buffer,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("wynx_kawase_bg"),
            layout: &self.bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(src),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: ubuf.as_entire_binding(),
                },
            ],
        })
    }
}

fn run_pass(
    encoder: &mut wgpu::CommandEncoder,
    target: &wgpu::TextureView,
    pipeline: &wgpu::RenderPipeline,
    bg: &wgpu::BindGroup,
    label: &str,
) {
    let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(label),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: target,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        occlusion_query_set: None,
        timestamp_writes: None,
    });
    rpass.set_pipeline(pipeline);
    rpass.set_bind_group(0, bg, &[]);
    rpass.draw(0..3, 0..1);
}

fn create_rt(
    device: &wgpu::Device,
    width: u32,
    height: u32,
    format: wgpu::TextureFormat,
    label: &str,
) -> (wgpu::Texture, wgpu::TextureView) {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
    (tex, view)
}

fn create_fullscreen_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    module: &wgpu::ShaderModule,
    format: wgpu::TextureFormat,
    label: &str,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module,
            entry_point: Some("vs_main"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some("fs_main"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview: None,
        cache: None,
    })
}
