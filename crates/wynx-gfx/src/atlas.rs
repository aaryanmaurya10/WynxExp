use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// GPU texture atlas packing 64x64 RGBA8 shell icons and thumbnails in a 2048x2048 grid (1,024 slots).
pub struct IconAtlas {
    pub texture: wgpu::Texture,
    pub bind_group: wgpu::BindGroup,
    slot_size: u32,
    cols: u32,
    capacity: u32,
    next_slot: u32,
    slots: HashMap<PathBuf, u32>,
    slot_owners: Vec<Option<PathBuf>>,
}

impl IconAtlas {
    pub fn new(device: &wgpu::Device, layout: &wgpu::BindGroupLayout) -> Self {
        let atlas_dim = 2048u32;
        let slot_size = 64u32;
        let cols = atlas_dim / slot_size;
        let capacity = cols * cols;

        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("wynx_icon_atlas"),
            size: wgpu::Extent3d {
                width: atlas_dim,
                height: atlas_dim,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });

        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("wynx_icon_sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("wynx_icon_atlas_bg"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });

        Self {
            texture,
            bind_group,
            slot_size,
            cols,
            capacity,
            next_slot: 0,
            slots: HashMap::with_capacity(256),
            slot_owners: vec![None; capacity as usize],
        }
    }

    #[must_use]
    pub fn get_uv(&self, path: &Path) -> Option<[f32; 4]> {
        self.slots.get(path).map(|&slot| self.slot_uv(slot))
    }

    /// Uploads a decoded RGBA8 bitmap into the atlas (resizing/cropping cleanly into a 32x32 slot)
    /// and returns its normalized `[u0, v0, u1, v1]` UV rect.
    pub fn upload(&mut self, queue: &wgpu::Queue, path: &Path, w: u32, h: u32, rgba: &[u8]) -> [f32; 4] {
        if let Some(&slot) = self.slots.get(path) {
            return self.slot_uv(slot);
        }

        let slot = self.next_slot;
        self.next_slot = (self.next_slot + 1) % self.capacity;

        if let Some(prev) = self.slot_owners[slot as usize].take() {
            self.slots.remove(&prev);
        }
        self.slot_owners[slot as usize] = Some(path.to_path_buf());
        self.slots.insert(path.to_path_buf(), slot);

        let fitted = fit_to_slot(rgba, w, h, self.slot_size);
        let col = slot % self.cols;
        let row = slot / self.cols;

        queue.write_texture(
            wgpu::ImageCopyTexture {
                texture: &self.texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: col * self.slot_size,
                    y: row * self.slot_size,
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            &fitted,
            wgpu::ImageDataLayout {
                offset: 0,
                bytes_per_row: Some(self.slot_size * 4),
                rows_per_image: Some(self.slot_size),
            },
            wgpu::Extent3d {
                width: self.slot_size,
                height: self.slot_size,
                depth_or_array_layers: 1,
            },
        );

        self.slot_uv(slot)
    }

    fn slot_uv(&self, slot: u32) -> [f32; 4] {
        let atlas_dim = (self.cols * self.slot_size) as f32;
        let col = (slot % self.cols) as f32;
        let row = (slot / self.cols) as f32;
        let s = self.slot_size as f32;
        // Half-texel inset prevents atlas bleeding.
        let pad = 0.5 / atlas_dim;
        [
            (col * s) / atlas_dim + pad,
            (row * s) / atlas_dim + pad,
            ((col + 1.0) * s) / atlas_dim - pad,
            ((row + 1.0) * s) / atlas_dim - pad,
        ]
    }
}

fn fit_to_slot(src: &[u8], w: u32, h: u32, target: u32) -> Vec<u8> {
    if w == target && h == target && src.len() == (target * target * 4) as usize {
        return src.to_vec();
    }
    let mut out = vec![0u8; (target * target * 4) as usize];
    if w == 0 || h == 0 {
        return out;
    }
    for dy in 0..target {
        let sy = ((dy as u64 * h as u64) / target as u64).min(h as u64 - 1) as u32;
        for dx in 0..target {
            let sx = ((dx as u64 * w as u64) / target as u64).min(w as u64 - 1) as u32;
            let s_idx = ((sy * w + sx) * 4) as usize;
            let d_idx = ((dy * target + dx) * 4) as usize;
            if s_idx + 4 <= src.len() {
                out[d_idx..d_idx + 4].copy_from_slice(&src[s_idx..s_idx + 4]);
            }
        }
    }
    out
}
