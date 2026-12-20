/// Generates the 256x256 straight-alpha sRGB RGBA8 Fluent Frosted Glass "WX + Folder" logo
/// matching WynxExp's signature folded cobalt/violet ribbon, frosted cyan/white glass X, and
/// layered amber/cobalt translucent folder silhouette (cached after first generation).
#[must_use]
pub fn build_wynx_brand_logo_rgba() -> (u32, u32, Vec<u8>) {
    static CACHE: std::sync::OnceLock<(u32, u32, Vec<u8>)> = std::sync::OnceLock::new();
    CACHE.get_or_init(render_wynx_brand_logo_rgba).clone()
}

fn render_wynx_brand_logo_rgba() -> (u32, u32, Vec<u8>) {
    const DIM: u32 = 256;
    const SUB: usize = 2;
    let mut out = vec![0u8; (DIM * DIM * 4) as usize];
    let inv_dim = 1.0 / DIM as f32;
    let aa = inv_dim * 0.85;

    for py in 0..DIM {
        for px in 0..DIM {
            let mut acc_premul = [0.0_f32; 3];
            let mut acc_a = 0.0_f32;

            for sy in 0..SUB {
                for sx in 0..SUB {
                    let u = (px as f32 + (sx as f32 + 0.5) / SUB as f32) * inv_dim;
                    let v = (py as f32 + (sy as f32 + 0.5) / SUB as f32) * inv_dim;
                    let [r, g, b, a] = eval_logo_sample(u, v, aa);
                    acc_premul[0] += r * a;
                    acc_premul[1] += g * a;
                    acc_premul[2] += b * a;
                    acc_a += a;
                }
            }

            let samples = (SUB * SUB) as f32;
            let avg_a = (acc_a / samples).clamp(0.0, 1.0);
            let idx = ((py * DIM + px) * 4) as usize;
            if avg_a > 1e-4 {
                let lin_r = (acc_premul[0] / acc_a).clamp(0.0, 1.0);
                let lin_g = (acc_premul[1] / acc_a).clamp(0.0, 1.0);
                let lin_b = (acc_premul[2] / acc_a).clamp(0.0, 1.0);
                out[idx] = linear_to_srgb_u8(lin_r);
                out[idx + 1] = linear_to_srgb_u8(lin_g);
                out[idx + 2] = linear_to_srgb_u8(lin_b);
                out[idx + 3] = (avg_a * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
    }

    (DIM, DIM, out)
}

#[inline]
fn eval_logo_sample(u: f32, v: f32, aa: f32) -> [f32; 4] {
    let mut dst = [0.0_f32; 4]; // premultiplied linear RGBA accumulator

    // -------------------------------------------------------------------------
    // 1. Back-most layer: Warm File Explorer Gold Rounded Folder Outline
    // -------------------------------------------------------------------------
    let amber_body = sd_convex_quad(
        [u, v],
        [
            [0.465, 0.245],
            [0.810, 0.270],
            [0.810, 0.835],
            [0.375, 0.825],
        ],
    ) - 0.042;
    let amber_tab = sd_rounded_box([u - 0.545, v - 0.252], [0.078, 0.036], 0.026);
    let d_amber = smin(amber_body, amber_tab, 0.028);
    if d_amber < aa * 2.0 {
        let cov = coverage(d_amber, aa);
        let grad_t = ((u - 0.38) * 0.8 + (0.84 - v) * 0.6).clamp(0.0, 1.0);
        let fill_col = lerp3([0.86, 0.50, 0.04], [1.0, 0.78, 0.16], grad_t);
        // Translucent warm yellow-gold interior + luminous Explorer gold rim
        let fill_a = 0.46 * cov;
        dst = over_premul(dst, fill_col, fill_a);

        let rim = smoothstep(-0.020, -0.008, d_amber) * cov;
        let rim_col = lerp3([0.96, 0.62, 0.10], [1.0, 0.88, 0.42], grad_t);
        dst = over_premul(dst, rim_col, rim * 0.90);
    }

    // -------------------------------------------------------------------------
    // 2. Frosted Sunlit Explorer Yellow-Gold Glass Folder Body (front panel)
    // -------------------------------------------------------------------------
    let d_blue_folder = sd_convex_poly5(
        [u, v],
        [
            [0.585, 0.375],
            [0.820, 0.375],
            [0.820, 0.830],
            [0.455, 0.830],
            [0.465, 0.555],
        ],
    ) - 0.042;
    if d_blue_folder < aa * 2.0 {
        let cov = coverage(d_blue_folder, aa);
        let vt = ((v - 0.36) / 0.48).clamp(0.0, 1.0);
        let col = lerp3([1.0, 0.82, 0.22], [0.84, 0.46, 0.04], vt);
        // Translucent ~76% opacity so back folder tab/rim glow cleanly through
        dst = over_premul(dst, col, cov * 0.76);

        let rim = smoothstep(-0.015, -0.004, d_blue_folder) * cov;
        let rim_col = lerp3([1.0, 0.94, 0.58], [0.96, 0.68, 0.16], vt);
        dst = over_premul(dst, rim_col, rim * 0.82);
    }

    // -------------------------------------------------------------------------
    // 3. Bottom-left '/' Glass Tail of X (tucked behind center W fold)
    // -------------------------------------------------------------------------
    let (d_xtail, t_xtail, n_xtail) =
        sd_oriented_bar([u, v], [0.415, 0.890], [0.565, 0.655], 0.070, 0.028);
    if d_xtail < aa * 2.0 {
        let cov = coverage(d_xtail, aa);
        let col = lerp3([0.98, 0.92, 0.68], [0.90, 0.58, 0.10], t_xtail);
        let alpha = (0.48 + 0.14 * t_xtail) * cov;
        dst = over_premul(dst, col, alpha);

        let rim = bar_rim(d_xtail, n_xtail, cov);
        dst = over_premul(dst, [1.0, 0.96, 0.78], rim * 0.80);
    }

    // -------------------------------------------------------------------------
    // 4. Back '\' Frosted Milky-Ivory-to-Champagne-Gold Diagonal Bar of X
    // -------------------------------------------------------------------------
    let (d_xback, t_xback, n_xback) =
        sd_oriented_bar([u, v], [0.425, 0.145], [0.870, 0.895], 0.071, 0.028);
    if d_xback < aa * 2.0 {
        let cov = coverage(d_xback, aa);
        // Upper half is clear milky frosted ivory glass (~34% alpha), fading into frosted yellow-gold (~66% alpha)
        let gold_mix = smoothstep(0.45, 0.92, t_xback);
        let col = lerp3([1.0, 0.98, 0.90], [0.98, 0.80, 0.24], gold_mix);
        let sheen = (1.0 - n_xback.abs()).powf(2.0) * 0.08;
        let col = lerp3(col, [1.0, 0.99, 0.94], sheen);
        let alpha = (0.33 + 0.34 * gold_mix) * cov;
        dst = over_premul(dst, col, alpha);

        let rim = bar_rim(d_xback, n_xback, cov);
        let rim_col = lerp3([1.0, 0.99, 0.92], [1.0, 0.92, 0.56], gold_mix);
        dst = over_premul(dst, rim_col, rim * 0.86);
    }

    // -------------------------------------------------------------------------
    // 5. Inner Back Upward Climb of W (P1 -> P2, tucked under left fold)
    // -------------------------------------------------------------------------
    let p0 = [0.100, 0.295];
    let p1 = [0.240, 0.715];
    let p2 = [0.368, 0.415];
    let p3 = [0.518, 0.735];

    let (d_w2, t_w2, n_w2) = sd_capsule_segment([u, v], p1, p2, 0.072);
    if d_w2 < aa * 2.0 {
        let cov = coverage(d_w2, aa);
        // Deep bronze-amber fold shadow near P1 climbing to bright Explorer yellow satin at P2
        let sat_col = lerp3([0.38, 0.14, 0.02], [0.98, 0.76, 0.14], t_w2.powf(0.82));
        let ridge = smoothstep(0.5, -0.7, n_w2) * 0.20 * t_w2;
        let col = lerp3(sat_col, [1.0, 0.92, 0.48], ridge);
        dst = over_premul(dst, col, cov * 0.98);
    }

    // -------------------------------------------------------------------------
    // 6. Front-Right '/' Frosted Sunlit Lemon-Gold Diagonal Arm of X
    // -------------------------------------------------------------------------
    let (d_xfront, t_xfront, n_xfront) =
        sd_oriented_bar([u, v], [0.505, 0.735], [0.858, 0.145], 0.071, 0.028);
    if d_xfront < aa * 2.0 {
        let cov = coverage(d_xfront, aa);
        let col = lerp3([0.86, 0.48, 0.04], [1.0, 0.86, 0.30], t_xfront.powf(0.78));
        // Subtle sunlit glass sheen across upper face
        let sheen = smoothstep(0.4, -0.8, n_xfront) * 0.18;
        let col = lerp3(col, [1.0, 0.97, 0.76], sheen);
        // Higher opacity near bottom interlock, airier frosted yellow glass at top-right tip
        let alpha = (0.86 - 0.22 * t_xfront) * cov;
        dst = over_premul(dst, col, alpha);

        let rim = bar_rim(d_xfront, n_xfront, cov);
        let rim_col = lerp3([1.0, 0.80, 0.34], [1.0, 0.96, 0.72], t_xfront);
        dst = over_premul(dst, rim_col, rim * 0.90);
    }

    // -------------------------------------------------------------------------
    // 7. Front Folded Satin Arms of W (P0 -> P1 and P2 -> P3 with 3D fold lips)
    // -------------------------------------------------------------------------
    // 7a. Left arm P0 -> P1 (top flat-rounded tip, bottom curved fold)
    let (d_w1_bar, t_w1, n_w1) = sd_oriented_bar([u, v], p0, p1, 0.072, 0.032);
    let (d_w1_cap, _, _) = sd_capsule_segment([u, v], [0.19, 0.56], p1, 0.072);
    let d_w1 = d_w1_bar.min(d_w1_cap);
    if d_w1 < aa * 2.0 {
        let cov = coverage(d_w1, aa);
        let col = lerp3([0.98, 0.74, 0.10], [0.74, 0.32, 0.03], t_w1.powf(1.15));
        let top_sheen = smoothstep(0.5, -0.6, n_w1) * 0.16 * (1.0 - t_w1 * 0.5);
        let col = lerp3(col, [1.0, 0.90, 0.44], top_sheen);
        dst = over_premul(dst, col, cov * 0.99);

        let fold_lip = smoothstep(-0.014, -0.002, d_w1) * smoothstep(0.55, 0.98, t_w1) * cov;
        dst = over_premul(dst, [1.0, 0.82, 0.36], fold_lip * 0.65);
    }

    // Subtle cast fold shadow on Layer 6 right under P3's bottom bend
    let (d_shadow3, _, _) = sd_capsule_segment([u, v], [0.49, 0.67], [0.535, 0.74], 0.088);
    if d_shadow3 < aa * 2.0 && d_xfront < aa * 2.0 {
        let scov = coverage(d_shadow3, aa) * coverage(d_xfront, aa);
        dst = over_premul(dst, [0.24, 0.10, 0.01], scov * 0.28);
    }

    // 7b. Center downward fold P2 -> P3 wrapping cleanly over the X base
    let (d_w3, t_w3, n_w3) = sd_capsule_segment([u, v], p2, p3, 0.072);
    if d_w3 < aa * 2.0 {
        let cov = coverage(d_w3, aa);
        let col = lerp3([1.0, 0.82, 0.20], [0.80, 0.38, 0.04], t_w3.powf(0.95));
        let crest_sheen = smoothstep(0.6, -0.6, n_w3) * 0.20 * (1.0 - t_w3 * 0.7);
        let col = lerp3(col, [1.0, 0.95, 0.60], crest_sheen);
        dst = over_premul(dst, col, cov * 0.99);

        // Luminous warm gold-ivory specular lip along bottom U-turn fold
        let lip = smoothstep(-0.015, -0.002, d_w3) * smoothstep(0.55, 0.98, t_w3) * cov;
        dst = over_premul(dst, [1.0, 0.86, 0.44], lip * 0.70);
    }

    // Convert premultiplied accumulator back to straight linear color + alpha
    if dst[3] > 1e-5 {
        [dst[0] / dst[3], dst[1] / dst[3], dst[2] / dst[3], dst[3].clamp(0.0, 1.0)]
    } else {
        [0.0; 4]
    }
}

#[inline]
fn over_premul(dst: [f32; 4], src_col: [f32; 3], src_a: f32) -> [f32; 4] {
    let a = src_a.clamp(0.0, 1.0);
    let inv = 1.0 - a;
    [
        src_col[0] * a + dst[0] * inv,
        src_col[1] * a + dst[1] * inv,
        src_col[2] * a + dst[2] * inv,
        a + dst[3] * inv,
    ]
}

#[inline]
fn coverage(d: f32, aa: f32) -> f32 {
    1.0 - smoothstep(-aa, aa, d)
}

#[inline]
fn bar_rim(d: f32, n: f32, cov: f32) -> f32 {
    let edge = smoothstep(-0.014, -0.002, d);
    let dir = 0.65 + 0.35 * (-n).clamp(0.0, 1.0);
    edge * dir * cov
}

#[inline]
fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    let k = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * k,
        a[1] + (b[1] - a[1]) * k,
        a[2] + (b[2] - a[2]) * k,
    ]
}

#[inline]
fn smin(a: f32, b: f32, k: f32) -> f32 {
    let h = (k - (a - b).abs()).max(0.0) / k;
    a.min(b) - h * h * k * 0.25
}

#[inline]
fn linear_to_srgb_u8(v: f32) -> u8 {
    let c = v.clamp(0.0, 1.0);
    let s = if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    };
    (s * 255.0).round().clamp(0.0, 255.0) as u8
}

#[inline]
fn sd_rounded_box(p: [f32; 2], b: [f32; 2], r: f32) -> f32 {
    let qx = p[0].abs() - b[0] + r;
    let qy = p[1].abs() - b[1] + r;
    let ox = qx.max(0.0);
    let oy = qy.max(0.0);
    qx.max(qy).min(0.0) + (ox * ox + oy * oy).sqrt() - r
}

#[inline]
fn sd_capsule_segment(p: [f32; 2], a: [f32; 2], b: [f32; 2], r: f32) -> (f32, f32, f32) {
    let pax = p[0] - a[0];
    let pay = p[1] - a[1];
    let bax = b[0] - a[0];
    let bay = b[1] - a[1];
    let len2 = (bax * bax + bay * bay).max(1e-6);
    let h = ((pax * bax + pay * bay) / len2).clamp(0.0, 1.0);
    let dx = pax - bax * h;
    let dy = pay - bay * h;
    let len = len2.sqrt();
    let nx = -bay / len;
    let ny = bax / len;
    let signed_n = ((pax * nx + pay * ny) / r).clamp(-1.0, 1.0);
    ((dx * dx + dy * dy).sqrt() - r, h, signed_n)
}

#[inline]
fn sd_oriented_bar(
    p: [f32; 2],
    a: [f32; 2],
    b: [f32; 2],
    half_w: f32,
    corner_r: f32,
) -> (f32, f32, f32) {
    let cx = (a[0] + b[0]) * 0.5;
    let cy = (a[1] + b[1]) * 0.5;
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let len = (dx * dx + dy * dy).sqrt().max(1e-6);
    let ux = dx / len;
    let uy = dy / len;
    let vx = -uy;
    let vy = ux;
    let px = p[0] - cx;
    let py = p[1] - cy;
    let lx = px * ux + py * uy;
    let ly = px * vx + py * vy;
    let half_len = len * 0.5;
    let d = sd_rounded_box([lx, ly], [half_len, half_w], corner_r);
    let t = (lx / len + 0.5).clamp(0.0, 1.0);
    let n = (ly / half_w).clamp(-1.0, 1.0);
    (d, t, n)
}

#[inline]
fn sd_convex_quad(p: [f32; 2], v: [[f32; 2]; 4]) -> f32 {
    sd_convex_poly(p, &v)
}

#[inline]
fn sd_convex_poly5(p: [f32; 2], v: [[f32; 2]; 5]) -> f32 {
    sd_convex_poly(p, &v)
}

#[inline]
fn sd_convex_poly(p: [f32; 2], v: &[[f32; 2]]) -> f32 {
    let mut d = (p[0] - v[0][0]).powi(2) + (p[1] - v[0][1]).powi(2);
    let mut s = 1.0_f32;
    let n = v.len();
    for i in 0..n {
        let j = (i + n - 1) % n;
        let ex = v[j][0] - v[i][0];
        let ey = v[j][1] - v[i][1];
        let wx = p[0] - v[i][0];
        let wy = p[1] - v[i][1];
        let e2 = (ex * ex + ey * ey).max(1e-8);
        let t = ((wx * ex + wy * ey) / e2).clamp(0.0, 1.0);
        let bx = wx - ex * t;
        let by = wy - ey * t;
        d = d.min(bx * bx + by * by);

        let c0 = p[1] >= v[i][1];
        let c1 = p[1] < v[j][1];
        let c2 = ex * wy > ey * wx;
        if (c0 && c1 && c2) || (!c0 && !c1 && !c2) {
            s *= -1.0;
        }
    }
    s * d.sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brand_logo_generates_valid_translucent_rgba() {
        let (w, h, rgba) = build_wynx_brand_logo_rgba();
        assert_eq!(w, 256);
        assert_eq!(h, 256);
        assert_eq!(rgba.len(), 256 * 256 * 4);
        let corner_alpha = rgba[3];
        assert_eq!(corner_alpha, 0);

        let mut semi_translucent = 0usize;
        let mut opaque_core = 0usize;
        for chunk in rgba.chunks_exact(4) {
            let a = chunk[3];
            if a > 30 && a < 210 {
                semi_translucent += 1;
            } else if a >= 240 {
                opaque_core += 1;
            }
        }
        assert!(semi_translucent > 200, "expected frosted glass translucency");
        assert!(opaque_core > 200, "expected folded satin W core");
    }
}
