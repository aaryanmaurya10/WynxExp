use std::sync::Arc;
use std::time::Instant;

use anyhow::{Context, Result};
use bytemuck::{Pod, Zeroable};
use glyphon::{
    Attrs, Buffer as TextBuffer, Cache as GlyphonCache, Color as GlyphonColor, Family, FontSystem,
    Metrics, Resolution, Shaping, SwashCache, TextArea, TextAtlas, TextBounds, TextRenderer,
    Viewport, Weight,
};
use wgpu::util::DeviceExt;
use winit::window::Window;

use crate::atlas::IconAtlas;
use crate::blur::DualKawasePyramid;

/// Rounded rectangle UI primitive rendered via SDF fragment shader.
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct RectInstance {
    pub rect: [f32; 4],
    pub fill: [f32; 4],
    pub border: [f32; 4],
    pub params: [f32; 4], // [radius, border_width, 0, 0]
}

impl RectInstance {
    #[must_use]
    pub fn new(x: f32, y: f32, w: f32, h: f32, radius: f32, fill: [f32; 4]) -> Self {
        Self {
            rect: [x, y, w, h],
            fill,
            border: [0.0; 4],
            params: [radius, 0.0, 0.0, 0.0],
        }
    }

    #[must_use]
    pub fn with_border(mut self, border: [f32; 4], width: f32) -> Self {
        self.border = border;
        self.params[1] = width;
        self
    }

    #[must_use]
    pub fn with_glow_border(mut self, border: [f32; 4], width: f32) -> Self {
        self.border = border;
        self.params[1] = width;
        self.params[2] = 1.0;
        self
    }
}

/// Analytical soft drop shadow behind a floating glass panel.
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct ShadowInstance {
    pub rect: [f32; 4],
    pub color: [f32; 4],
    pub params: [f32; 4], // [radius, sigma, offset_x, offset_y]
}

impl ShadowInstance {
    #[must_use]
    pub fn new(
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        sigma: f32,
        offset_y: f32,
        alpha: f32,
    ) -> Self {
        Self {
            rect: [x, y, w, h],
            color: [0.0, 0.0, 0.0, alpha],
            params: [radius, sigma, 0.0, offset_y],
        }
    }
}

/// Liquid Glass panel rendered via SDF bevel refraction, Dual-Kawase backdrop blur,
/// chromatic aberration, and directional 1px specular rim highlights.
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct GlassPanelInstance {
    pub rect: [f32; 4],
    pub tint: [f32; 4],   // [r, g, b, tint_opacity]
    pub params: [f32; 4], // [radius, bevel_width, refract_px, blur_mix]
    pub optics: [f32; 4], // [chromatic_aberration_px, specular_brightness, contrast_boost, noise_amount]
}

impl GlassPanelInstance {
    #[must_use]
    pub fn new(x: f32, y: f32, w: f32, h: f32, radius: f32, tint: [f32; 4]) -> Self {
        Self {
            rect: [x, y, w, h],
            tint,
            params: [radius, 14.0, 14.0, 0.92],
            optics: [1.6, 0.34, 1.06, 0.008],
        }
    }
}

/// Crisp geometric 1.5px-stroke vector icon rendered via SDF fragment shader.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum VectorGlyph {
    Back = 0,
    Forward = 1,
    Up = 2,
    Close = 3,
    Minimize = 4,
    Maximize = 5,
    Plus = 6,
    Search = 7,
    Inspector = 8,
    Sliders = 9,
    Undo = 10,
    Redo = 11,
    Folder = 12,
    Drive = 13,
    Cut = 14,
    Copy = 15,
    Paste = 16,
    Rename = 17,
    Trash = 18,
    PathLink = 19,
    Info = 20,
    Share = 21,
    Filter = 22,
    Sort = 23,
    Menu = 24,
    Home = 25,
    Pin = 26,
    File = 27,
    Downloads = 28,
    Documents = 29,
    Eye = 30,
    EyeOff = 31,
    Refresh = 32,
    ViewExtraLarge = 33,
    ViewLarge = 34,
    ViewMedium = 35,
    ViewSmall = 36,
    ViewList = 37,
    ViewDetails = 38,
    ViewTiles = 39,
    ViewContent = 40,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct VectorIconInstance {
    pub rect: [f32; 4],
    pub color: [f32; 4],
    pub params: [f32; 4], // [kind_id, stroke_px, 0, 0]
}

impl VectorIconInstance {
    #[must_use]
    pub fn new(x: f32, y: f32, size: f32, glyph: VectorGlyph, color: [f32; 4]) -> Self {
        Self {
            rect: [x, y, size, size],
            color,
            params: [glyph as u32 as f32, 1.5, 0.0, 0.0],
        }
    }
}

/// Textured icon/thumbnail quad referencing a slot in [`IconAtlas`].
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct IconInstance {
    pub rect: [f32; 4],
    pub uv_rect: [f32; 4],
    pub tint: [f32; 4],
}

/// Crisp text span prepared for either the scene pass or foreground glass overlay pass.
#[derive(Debug, Clone)]
pub struct TextSpan {
    pub text: String,
    pub x: f32,
    pub y: f32,
    pub max_w: f32,
    pub max_h: f32,
    pub font_size: f32,
    pub line_height: f32,
    pub color: [u8; 4],
    pub bold: bool,
}

/// Per-frame optical & ambient backdrop configuration.
#[derive(Debug, Clone, Copy)]
pub struct GlassRenderConfig {
    pub blur_offset: f32,
    pub blur_levels: usize,
    pub ambient_top: [f32; 4],
    pub ambient_bottom: [f32; 4],
    pub ambient_glow_a: [f32; 4],
    pub ambient_glow_b: [f32; 4],
    pub bg_anim: [f32; 4],
    pub bg_ripple: [f32; 4],
    pub bg_image_dim: f32,
    pub border_glow_strength: f32,
    pub border_glow_a: [f32; 4],
    pub border_glow_b: [f32; 4],
}

impl Default for GlassRenderConfig {
    fn default() -> Self {
        Self {
            blur_offset: 1.25,
            blur_levels: 4,
            ambient_top: [0.078, 0.078, 0.084, 1.0],
            ambient_bottom: [0.068, 0.068, 0.073, 1.0],
            ambient_glow_a: [0.0, 0.0, 0.0, 0.0],
            ambient_glow_b: [0.0, 0.0, 0.0, 0.0],
            bg_anim: [0.0, 0.5, 0.5, 0.0],
            bg_ripple: [0.5, 0.5, 99.0, 1.0],
            bg_image_dim: 0.34,
            border_glow_strength: 0.0,
            border_glow_a: [0.23, 0.51, 0.96, 1.0],
            border_glow_b: [0.54, 0.36, 0.96, 1.0],
        }
    }
}

/// Multi-layer GPU draw list split into Scene (refracted background & scrollable rows)
/// and Foreground (shadows, Liquid Glass panels, crisp UI controls & text).
#[derive(Debug, Default)]
pub struct FrameDrawList {
    pub glass_cfg: GlassRenderConfig,
    pub scene_rects: Vec<RectInstance>,
    pub scene_icons: Vec<IconInstance>,
    pub scene_texts: Vec<TextSpan>,

    pub shadows: Vec<ShadowInstance>,
    pub glass_panels: Vec<GlassPanelInstance>,

    pub fg_rects: Vec<RectInstance>,
    pub fg_icons: Vec<IconInstance>,
    pub brand_logo: Option<IconInstance>,
    pub fg_vector_icons: Vec<VectorIconInstance>,
    pub fg_texts: Vec<TextSpan>,

    pub overlay_glass_panels: Vec<GlassPanelInstance>,
    pub overlay_rects: Vec<RectInstance>,
    pub overlay_vector_icons: Vec<VectorIconInstance>,
    pub overlay_texts: Vec<TextSpan>,
    /// When `> 0.0`, composites and blurs the entire main UI window behind the overlay layer
    /// (used for the centered Spotlight Finder backdrop blur).
    pub overlay_blur_strength: f32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct GlobalsUniform {
    screen_size: [f32; 2],
    anim_time: f32,
    border_glow_strength: f32,
    border_glow_a: [f32; 4],
    border_glow_b: [f32; 4],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct AmbientUniform {
    top_color: [f32; 4],
    bottom_color: [f32; 4],
    glow_a: [f32; 4],
    glow_b: [f32; 4],
    anim: [f32; 4],
    ripple: [f32; 4],
    img_info: [f32; 4],
}

/// 4-pass `wgpu` + `glyphon` Liquid Glass compositor:
/// 1. SceneRT (ambient mesh + scrollable rows + scene text)
/// 2. Dual-Kawase blur pyramid (`BlurPyramid`)
/// 3. Swapchain: blit SceneRT -> analytical shadows -> SDF Liquid Glass panels
/// 4. Foreground crisp UI rects, icons, and `glyphon` text
pub struct GfxRenderer {
    surface: wgpu::Surface<'static>,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    pub swapchain_supports_transparency: bool,
    pub rolling_frame_ms: f64,

    globals_buf: wgpu::Buffer,
    globals_bg: wgpu::BindGroup,

    ambient_buf: wgpu::Buffer,
    ambient_bgl: wgpu::BindGroupLayout,
    ambient_bg: wgpu::BindGroup,
    ambient_pipeline: wgpu::RenderPipeline,
    bg_tex: wgpu::Texture,
    has_bg_image: bool,
    bg_image_size: (u32, u32),

    scene_tex: wgpu::Texture,
    scene_view: wgpu::TextureView,
    composite_tex: wgpu::Texture,
    composite_view: wgpu::TextureView,
    blit_bgl: wgpu::BindGroupLayout,
    blit_bg: wgpu::BindGroup,
    overlay_blit_bgs: [wgpu::BindGroup; 5],
    blit_pipeline: wgpu::RenderPipeline,
    linear_sampler: wgpu::Sampler,

    blur_pyramid: DualKawasePyramid,

    glass_bgl: wgpu::BindGroupLayout,
    glass_bgs: [wgpu::BindGroup; 5],
    glass_pipeline: wgpu::RenderPipeline,
    glass_vbuf: wgpu::Buffer,
    glass_cap: usize,
    overlay_glass_vbuf: wgpu::Buffer,
    overlay_glass_cap: usize,

    shadow_pipeline: wgpu::RenderPipeline,
    shadow_vbuf: wgpu::Buffer,
    shadow_cap: usize,

    rect_pipeline: wgpu::RenderPipeline,
    scene_rect_vbuf: wgpu::Buffer,
    scene_rect_cap: usize,
    fg_rect_vbuf: wgpu::Buffer,
    fg_rect_cap: usize,
    overlay_rect_vbuf: wgpu::Buffer,
    overlay_rect_cap: usize,

    icon_pipeline: wgpu::RenderPipeline,
    atlas_bgl: wgpu::BindGroupLayout,
    scene_icon_vbuf: wgpu::Buffer,
    scene_icon_cap: usize,
    fg_icon_vbuf: wgpu::Buffer,
    fg_icon_cap: usize,
    brand_logo_vbuf: wgpu::Buffer,
    brand_logo_bg: wgpu::BindGroup,
    brand_logo_ready: bool,
    pub icon_atlas: IconAtlas,

    vector_icon_pipeline: wgpu::RenderPipeline,
    fg_vector_vbuf: wgpu::Buffer,
    fg_vector_cap: usize,
    overlay_vector_vbuf: wgpu::Buffer,
    overlay_vector_cap: usize,

    font_system: FontSystem,
    bg_font_rx: Option<std::sync::mpsc::Receiver<FontSystem>>,
    swash_cache: SwashCache,
    _glyphon_cache: GlyphonCache,
    text_atlas: TextAtlas,
    text_viewport: Viewport,
    scene_text_renderer: TextRenderer,
    fg_text_renderer: TextRenderer,
    overlay_text_renderer: TextRenderer,
    scene_text_buffers: Vec<TextBuffer>,
    fg_text_buffers: Vec<TextBuffer>,
    overlay_text_buffers: Vec<TextBuffer>,
    scene_text_meta: Vec<CachedTextMeta>,
    fg_text_meta: Vec<CachedTextMeta>,
    overlay_text_meta: Vec<CachedTextMeta>,
    text_viewport_dirty: bool,
    frame_counter: u64,
}

#[derive(Clone, PartialEq)]
struct CachedTextMeta {
    text: String,
    x: f32,
    y: f32,
    max_w: f32,
    max_h: f32,
    font_size: f32,
    line_height: f32,
    color: [u8; 4],
    bold: bool,
}

impl CachedTextMeta {
    fn from_span(s: &TextSpan) -> Self {
        Self {
            text: s.text.clone(),
            x: s.x,
            y: s.y,
            max_w: s.max_w,
            max_h: s.max_h,
            font_size: s.font_size,
            line_height: s.line_height,
            color: s.color,
            bold: s.bold,
        }
    }
}

impl GfxRenderer {
    pub fn new(window: Arc<Window>) -> Result<Self> {
        let size = window.inner_size();
        let (surface, adapter, device, queue) = init_wgpu_backend(&window, wgpu::Backends::DX12)
            .or_else(|_| init_wgpu_backend(&window, wgpu::Backends::PRIMARY))?;

        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(wgpu::TextureFormat::is_srgb)
            .unwrap_or(caps.formats[0]);

        let present_mode = if caps.present_modes.contains(&wgpu::PresentMode::Fifo) {
            wgpu::PresentMode::Fifo
        } else {
            wgpu::PresentMode::AutoVsync
        };

        let (alpha_mode, swapchain_supports_transparency) =
            if caps.alpha_modes.contains(&wgpu::CompositeAlphaMode::Opaque) {
                (wgpu::CompositeAlphaMode::Opaque, false)
            } else {
                (caps.alpha_modes[0], false)
            };

        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode,
            alpha_mode,
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&device, &config);
        tracing::info!(
            backend = ?adapter.get_info().backend,
            adapter = %adapter.get_info().name,
            ?format,
            ?alpha_mode,
            available_alpha_modes = ?caps.alpha_modes,
            swapchain_supports_transparency,
            "wgpu surface configured"
        );

        let globals_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("wynx_globals"),
            contents: bytemuck::bytes_of(&GlobalsUniform {
                screen_size: [config.width as f32, config.height as f32],
                anim_time: 0.0,
                border_glow_strength: 0.0,
                border_glow_a: [0.23, 0.51, 0.96, 1.0],
                border_glow_b: [0.54, 0.36, 0.96, 1.0],
            }),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });

        let globals_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("wynx_globals_bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        let globals_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("wynx_globals_bg"),
            layout: &globals_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: globals_buf.as_entire_binding(),
            }],
        });

        let linear_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("wynx_linear_sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });

        // Ambient backdrop pipeline + custom background texture binding
        let def_cfg = GlassRenderConfig::default();
        let init_aspect = config.width as f32 / config.height.max(1) as f32;
        let ambient_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("wynx_ambient_buf"),
            contents: bytemuck::bytes_of(&AmbientUniform {
                top_color: def_cfg.ambient_top,
                bottom_color: def_cfg.ambient_bottom,
                glow_a: def_cfg.ambient_glow_a,
                glow_b: def_cfg.ambient_glow_b,
                anim: def_cfg.bg_anim,
                ripple: def_cfg.bg_ripple,
                img_info: [0.0, init_aspect, def_cfg.bg_image_dim, init_aspect],
            }),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let (bg_tex, bg_view) = create_solid_bg_texture(&device, &queue, 1, 1, &[20, 20, 24, 255]);
        let ambient_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("wynx_ambient_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let ambient_bg = make_ambient_bg(&device, &ambient_bgl, &ambient_buf, &bg_view, &linear_sampler);
        let ambient_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ambient_bg_shader"),
            source: wgpu::ShaderSource::Wgsl(
                include_str!("../../../assets/shaders/ambient_bg.wgsl").into(),
            ),
        });
        let ambient_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ambient_pl"),
            bind_group_layouts: &[&ambient_bgl],
            push_constant_ranges: &[],
        });
        let ambient_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("ambient_pipeline"),
            layout: Some(&ambient_pl),
            vertex: wgpu::VertexState {
                module: &ambient_shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &ambient_shader,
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
        });

        let (scene_tex, scene_view) = create_scene_rt(&device, config.width, config.height, format);
        let (composite_tex, composite_view) =
            create_scene_rt(&device, config.width, config.height, format);

        let blit_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("wynx_blit_bgl"),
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
            ],
        });
        let blit_bg = make_blit_bg(&device, &blit_bgl, &scene_view, &linear_sampler);
        let blit_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("blit_shader"),
            source: wgpu::ShaderSource::Wgsl(
                include_str!("../../../assets/shaders/blit.wgsl").into(),
            ),
        });
        let blit_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("blit_pl"),
            bind_group_layouts: &[&blit_bgl],
            push_constant_ranges: &[],
        });
        let blit_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("blit_pipeline"),
            layout: Some(&blit_pl),
            vertex: wgpu::VertexState {
                module: &blit_shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &blit_shader,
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
        });

        let blur_pyramid =
            DualKawasePyramid::new(&device, format, config.width, config.height, &scene_view);
        let overlay_blit_bgs = make_blit_bg_levels(
            &device,
            &blit_bgl,
            &scene_view,
            &blur_pyramid,
            &linear_sampler,
        );

        // Liquid Glass SDF pipeline
        let glass_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("wynx_glass_bgl"),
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
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let glass_bgs = make_glass_bg_levels(
            &device,
            &glass_bgl,
            &scene_view,
            &blur_pyramid,
            &linear_sampler,
        );
        let glass_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("liquid_glass_shader"),
            source: wgpu::ShaderSource::Wgsl(
                include_str!("../../../assets/shaders/liquid_glass.wgsl").into(),
            ),
        });
        let glass_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("glass_pl"),
            bind_group_layouts: &[&globals_bgl, &glass_bgl],
            push_constant_ranges: &[],
        });
        let alpha_blend = wgpu::BlendState::ALPHA_BLENDING;
        let glass_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("liquid_glass_pipeline"),
            layout: Some(&glass_pl),
            vertex: wgpu::VertexState {
                module: &glass_shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<GlassPanelInstance>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &wgpu::vertex_attr_array![
                        0 => Float32x4,
                        1 => Float32x4,
                        2 => Float32x4,
                        3 => Float32x4
                    ],
                }],
            },
            fragment: Some(wgpu::FragmentState {
                module: &glass_shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(alpha_blend),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        // Analytical drop-shadow pipeline
        let shadow_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("glass_shadow_shader"),
            source: wgpu::ShaderSource::Wgsl(
                include_str!("../../../assets/shaders/glass_shadow.wgsl").into(),
            ),
        });
        let shadow_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("shadow_pl"),
            bind_group_layouts: &[&globals_bgl],
            push_constant_ranges: &[],
        });
        let shadow_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("glass_shadow_pipeline"),
            layout: Some(&shadow_pl),
            vertex: wgpu::VertexState {
                module: &shadow_shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<ShadowInstance>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &wgpu::vertex_attr_array![
                        0 => Float32x4,
                        1 => Float32x4,
                        2 => Float32x4
                    ],
                }],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shadow_shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(alpha_blend),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        let rect_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rect_sdf_shader"),
            source: wgpu::ShaderSource::Wgsl(
                include_str!("../../../assets/shaders/rect_sdf.wgsl").into(),
            ),
        });
        let rect_pl_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("rect_pl_layout"),
            bind_group_layouts: &[&globals_bgl],
            push_constant_ranges: &[],
        });
        let rect_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("rect_sdf_pipeline"),
            layout: Some(&rect_pl_layout),
            vertex: wgpu::VertexState {
                module: &rect_shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<RectInstance>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &wgpu::vertex_attr_array![
                        0 => Float32x4,
                        1 => Float32x4,
                        2 => Float32x4,
                        3 => Float32x4
                    ],
                }],
            },
            fragment: Some(wgpu::FragmentState {
                module: &rect_shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(alpha_blend),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        let atlas_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("wynx_atlas_bgl"),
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
            ],
        });
        let icon_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("icon_quad_shader"),
            source: wgpu::ShaderSource::Wgsl(
                include_str!("../../../assets/shaders/icon_quad.wgsl").into(),
            ),
        });
        let icon_pl_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("icon_pl_layout"),
            bind_group_layouts: &[&globals_bgl, &atlas_bgl],
            push_constant_ranges: &[],
        });
        let icon_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("icon_quad_pipeline"),
            layout: Some(&icon_pl_layout),
            vertex: wgpu::VertexState {
                module: &icon_shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<IconInstance>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &wgpu::vertex_attr_array![
                        0 => Float32x4,
                        1 => Float32x4,
                        2 => Float32x4
                    ],
                }],
            },
            fragment: Some(wgpu::FragmentState {
                module: &icon_shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(alpha_blend),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        let vector_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("vector_icon_shader"),
            source: wgpu::ShaderSource::Wgsl(
                include_str!("../../../assets/shaders/vector_icon.wgsl").into(),
            ),
        });
        let vector_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("vector_pl"),
            bind_group_layouts: &[&globals_bgl],
            push_constant_ranges: &[],
        });
        let vector_icon_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("vector_icon_pipeline"),
            layout: Some(&vector_pl),
            vertex: wgpu::VertexState {
                module: &vector_shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<VectorIconInstance>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &wgpu::vertex_attr_array![
                        0 => Float32x4,
                        1 => Float32x4,
                        2 => Float32x4
                    ],
                }],
            },
            fragment: Some(wgpu::FragmentState {
                module: &vector_shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(alpha_blend),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        let glass_cap = 64usize;
        let glass_vbuf = create_instance_vbuf::<GlassPanelInstance>(&device, glass_cap, "glass_vbuf");
        let overlay_glass_cap = 16usize;
        let overlay_glass_vbuf =
            create_instance_vbuf::<GlassPanelInstance>(&device, overlay_glass_cap, "overlay_glass_vbuf");
        let shadow_cap = 64usize;
        let shadow_vbuf = create_instance_vbuf::<ShadowInstance>(&device, shadow_cap, "shadow_vbuf");
        let scene_rect_cap = 2048usize;
        let scene_rect_vbuf =
            create_instance_vbuf::<RectInstance>(&device, scene_rect_cap, "scene_rect_vbuf");
        let fg_rect_cap = 1024usize;
        let fg_rect_vbuf =
            create_instance_vbuf::<RectInstance>(&device, fg_rect_cap, "fg_rect_vbuf");
        let overlay_rect_cap = 512usize;
        let overlay_rect_vbuf =
            create_instance_vbuf::<RectInstance>(&device, overlay_rect_cap, "overlay_rect_vbuf");
        let scene_icon_cap = 512usize;
        let scene_icon_vbuf =
            create_instance_vbuf::<IconInstance>(&device, scene_icon_cap, "scene_icon_vbuf");
        let fg_icon_cap = 256usize;
        let fg_icon_vbuf =
            create_instance_vbuf::<IconInstance>(&device, fg_icon_cap, "fg_icon_vbuf");
        let fg_vector_cap = 256usize;
        let fg_vector_vbuf =
            create_instance_vbuf::<VectorIconInstance>(&device, fg_vector_cap, "fg_vector_vbuf");
        let overlay_vector_cap = 128usize;
        let overlay_vector_vbuf = create_instance_vbuf::<VectorIconInstance>(
            &device,
            overlay_vector_cap,
            "overlay_vector_vbuf",
        );

        let icon_atlas = IconAtlas::new(&device, &atlas_bgl);
        let brand_logo_vbuf =
            create_instance_vbuf::<IconInstance>(&device, 1, "brand_logo_vbuf");
        let brand_logo_bg = make_srgb_icon_bg(&device, &queue, &atlas_bgl, &linear_sampler, 1, 1, &[0, 0, 0, 0]);

        let (font_system, used_fast_fonts) = build_fast_startup_font_system();
        let bg_font_rx = if used_fast_fonts {
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::Builder::new()
                .name("wynx-fontdb-warm".into())
                .spawn(move || {
                    let full_fs = FontSystem::new();
                    let _ = tx.send(full_fs);
                })
                .ok();
            Some(rx)
        } else {
            None
        };
        let swash_cache = SwashCache::new();
        let glyphon_cache = GlyphonCache::new(&device);
        let mut text_atlas = TextAtlas::new(&device, &queue, &glyphon_cache, format);
        let mut text_viewport = Viewport::new(&device, &glyphon_cache);
        text_viewport.update(
            &queue,
            Resolution {
                width: config.width,
                height: config.height,
            },
        );
        let scene_text_renderer = TextRenderer::new(
            &mut text_atlas,
            &device,
            wgpu::MultisampleState::default(),
            None,
        );
        let fg_text_renderer = TextRenderer::new(
            &mut text_atlas,
            &device,
            wgpu::MultisampleState::default(),
            None,
        );
        let overlay_text_renderer = TextRenderer::new(
            &mut text_atlas,
            &device,
            wgpu::MultisampleState::default(),
            None,
        );

        Ok(Self {
            surface,
            device,
            queue,
            config,
            swapchain_supports_transparency,
            rolling_frame_ms: 0.0,
            globals_buf,
            globals_bg,
            ambient_buf,
            ambient_bgl,
            ambient_bg,
            ambient_pipeline,
            bg_tex,
            has_bg_image: false,
            bg_image_size: (1, 1),
            scene_tex,
            scene_view,
            composite_tex,
            composite_view,
            blit_bgl,
            blit_bg,
            overlay_blit_bgs,
            blit_pipeline,
            linear_sampler,
            blur_pyramid,
            glass_bgl,
            glass_bgs,
            glass_pipeline,
            glass_vbuf,
            glass_cap,
            overlay_glass_vbuf,
            overlay_glass_cap,
            shadow_pipeline,
            shadow_vbuf,
            shadow_cap,
            rect_pipeline,
            scene_rect_vbuf,
            scene_rect_cap,
            fg_rect_vbuf,
            fg_rect_cap,
            overlay_rect_vbuf,
            overlay_rect_cap,
            icon_pipeline,
            atlas_bgl,
            scene_icon_vbuf,
            scene_icon_cap,
            fg_icon_vbuf,
            fg_icon_cap,
            brand_logo_vbuf,
            brand_logo_bg,
            brand_logo_ready: false,
            icon_atlas,
            vector_icon_pipeline,
            fg_vector_vbuf,
            fg_vector_cap,
            overlay_vector_vbuf,
            overlay_vector_cap,
            font_system,
            bg_font_rx,
            swash_cache,
            _glyphon_cache: glyphon_cache,
            text_atlas,
            text_viewport,
            scene_text_renderer,
            fg_text_renderer,
            overlay_text_renderer,
            scene_text_buffers: Vec::new(),
            fg_text_buffers: Vec::new(),
            overlay_text_buffers: Vec::new(),
            scene_text_meta: Vec::new(),
            fg_text_meta: Vec::new(),
            overlay_text_meta: Vec::new(),
            text_viewport_dirty: true,
            frame_counter: 0,
        })
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.device, &self.config);
        self.queue.write_buffer(
            &self.globals_buf,
            0,
            bytemuck::bytes_of(&GlobalsUniform {
                screen_size: [width as f32, height as f32],
                anim_time: 0.0,
                border_glow_strength: 0.0,
                border_glow_a: [0.23, 0.51, 0.96, 1.0],
                border_glow_b: [0.54, 0.36, 0.96, 1.0],
            }),
        );
        self.text_viewport
            .update(&self.queue, Resolution { width, height });
        self.text_viewport_dirty = true;

        let (scene_tex, scene_view) =
            create_scene_rt(&self.device, width, height, self.config.format);
        let (composite_tex, composite_view) =
            create_scene_rt(&self.device, width, height, self.config.format);
        self.scene_tex = scene_tex;
        self.scene_view = scene_view;
        self.composite_tex = composite_tex;
        self.composite_view = composite_view;
        self.blit_bg = make_blit_bg(&self.device, &self.blit_bgl, &self.scene_view, &self.linear_sampler);
        self.blur_pyramid
            .rebuild(&self.device, width, height, &self.scene_view);
        self.overlay_blit_bgs = make_blit_bg_levels(
            &self.device,
            &self.blit_bgl,
            &self.scene_view,
            &self.blur_pyramid,
            &self.linear_sampler,
        );
        self.glass_bgs = make_glass_bg_levels(
            &self.device,
            &self.glass_bgl,
            &self.scene_view,
            &self.blur_pyramid,
            &self.linear_sampler,
        );
    }

    pub fn size(&self) -> (u32, u32) {
        (self.config.width, self.config.height)
    }

    pub fn measure_text_width(
        &mut self,
        text: &str,
        font_size: f32,
        line_height: f32,
        bold: bool,
    ) -> f32 {
        if text.is_empty() {
            return 0.0;
        }
        let mut buf = TextBuffer::new(&mut self.font_system, Metrics::new(font_size, line_height));
        buf.set_size(&mut self.font_system, Some(4096.0), Some(line_height * 2.0));
        let attrs = Attrs::new()
            .family(Family::SansSerif)
            .weight(if bold {
                Weight::SEMIBOLD
            } else {
                Weight::NORMAL
            });
        buf.set_text(&mut self.font_system, text, attrs, Shaping::Basic);
        buf.shape_until_scroll(&mut self.font_system, false);
        buf.layout_runs()
            .map(|r| {
                let last_end = r.glyphs.last().map_or(0.0, |g| g.x + g.w);
                r.line_w.max(last_end)
            })
            .fold(0.0_f32, f32::max)
    }

    pub fn set_background_image(&mut self, width: u32, height: u32, rgba: &[u8]) {
        if width == 0 || height == 0 || rgba.len() < (width * height * 4) as usize {
            return;
        }
        let (tex, view) = create_solid_bg_texture(&self.device, &self.queue, width, height, rgba);
        self.bg_tex = tex;
        self.has_bg_image = true;
        self.bg_image_size = (width, height);
        self.ambient_bg = make_ambient_bg(
            &self.device,
            &self.ambient_bgl,
            &self.ambient_buf,
            &view,
            &self.linear_sampler,
        );
    }

    pub fn clear_background_image(&mut self) {
        let (tex, view) =
            create_solid_bg_texture(&self.device, &self.queue, 1, 1, &[20, 20, 24, 255]);
        self.bg_tex = tex;
        self.has_bg_image = false;
        self.bg_image_size = (1, 1);
        self.ambient_bg = make_ambient_bg(
            &self.device,
            &self.ambient_bgl,
            &self.ambient_buf,
            &view,
            &self.linear_sampler,
        );
    }

    pub fn ensure_brand_logo(&mut self, build: impl FnOnce() -> (u32, u32, Vec<u8>)) {
        if self.brand_logo_ready {
            return;
        }
        let (w, h, rgba) = build();
        if w > 0 && h > 0 && rgba.len() >= (w * h * 4) as usize {
            self.brand_logo_bg = make_srgb_icon_bg(
                &self.device,
                &self.queue,
                &self.atlas_bgl,
                &self.linear_sampler,
                w,
                h,
                &rgba,
            );
            self.brand_logo_ready = true;
        }
    }

    pub fn render(&mut self, frame_list: &FrameDrawList) -> Result<()> {
        let t_start = Instant::now();

        if let Some(rx) = &self.bg_font_rx {
            if let Ok(full_fs) = rx.try_recv() {
                self.font_system = full_fs;
                self.scene_text_buffers.clear();
                self.fg_text_buffers.clear();
                self.overlay_text_buffers.clear();
                self.scene_text_meta.clear();
                self.fg_text_meta.clear();
                self.overlay_text_meta.clear();
                self.text_viewport_dirty = true;
                self.bg_font_rx = None;
            }
        }

        let screen_aspect = self.config.width as f32 / self.config.height.max(1) as f32;
        let img_aspect = self.bg_image_size.0 as f32 / self.bg_image_size.1.max(1) as f32;
        self.queue.write_buffer(
            &self.globals_buf,
            0,
            bytemuck::bytes_of(&GlobalsUniform {
                screen_size: [self.config.width as f32, self.config.height as f32],
                anim_time: frame_list.glass_cfg.bg_anim[0],
                border_glow_strength: frame_list.glass_cfg.border_glow_strength,
                border_glow_a: frame_list.glass_cfg.border_glow_a,
                border_glow_b: frame_list.glass_cfg.border_glow_b,
            }),
        );
        self.queue.write_buffer(
            &self.ambient_buf,
            0,
            bytemuck::bytes_of(&AmbientUniform {
                top_color: frame_list.glass_cfg.ambient_top,
                bottom_color: frame_list.glass_cfg.ambient_bottom,
                glow_a: frame_list.glass_cfg.ambient_glow_a,
                glow_b: frame_list.glass_cfg.ambient_glow_b,
                anim: frame_list.glass_cfg.bg_anim,
                ripple: frame_list.glass_cfg.bg_ripple,
                img_info: [
                    if self.has_bg_image { 1.0 } else { 0.0 },
                    screen_aspect / img_aspect.max(0.01),
                    frame_list.glass_cfg.bg_image_dim,
                    screen_aspect,
                ],
            }),
        );

        upload_instances(
            &self.device,
            &self.queue,
            &mut self.scene_rect_vbuf,
            &mut self.scene_rect_cap,
            &frame_list.scene_rects,
            "scene_rect_vbuf",
        );
        upload_instances(
            &self.device,
            &self.queue,
            &mut self.scene_icon_vbuf,
            &mut self.scene_icon_cap,
            &frame_list.scene_icons,
            "scene_icon_vbuf",
        );
        upload_instances(
            &self.device,
            &self.queue,
            &mut self.shadow_vbuf,
            &mut self.shadow_cap,
            &frame_list.shadows,
            "shadow_vbuf",
        );
        upload_instances(
            &self.device,
            &self.queue,
            &mut self.glass_vbuf,
            &mut self.glass_cap,
            &frame_list.glass_panels,
            "glass_vbuf",
        );
        upload_instances(
            &self.device,
            &self.queue,
            &mut self.fg_rect_vbuf,
            &mut self.fg_rect_cap,
            &frame_list.fg_rects,
            "fg_rect_vbuf",
        );
        upload_instances(
            &self.device,
            &self.queue,
            &mut self.fg_icon_vbuf,
            &mut self.fg_icon_cap,
            &frame_list.fg_icons,
            "fg_icon_vbuf",
        );
        if let Some(logo) = frame_list.brand_logo {
            self.queue
                .write_buffer(&self.brand_logo_vbuf, 0, bytemuck::bytes_of(&logo));
        }
        upload_instances(
            &self.device,
            &self.queue,
            &mut self.fg_vector_vbuf,
            &mut self.fg_vector_cap,
            &frame_list.fg_vector_icons,
            "fg_vector_vbuf",
        );
        upload_instances(
            &self.device,
            &self.queue,
            &mut self.overlay_glass_vbuf,
            &mut self.overlay_glass_cap,
            &frame_list.overlay_glass_panels,
            "overlay_glass_vbuf",
        );
        upload_instances(
            &self.device,
            &self.queue,
            &mut self.overlay_rect_vbuf,
            &mut self.overlay_rect_cap,
            &frame_list.overlay_rects,
            "overlay_rect_vbuf",
        );
        upload_instances(
            &self.device,
            &self.queue,
            &mut self.overlay_vector_vbuf,
            &mut self.overlay_vector_cap,
            &frame_list.overlay_vector_icons,
            "overlay_vector_vbuf",
        );

        // Prepare Scene, Foreground, and Overlay text into the shared atlas (skip shaping/upload when unchanged).
        let scene_changed = prepare_text_layer(
            &self.device,
            &self.queue,
            &mut self.font_system,
            &mut self.text_atlas,
            &self.text_viewport,
            &mut self.swash_cache,
            &mut self.scene_text_renderer,
            &mut self.scene_text_buffers,
            &mut self.scene_text_meta,
            &frame_list.scene_texts,
            self.text_viewport_dirty,
        )?;
        let fg_changed = prepare_text_layer(
            &self.device,
            &self.queue,
            &mut self.font_system,
            &mut self.text_atlas,
            &self.text_viewport,
            &mut self.swash_cache,
            &mut self.fg_text_renderer,
            &mut self.fg_text_buffers,
            &mut self.fg_text_meta,
            &frame_list.fg_texts,
            self.text_viewport_dirty,
        )?;
        let overlay_changed = prepare_text_layer(
            &self.device,
            &self.queue,
            &mut self.font_system,
            &mut self.text_atlas,
            &self.text_viewport,
            &mut self.swash_cache,
            &mut self.overlay_text_renderer,
            &mut self.overlay_text_buffers,
            &mut self.overlay_text_meta,
            &frame_list.overlay_texts,
            self.text_viewport_dirty,
        )?;
        self.text_viewport_dirty = false;

        let frame = match self.surface.get_current_texture() {
            Ok(f) => f,
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                self.surface.configure(&self.device, &self.config);
                return Ok(());
            }
            Err(err) => return Err(err).context("surface acquire failed"),
        };

        let swap_view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("wynx_liquid_glass_encoder"),
            });

        // PASS 1: SceneRT (ambient gradient + scrollable virtualized file rows & icons)
        {
            let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("wynx_scene_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.scene_view,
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

            rpass.set_pipeline(&self.ambient_pipeline);
            rpass.set_bind_group(0, &self.ambient_bg, &[]);
            rpass.draw(0..3, 0..1);

            if !frame_list.scene_rects.is_empty() {
                rpass.set_pipeline(&self.rect_pipeline);
                rpass.set_bind_group(0, &self.globals_bg, &[]);
                rpass.set_vertex_buffer(0, self.scene_rect_vbuf.slice(..));
                rpass.draw(0..6, 0..frame_list.scene_rects.len() as u32);
            }

            if !frame_list.scene_icons.is_empty() {
                rpass.set_pipeline(&self.icon_pipeline);
                rpass.set_bind_group(0, &self.globals_bg, &[]);
                rpass.set_bind_group(1, &self.icon_atlas.bind_group, &[]);
                rpass.set_vertex_buffer(0, self.scene_icon_vbuf.slice(..));
                rpass.draw(0..6, 0..frame_list.scene_icons.len() as u32);
            }

            if !frame_list.scene_texts.is_empty() {
                self.scene_text_renderer
                    .render(&self.text_atlas, &self.text_viewport, &mut rpass)
                    .context("scene glyphon render failed")?;
            }
        }

        // PASS 2: Dual-Kawase Blur Pyramid (uses pre-built per-level bind groups)
        let finder_blur = frame_list.overlay_blur_strength.clamp(0.0, 1.0);
        let active_blur_idx = if frame_list.glass_panels.is_empty() {
            0
        } else if finder_blur > 0.001 {
            frame_list.glass_cfg.blur_levels.clamp(1, 4)
        } else {
            frame_list.glass_cfg.blur_levels.min(4)
        };
        if active_blur_idx > 0 {
            let _ = self.blur_pyramid.execute(
                &mut encoder,
                &self.queue,
                frame_list.glass_cfg.blur_offset,
                active_blur_idx,
                &self.scene_view,
            );
        }

        // PASS 3 & 4: Composite Scene + Shadows + Glass + FG (either directly to swapchain, or to
        // `composite_view` -> full-window blur -> `swap_view` when the centered Finder is blurring everything).
        if finder_blur > 0.001 {
            {
                let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("wynx_finder_preblur_pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &self.composite_view,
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
                self.encode_app_layers(&mut rpass, frame_list, active_blur_idx)?;
            }

            encoder.copy_texture_to_texture(
                wgpu::ImageCopyTexture {
                    texture: &self.composite_tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::ImageCopyTexture {
                    texture: &self.scene_tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::Extent3d {
                    width: self.config.width.max(1),
                    height: self.config.height.max(1),
                    depth_or_array_layers: 1,
                },
            );

            let bg_blur_idx = if finder_blur > 0.12 { 1 } else { 0 };
            let _ = self.blur_pyramid.execute_split(
                &mut encoder,
                &self.queue,
                0.0,
                frame_list.glass_cfg.blur_offset.max(1.4),
                3,
                &self.scene_view,
            );

            {
                let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("wynx_finder_overlay_pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &swap_view,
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
                rpass.set_pipeline(&self.blit_pipeline);
                rpass.set_bind_group(0, &self.overlay_blit_bgs[bg_blur_idx], &[]);
                rpass.draw(0..3, 0..1);
                self.encode_overlay_layers(&mut rpass, frame_list, 3)?;
            }
        } else {
            let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("wynx_composite_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &swap_view,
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
            self.encode_app_layers(&mut rpass, frame_list, active_blur_idx)?;
            self.encode_overlay_layers(&mut rpass, frame_list, active_blur_idx)?;
        }

        self.queue.submit(std::iter::once(encoder.finish()));
        frame.present();
        self.frame_counter = self.frame_counter.wrapping_add(1);
        if (scene_changed || fg_changed || overlay_changed)
            && self.frame_counter.is_multiple_of(60)
        {
            self.text_atlas.trim();
        }

        let dt_ms = t_start.elapsed().as_secs_f64() * 1000.0;
        self.rolling_frame_ms = if self.rolling_frame_ms <= 0.0 {
            dt_ms
        } else {
            0.15 * dt_ms + 0.85 * self.rolling_frame_ms
        };
        Ok(())
    }

    fn encode_app_layers<'a>(
        &'a self,
        rpass: &mut wgpu::RenderPass<'a>,
        frame_list: &FrameDrawList,
        active_blur_idx: usize,
    ) -> Result<()> {
        rpass.set_pipeline(&self.blit_pipeline);
        rpass.set_bind_group(0, &self.blit_bg, &[]);
        rpass.draw(0..3, 0..1);

        if !frame_list.shadows.is_empty() {
            rpass.set_pipeline(&self.shadow_pipeline);
            rpass.set_bind_group(0, &self.globals_bg, &[]);
            rpass.set_vertex_buffer(0, self.shadow_vbuf.slice(..));
            rpass.draw(0..6, 0..frame_list.shadows.len() as u32);
        }

        if !frame_list.glass_panels.is_empty() {
            rpass.set_pipeline(&self.glass_pipeline);
            rpass.set_bind_group(0, &self.globals_bg, &[]);
            rpass.set_bind_group(1, &self.glass_bgs[active_blur_idx], &[]);
            rpass.set_vertex_buffer(0, self.glass_vbuf.slice(..));
            rpass.draw(0..6, 0..frame_list.glass_panels.len() as u32);
        }

        if !frame_list.fg_rects.is_empty() {
            rpass.set_pipeline(&self.rect_pipeline);
            rpass.set_bind_group(0, &self.globals_bg, &[]);
            rpass.set_vertex_buffer(0, self.fg_rect_vbuf.slice(..));
            rpass.draw(0..6, 0..frame_list.fg_rects.len() as u32);
        }

        if !frame_list.fg_icons.is_empty() {
            rpass.set_pipeline(&self.icon_pipeline);
            rpass.set_bind_group(0, &self.globals_bg, &[]);
            rpass.set_bind_group(1, &self.icon_atlas.bind_group, &[]);
            rpass.set_vertex_buffer(0, self.fg_icon_vbuf.slice(..));
            rpass.draw(0..6, 0..frame_list.fg_icons.len() as u32);
        }

        if frame_list.brand_logo.is_some() && self.brand_logo_ready {
            rpass.set_pipeline(&self.icon_pipeline);
            rpass.set_bind_group(0, &self.globals_bg, &[]);
            rpass.set_bind_group(1, &self.brand_logo_bg, &[]);
            rpass.set_vertex_buffer(0, self.brand_logo_vbuf.slice(..));
            rpass.draw(0..6, 0..1);
        }

        if !frame_list.fg_vector_icons.is_empty() {
            rpass.set_pipeline(&self.vector_icon_pipeline);
            rpass.set_bind_group(0, &self.globals_bg, &[]);
            rpass.set_vertex_buffer(0, self.fg_vector_vbuf.slice(..));
            rpass.draw(0..6, 0..frame_list.fg_vector_icons.len() as u32);
        }

        if !frame_list.fg_texts.is_empty() {
            self.fg_text_renderer
                .render(&self.text_atlas, &self.text_viewport, rpass)
                .context("fg glyphon render failed")?;
        }
        Ok(())
    }

    fn encode_overlay_layers<'a>(
        &'a self,
        rpass: &mut wgpu::RenderPass<'a>,
        frame_list: &FrameDrawList,
        overlay_blur_idx: usize,
    ) -> Result<()> {
        if !frame_list.overlay_glass_panels.is_empty() {
            rpass.set_pipeline(&self.glass_pipeline);
            rpass.set_bind_group(0, &self.globals_bg, &[]);
            rpass.set_bind_group(1, &self.glass_bgs[overlay_blur_idx], &[]);
            rpass.set_vertex_buffer(0, self.overlay_glass_vbuf.slice(..));
            rpass.draw(0..6, 0..frame_list.overlay_glass_panels.len() as u32);
        }

        if !frame_list.overlay_rects.is_empty() {
            rpass.set_pipeline(&self.rect_pipeline);
            rpass.set_bind_group(0, &self.globals_bg, &[]);
            rpass.set_vertex_buffer(0, self.overlay_rect_vbuf.slice(..));
            rpass.draw(0..6, 0..frame_list.overlay_rects.len() as u32);
        }

        if !frame_list.overlay_vector_icons.is_empty() {
            rpass.set_pipeline(&self.vector_icon_pipeline);
            rpass.set_bind_group(0, &self.globals_bg, &[]);
            rpass.set_vertex_buffer(0, self.overlay_vector_vbuf.slice(..));
            rpass.draw(0..6, 0..frame_list.overlay_vector_icons.len() as u32);
        }

        if !frame_list.overlay_texts.is_empty() {
            self.overlay_text_renderer
                .render(&self.text_atlas, &self.text_viewport, rpass)
                .context("overlay glyphon render failed")?;
        }
        Ok(())
    }
}

#[allow(clippy::too_many_arguments)]
fn prepare_text_layer(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    font_system: &mut FontSystem,
    text_atlas: &mut TextAtlas,
    viewport: &Viewport,
    swash_cache: &mut SwashCache,
    renderer: &mut TextRenderer,
    buffers: &mut Vec<TextBuffer>,
    meta: &mut Vec<CachedTextMeta>,
    spans: &[TextSpan],
    viewport_dirty: bool,
) -> Result<bool> {
    if spans.is_empty() {
        if meta.is_empty() {
            return Ok(false);
        }
        meta.clear();
        renderer
            .prepare(
                device,
                queue,
                font_system,
                text_atlas,
                viewport,
                std::iter::empty(),
                swash_cache,
            )
            .context("glyphon prepare failed")?;
        return Ok(true);
    }

    while buffers.len() < spans.len() {
        buffers.push(TextBuffer::new(font_system, Metrics::new(14.0, 20.0)));
    }
    let mut dirty = viewport_dirty || meta.len() != spans.len();
    for (i, span) in spans.iter().enumerate() {
        let same_shape = meta.get(i).is_some_and(|m| {
            m.text == span.text
                && (m.max_w - span.max_w).abs() < 0.25
                && (m.max_h - span.max_h).abs() < 0.25
                && (m.font_size - span.font_size).abs() < 0.01
                && (m.line_height - span.line_height).abs() < 0.01
                && m.bold == span.bold
        });
        let same_layout = same_shape
            && meta.get(i).is_some_and(|m| {
                (m.x - span.x).abs() < 0.1
                    && (m.y - span.y).abs() < 0.1
                    && m.color == span.color
            });
        if same_layout {
            continue;
        }
        dirty = true;
        let next_meta = CachedTextMeta::from_span(span);
        if i < meta.len() {
            meta[i] = next_meta;
        } else {
            meta.push(next_meta);
        }
        if !same_shape {
            let buf = &mut buffers[i];
            buf.set_metrics(font_system, Metrics::new(span.font_size, span.line_height));
            buf.set_size(font_system, Some(span.max_w), Some(span.max_h));
            let attrs = Attrs::new()
                .family(Family::SansSerif)
                .weight(if span.bold {
                    Weight::SEMIBOLD
                } else {
                    Weight::NORMAL
                });
            buf.set_text(font_system, &span.text, attrs, Shaping::Basic);
            buf.shape_until_scroll(font_system, false);
        }
    }
    if meta.len() > spans.len() {
        meta.truncate(spans.len());
    }
    if !dirty {
        return Ok(false);
    }

    let areas: Vec<TextArea<'_>> = spans
        .iter()
        .enumerate()
        .map(|(i, span)| TextArea {
            buffer: &buffers[i],
            left: span.x,
            top: span.y,
            scale: 1.0,
            bounds: TextBounds {
                left: span.x as i32,
                top: span.y as i32,
                right: (span.x + span.max_w) as i32,
                bottom: (span.y + span.max_h) as i32,
            },
            default_color: GlyphonColor::rgba(
                span.color[0],
                span.color[1],
                span.color[2],
                span.color[3],
            ),
            custom_glyphs: &[],
        })
        .collect();

    renderer
        .prepare(
            device,
            queue,
            font_system,
            text_atlas,
            viewport,
            areas,
            swash_cache,
        )
        .context("glyphon prepare failed")?;
    Ok(dirty)
}

fn create_instance_vbuf<T>(device: &wgpu::Device, cap: usize, label: &str) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: (cap * std::mem::size_of::<T>()) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn upload_instances<T: Pod>(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    buf: &mut wgpu::Buffer,
    cap: &mut usize,
    items: &[T],
    label: &str,
) {
    if items.is_empty() {
        return;
    }
    if items.len() > *cap {
        *cap = items.len().next_power_of_two();
        *buf = create_instance_vbuf::<T>(device, *cap, label);
    }
    queue.write_buffer(buf, 0, bytemuck::cast_slice(items));
}

fn create_solid_bg_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    width: u32,
    height: u32,
    rgba: &[u8],
) -> (wgpu::Texture, wgpu::TextureView) {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("wynx_custom_bg_tex"),
        size: wgpu::Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        wgpu::ImageCopyTexture {
            texture: &tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        rgba,
        wgpu::ImageDataLayout {
            offset: 0,
            bytes_per_row: Some(4 * width.max(1)),
            rows_per_image: Some(height.max(1)),
        },
        wgpu::Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        },
    );
    let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
    (tex, view)
}

fn make_ambient_bg(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    buf: &wgpu::Buffer,
    tex_view: &wgpu::TextureView,
    sampler: &wgpu::Sampler,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("wynx_ambient_bg"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(tex_view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    })
}

fn create_scene_rt(
    device: &wgpu::Device,
    width: u32,
    height: u32,
    format: wgpu::TextureFormat,
) -> (wgpu::Texture, wgpu::TextureView) {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("wynx_scene_rt"),
        size: wgpu::Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC
            | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
    (tex, view)
}

fn make_srgb_icon_bg(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    layout: &wgpu::BindGroupLayout,
    sampler: &wgpu::Sampler,
    width: u32,
    height: u32,
    rgba: &[u8],
) -> wgpu::BindGroup {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("wynx_brand_logo_tex"),
        size: wgpu::Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        wgpu::ImageCopyTexture {
            texture: &tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        rgba,
        wgpu::ImageDataLayout {
            offset: 0,
            bytes_per_row: Some(width.max(1) * 4),
            rows_per_image: Some(height.max(1)),
        },
        wgpu::Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        },
    );
    let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("wynx_brand_logo_bg"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    })
}

fn make_blit_bg(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    scene_view: &wgpu::TextureView,
    sampler: &wgpu::Sampler,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("wynx_blit_bg"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(scene_view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    })
}

fn make_blit_bg_levels(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    scene_view: &wgpu::TextureView,
    blur_pyramid: &DualKawasePyramid,
    sampler: &wgpu::Sampler,
) -> [wgpu::BindGroup; 5] {
    std::array::from_fn(|level| {
        let blur_view = blur_pyramid.view_for_levels(level, scene_view);
        make_blit_bg(device, layout, blur_view, sampler)
    })
}

fn make_glass_bg_levels(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    scene_view: &wgpu::TextureView,
    blur_pyramid: &DualKawasePyramid,
    sampler: &wgpu::Sampler,
) -> [wgpu::BindGroup; 5] {
    std::array::from_fn(|level| {
        let blur_view = blur_pyramid.view_for_levels(level, scene_view);
        make_glass_bg(device, layout, scene_view, blur_view, sampler)
    })
}

fn make_glass_bg(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    scene_view: &wgpu::TextureView,
    blur_view: &wgpu::TextureView,
    sampler: &wgpu::Sampler,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("wynx_glass_bg"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(scene_view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(blur_view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    })
}

fn init_wgpu_backend(
    window: &Arc<Window>,
    backends: wgpu::Backends,
) -> Result<(
    wgpu::Surface<'static>,
    wgpu::Adapter,
    wgpu::Device,
    wgpu::Queue,
)> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends,
        ..Default::default()
    });
    let surface = instance
        .create_surface(Arc::clone(window))
        .context("failed to create wgpu surface")?;

    let adapter = pollster_block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        compatible_surface: Some(&surface),
        force_fallback_adapter: false,
    }))
    .context("no suitable GPU adapter found")?;

    let (device, queue) = pollster_block_on(adapter.request_device(
        &wgpu::DeviceDescriptor {
            label: Some("wynx_device"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::default(),
            memory_hints: wgpu::MemoryHints::Performance,
        },
        None,
    ))
    .context("failed to create wgpu device")?;

    Ok((surface, adapter, device, queue))
}

fn build_fast_startup_font_system() -> (FontSystem, bool) {
    let mut db = glyphon::fontdb::Database::new();
    let win_dir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".to_string());
    let fonts_dir = std::path::Path::new(&win_dir).join("Fonts");
    let mut loaded = 0usize;
    for file in [
        "segoeui.ttf",
        "segoeuib.ttf",
        "seguisb.ttf",
        "seguisym.ttf",
        "seguiemj.ttf",
        "consola.ttf",
        "arial.ttf",
    ] {
        let p = fonts_dir.join(file);
        if p.is_file() && db.load_font_file(&p).is_ok() {
            loaded += 1;
        }
    }
    if loaded == 0 {
        return (FontSystem::new(), false);
    }
    db.set_sans_serif_family("Segoe UI");
    db.set_monospace_family("Consolas");
    (
        FontSystem::new_with_locale_and_db("en-US".to_string(), db),
        true,
    )
}

fn pollster_block_on<F: std::future::Future>(fut: F) -> F::Output {
    use std::pin::pin;
    use std::task::{Context, Poll, RawWaker, RawWakerVTable, Waker};

    fn noop(_: *const ()) {}
    fn clone(p: *const ()) -> RawWaker {
        RawWaker::new(p, &VTABLE)
    }
    static VTABLE: RawWakerVTable = RawWakerVTable::new(clone, noop, noop, noop);
    let waker = unsafe { Waker::from_raw(RawWaker::new(std::ptr::null(), &VTABLE)) };
    let mut cx = Context::from_waker(&waker);
    let mut pinned = pin!(fut);
    loop {
        match pinned.as_mut().poll(&mut cx) {
            Poll::Ready(val) => return val,
            Poll::Pending => std::thread::yield_now(),
        }
    }
}
