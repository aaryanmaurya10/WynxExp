/// Accent and subtle glass tint extracted from a custom wallpaper image.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ExtractedWallpaperPalette {
    pub primary: [f32; 3],
    pub secondary: [f32; 3],
    pub tint: [f32; 3],
}

/// Samples RGBA8 image pixels and extracts vibrant, readable primary/secondary accents
/// plus a harmonized glass surface tint.
#[must_use]
pub fn extract_best_accents_from_rgba(
    rgba: &[u8],
    prefer_dark: bool,
) -> Option<ExtractedWallpaperPalette> {
    let pixel_count = rgba.len() / 4;
    if pixel_count == 0 {
        return None;
    }

    const BINS: usize = 24;
    #[derive(Clone, Copy, Default)]
    struct Bin {
        score: f64,
        r_sum: f64,
        g_sum: f64,
        b_sum: f64,
        weight_sum: f64,
    }

    let mut bins = [Bin::default(); BINS];
    let stride = (pixel_count / 4096).max(1);

    let mut opaque_count = 0usize;
    let mut avg_r = 0.0_f64;
    let mut avg_g = 0.0_f64;
    let mut avg_b = 0.0_f64;

    let mut idx = 0usize;
    while idx < pixel_count {
        let base = idx * 4;
        let a = rgba[base + 3];
        if a >= 128 {
            let r = f64::from(rgba[base]) / 255.0;
            let g = f64::from(rgba[base + 1]) / 255.0;
            let b = f64::from(rgba[base + 2]) / 255.0;
            opaque_count += 1;
            avg_r += r;
            avg_g += g;
            avg_b += b;

            let (h, s, l) = rgb_to_hsl(r, g, b);
            if s > 0.08 && l > 0.06 && l < 0.94 {
                // Favor vivid colors in balanced mid-tones so large dark/white expanses don't win.
                let mid_tone = (1.0 - (l - 0.50).abs() * 1.45).clamp(0.12, 1.0);
                let chroma_w = s.powf(1.65) * mid_tone;
                let bin_idx = (((h / 360.0) * BINS as f64).floor() as usize).min(BINS - 1);
                let b_entry = &mut bins[bin_idx];
                b_entry.score += chroma_w;
                b_entry.r_sum += r * chroma_w;
                b_entry.g_sum += g * chroma_w;
                b_entry.b_sum += b * chroma_w;
                b_entry.weight_sum += chroma_w;
            }
        }
        idx += stride;
    }

    if opaque_count == 0 {
        return None;
    }

    let best_bin = bins
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.score.total_cmp(&b.1.score))
        .filter(|(_, bin)| bin.weight_sum > 1e-4);

    let (primary_hsl, primary_bin_idx) = if let Some((b_idx, bin)) = best_bin {
        let r = bin.r_sum / bin.weight_sum;
        let g = bin.g_sum / bin.weight_sum;
        let b = bin.b_sum / bin.weight_sum;
        (rgb_to_hsl(r, g, b), b_idx)
    } else {
        // Fallback when image is grayscale: subtle cool slate blue accent.
        return Some(ExtractedWallpaperPalette {
            primary: if prefer_dark {
                [0.42, 0.64, 0.95]
            } else {
                [0.20, 0.45, 0.86]
            },
            secondary: if prefer_dark {
                [0.58, 0.48, 0.94]
            } else {
                [0.42, 0.34, 0.82]
            },
            tint: if prefer_dark {
                [0.10, 0.11, 0.13]
            } else {
                [0.94, 0.95, 0.97]
            },
        });
    };

    // Pick secondary from a distinct hue bin (>= 3 bins / 45 deg away) if vibrant enough.
    let secondary_bin = bins
        .iter()
        .enumerate()
        .filter(|(i, bin)| {
            let diff = i.abs_diff(primary_bin_idx);
            let ring_diff = diff.min(BINS - diff);
            ring_diff >= 3 && bin.score > bins[primary_bin_idx].score * 0.18 && bin.weight_sum > 1e-4
        })
        .max_by(|a, b| a.1.score.total_cmp(&b.1.score));

    let secondary_hsl = if let Some((_, bin)) = secondary_bin {
        rgb_to_hsl(
            bin.r_sum / bin.weight_sum,
            bin.g_sum / bin.weight_sum,
            bin.b_sum / bin.weight_sum,
        )
    } else {
        ((primary_hsl.0 + 38.0) % 360.0, primary_hsl.1, primary_hsl.2)
    };

    let primary = normalize_ui_accent(primary_hsl, prefer_dark);
    let secondary = normalize_ui_accent(secondary_hsl, prefer_dark);

    // Subtle glass tint harmonized with the overall average tone of the wallpaper.
    let inv_n = 1.0 / opaque_count as f64;
    let (avg_h, avg_s, _) = rgb_to_hsl(avg_r * inv_n, avg_g * inv_n, avg_b * inv_n);
    let tint_s = (avg_s * 0.35).clamp(0.04, 0.24);
    let tint_l = if prefer_dark { 0.105 } else { 0.945 };
    let tint = hsl_to_rgb(avg_h, tint_s, tint_l);

    Some(ExtractedWallpaperPalette {
        primary,
        secondary,
        tint,
    })
}

fn normalize_ui_accent((h, s, l): (f64, f64, f64), prefer_dark: bool) -> [f32; 3] {
    let target_s = s.clamp(0.54, 0.88);
    let target_l = if prefer_dark {
        l.clamp(0.54, 0.68)
    } else {
        l.clamp(0.40, 0.56)
    };
    hsl_to_rgb(h, target_s, target_l)
}

fn rgb_to_hsl(r: f64, g: f64, b: f64) -> (f64, f64, f64) {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) * 0.5;
    let d = max - min;
    if d < 1e-6 {
        return (0.0, 0.0, l);
    }
    let s = if l > 0.5 {
        d / (2.0 - max - min)
    } else {
        d / (max + min)
    };
    let mut h = if (max - r).abs() < 1e-6 {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if (max - g).abs() < 1e-6 {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    h *= 60.0;
    (h.rem_euclid(360.0), s.clamp(0.0, 1.0), l.clamp(0.0, 1.0))
}

fn hsl_to_rgb(h: f64, s: f64, l: f64) -> [f32; 3] {
    if s < 1e-6 {
        let v = l as f32;
        return [v, v, v];
    }
    let q = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let p = 2.0 * l - q;
    let hk = h.rem_euclid(360.0) / 360.0;
    let r = hue_to_channel(p, q, hk + 1.0 / 3.0);
    let g = hue_to_channel(p, q, hk);
    let b = hue_to_channel(p, q, hk - 1.0 / 3.0);
    [r as f32, g as f32, b as f32]
}

fn hue_to_channel(p: f64, q: f64, mut t: f64) -> f64 {
    if t < 0.0 {
        t += 1.0;
    }
    if t > 1.0 {
        t -= 1.0;
    }
    if t < 1.0 / 6.0 {
        p + (q - p) * 6.0 * t
    } else if t < 0.5 {
        q
    } else if t < 2.0 / 3.0 {
        p + (q - p) * (2.0 / 3.0 - t) * 6.0
    } else {
        p
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_dominant_and_secondary_hues() {
        let mut rgba = Vec::new();
        // 300 muted dark pixels + 150 vivid crimson pixels + 80 vivid cyan pixels
        for _ in 0..300 {
            rgba.extend_from_slice(&[24, 24, 28, 255]);
        }
        for _ in 0..150 {
            rgba.extend_from_slice(&[235, 45, 70, 255]);
        }
        for _ in 0..80 {
            rgba.extend_from_slice(&[35, 200, 225, 255]);
        }
        let pal = extract_best_accents_from_rgba(&rgba, true).unwrap();
        // Primary should be warm red/crimson (R significantly higher than B).
        assert!(pal.primary[0] > pal.primary[2] + 0.25);
        // Secondary should pick up the cyan hue (B/G higher than R).
        assert!(pal.secondary[2] > pal.secondary[0] + 0.20);
    }

    #[test]
    fn rejects_empty_or_transparent_images() {
        assert!(extract_best_accents_from_rgba(&[], true).is_none());
        let transparent = [255, 0, 0, 0, 0, 255, 0, 0];
        assert!(extract_best_accents_from_rgba(&transparent, true).is_none());
    }
}
