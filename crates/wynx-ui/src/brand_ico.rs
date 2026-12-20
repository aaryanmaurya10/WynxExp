/// Encodes a 256x256 straight-alpha RGBA8 image into a multi-resolution Windows `.ico`
/// (256, 64, 48, 32, 16) using 32-bit BGRA DIB entries (works natively with `windres` and Windows Shell).
#[must_use]
pub fn encode_rgba256_to_ico(rgba_256: &[u8]) -> Vec<u8> {
    const SIZES: [u32; 5] = [256, 64, 48, 32, 16];
    let mut images: Vec<(u32, Vec<u8>)> = Vec::with_capacity(SIZES.len());

    for size in SIZES {
        let pixels = if size == 256 {
            rgba_256.to_vec()
        } else {
            downsample_premul(rgba_256, 256, 256, size, size)
        };
        images.push((size, build_ico_dib_entry(size, &pixels)));
    }

    let count = images.len() as u16;
    let mut out = Vec::with_capacity(320 * 1024);
    out.extend_from_slice(&0u16.to_le_bytes()); // reserved
    out.extend_from_slice(&1u16.to_le_bytes()); // type = ICO
    out.extend_from_slice(&count.to_le_bytes());

    let mut offset = 6u32 + (images.len() as u32) * 16;
    for (size, dib) in &images {
        let dim_byte = if *size >= 256 { 0u8 } else { *size as u8 };
        out.push(dim_byte);
        out.push(dim_byte);
        out.push(0); // color count
        out.push(0); // reserved
        out.extend_from_slice(&1u16.to_le_bytes()); // planes
        out.extend_from_slice(&32u16.to_le_bytes()); // bpp
        out.extend_from_slice(&(dib.len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset += dib.len() as u32;
    }

    for (_, dib) in images {
        out.extend_from_slice(&dib);
    }
    out
}

fn build_ico_dib_entry(size: u32, rgba: &[u8]) -> Vec<u8> {
    let mask_stride = ((size + 31) / 32) * 4;
    let mask_bytes = mask_stride * size;
    let xor_bytes = size * size * 4;
    let mut dib = Vec::with_capacity(40 + (xor_bytes + mask_bytes) as usize);

    // BITMAPINFOHEADER (40 bytes)
    dib.extend_from_slice(&40u32.to_le_bytes());
    dib.extend_from_slice(&(size as i32).to_le_bytes());
    dib.extend_from_slice(&((size * 2) as i32).to_le_bytes()); // XOR + AND height
    dib.extend_from_slice(&1u16.to_le_bytes()); // planes
    dib.extend_from_slice(&32u16.to_le_bytes()); // 32bpp BGRA
    dib.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB
    dib.extend_from_slice(&xor_bytes.to_le_bytes());
    dib.extend_from_slice(&[0u8; 16]); // pels/colors unused

    // Bottom-up BGRA scanlines
    for y in (0..size).rev() {
        for x in 0..size {
            let idx = ((y * size + x) * 4) as usize;
            let r = rgba.get(idx).copied().unwrap_or(0);
            let g = rgba.get(idx + 1).copied().unwrap_or(0);
            let b = rgba.get(idx + 2).copied().unwrap_or(0);
            let a = rgba.get(idx + 3).copied().unwrap_or(0);
            dib.extend_from_slice(&[b, g, r, a]);
        }
    }

    // Zeroed 1bpp AND mask
    dib.resize(dib.len() + mask_bytes as usize, 0);
    dib
}

fn downsample_premul(src: &[u8], sw: u32, sh: u32, dw: u32, dh: u32) -> Vec<u8> {
    let mut dst = vec![0u8; (dw * dh * 4) as usize];
    for dy in 0..dh {
        let y0 = (dy * sh) / dh;
        let y1 = (((dy + 1) * sh) / dh).max(y0 + 1).min(sh);
        for dx in 0..dw {
            let x0 = (dx * sw) / dw;
            let x1 = (((dx + 1) * sw) / dw).max(x0 + 1).min(sw);
            let mut pr = 0.0_f32;
            let mut pg = 0.0_f32;
            let mut pb = 0.0_f32;
            let mut pa = 0.0_f32;
            let mut n = 0.0_f32;
            for sy in y0..y1 {
                for sx in x0..x1 {
                    let i = ((sy * sw + sx) * 4) as usize;
                    let a = f32::from(src[i + 3]) / 255.0;
                    pr += f32::from(src[i]) * a;
                    pg += f32::from(src[i + 1]) * a;
                    pb += f32::from(src[i + 2]) * a;
                    pa += a;
                    n += 1.0;
                }
            }
            let out_i = ((dy * dw + dx) * 4) as usize;
            let avg_a = (pa / n).clamp(0.0, 1.0);
            if avg_a > 1e-4 {
                dst[out_i] = (pr / pa).round().clamp(0.0, 255.0) as u8;
                dst[out_i + 1] = (pg / pa).round().clamp(0.0, 255.0) as u8;
                dst[out_i + 2] = (pb / pa).round().clamp(0.0, 255.0) as u8;
                dst[out_i + 3] = (avg_a * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    dst
}
