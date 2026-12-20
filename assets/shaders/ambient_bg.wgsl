struct AmbientUniform {
    top_color: vec4<f32>,
    bottom_color: vec4<f32>,
    glow_a: vec4<f32>,    // primary_accent.rgb, glow_strength
    glow_b: vec4<f32>,    // secondary_accent.rgb, style_id (0=Waves,1=Aurora,2=Nodes,3=Caustics,4=Image)
    anim: vec4<f32>,      // time_secs, pointer_u, pointer_v, pointer_energy
    ripple: vec4<f32>,    // click_u, click_v, click_age_secs, interactive_amp
    img_info: vec4<f32>,  // has_image, aspect_ratio (screen/img), img_dim, screen_aspect
};

@group(0) @binding(0)
var<uniform> u_amb: AmbientUniform;

@group(0) @binding(1)
var t_bg: texture_2d<f32>;

@group(0) @binding(2)
var s_bg: sampler;

struct VertexOutput {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vid: u32) -> VertexOutput {
    let pos = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    let p = pos[vid];
    var out: VertexOutput;
    out.clip_pos = vec4<f32>(p, 0.0, 1.0);
    out.uv = vec2<f32>((p.x + 1.0) * 0.5, (1.0 - p.y) * 0.5);
    return out;
}

fn stipple_noise(px: vec2<f32>) -> f32 {
    let magic = vec3<f32>(0.06711056, 0.00583715, 52.9829189);
    return fract(magic.z * fract(dot(px, magic.xy)));
}

fn hash21(p: vec2<f32>) -> f32 {
    let p3 = fract(vec3<f32>(p.x, p.y, p.x) * 0.1031);
    let q = p3 + dot(p3, vec3<f32>(p3.y + 33.33, p3.z + 33.33, p3.x + 33.33));
    return fract((q.x + q.y) * q.z);
}

fn wave_height(p: vec2<f32>, t: f32) -> f32 {
    let w1 = sin(p.x * 3.05 + sin(p.y * 2.35 + 0.45 + t * 0.35) * 1.18 + t * 0.22) * 0.5 + 0.5;
    let w2 = cos(p.y * 2.55 - p.x * 1.85 + cos(p.x * 2.15 - t * 0.28) * 0.92) * 0.5 + 0.5;
    let w3 = sin((p.x + p.y) * 1.75 - 0.8 + t * 0.18) * 0.5 + 0.5;
    return smoothstep(0.06, 0.94, w1 * 0.48 + w2 * 0.36 + w3 * 0.16);
}

fn compute_interaction(uv: vec2<f32>, aspect: f32) -> vec4<f32> {
    let amp = clamp(u_amb.ripple.w, 0.0, 1.0);
    let ptr_uv = u_amb.anim.yz;
    let ptr_energy = u_amb.anim.w * amp;
    let d_ptr_v = vec2<f32>((uv.x - ptr_uv.x) * aspect, uv.y - ptr_uv.y);
    let d_ptr = length(d_ptr_v);
    let ptr_halo = exp(-d_ptr * d_ptr * 18.0) * (0.28 + 0.72 * ptr_energy) * amp;

    // Expanding concentric click shockwave ring
    let clk_uv = u_amb.ripple.xy;
    let age = u_amb.ripple.z;
    let d_clk_v = vec2<f32>((uv.x - clk_uv.x) * aspect, uv.y - clk_uv.y);
    let d_clk = length(d_clk_v);
    let radius = age * 0.62;
    let ring_dist = abs(d_clk - radius);
    let ripple_env = exp(-age * 2.1) * step(age, 1.8) * amp;
    let ring = exp(-ring_dist * ring_dist * 420.0) * ripple_env;
    let dir_x = select(d_clk_v.x / max(d_clk, 1e-4), 0.0, d_clk < 1e-4);
    let dir_y = select(d_clk_v.y / max(d_clk, 1e-4), 0.0, d_clk < 1e-4);
    return vec4<f32>(ptr_halo, ring, dir_x * ring + d_ptr_v.x * ptr_halo * 0.25, dir_y * ring + d_ptr_v.y * ptr_halo * 0.25);
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let base = mix(u_amb.top_color.rgb, u_amb.bottom_color.rgb, in.uv.y);
    let luma = dot(base, vec3<f32>(0.2126, 0.7152, 0.0722));
    let is_light = smoothstep(0.42, 0.62, luma);

    let style = i32(round(u_amb.glow_b.w));
    let t = u_amb.anim.x * clamp(u_amb.ripple.w, 0.0, 1.0);
    let aspect = max(u_amb.img_info.w, 0.5);
    let inter = compute_interaction(in.uv, aspect);
    let ptr_halo = inter.x;
    let ring = inter.y;
    let warp_uv = in.uv - inter.zw * 0.032;

    let accent_mix_t = clamp(warp_uv.x * 0.65 + (1.0 - warp_uv.y) * 0.35, 0.0, 1.0);
    let dual_accent = mix(u_amb.glow_b.rgb, u_amb.glow_a.rgb, accent_mix_t);
    let glow_amt = clamp(u_amb.glow_a.a, 0.05, 0.45);
    let grain = (stipple_noise(in.clip_pos.xy) - 0.5) * 0.020;

    // -------------------------------------------------------------------------
    // MODE 4: Custom Image Wallpaper with Cover-Fit Aspect + Interactive Parallax & Ripple
    // -------------------------------------------------------------------------
    if style == 4 && u_amb.img_info.x > 0.5 {
        let ratio = max(u_amb.img_info.y, 0.05);
        let par_amp = clamp(u_amb.ripple.w, 0.0, 1.0);
        let ptr_off = (u_amb.anim.yz - vec2<f32>(0.5, 0.5)) * 0.022 * par_amp;
        var centered = in.uv - vec2<f32>(0.5, 0.5) - ptr_off - inter.zw * 0.018;
        centered *= (1.0 - 0.025 * par_amp); // subtle overscan so parallax never hits border
        if ratio > 1.0 {
            centered.y /= ratio;
        } else {
            centered.x *= ratio;
        }
        let sample_uv = clamp(centered + vec2<f32>(0.5, 0.5), vec2<f32>(0.002), vec2<f32>(0.998));
        var img_col = textureSample(t_bg, s_bg, sample_uv).rgb;

        // Contrast scrim + pointer spotlight + click shockwave highlight
        let dim = clamp(u_amb.img_info.z, 0.0, 0.85);
        img_col = mix(img_col, base, dim);
        img_col += dual_accent * (ptr_halo * 0.14 + ring * 0.28);
        return vec4<f32>(clamp(img_col + vec3<f32>(grain * 0.35), vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
    }

    // -------------------------------------------------------------------------
    // MODE 1: Interactive Silk Aurora Mesh
    // -------------------------------------------------------------------------
    if style == 1 {
        let p = warp_uv;
        let ribbon1 = sin(p.x * 3.8 + t * 0.42 + sin(p.y * 2.7 - t * 0.25) * 1.4) * 0.5 + 0.5;
        let ribbon2 = cos(p.y * 4.4 - p.x * 2.6 + t * 0.34 + cos(p.x * 3.1 + t * 0.21)) * 0.5 + 0.5;
        let band1 = exp(-pow(ribbon1 - 0.52, 2.0) * 11.0);
        let band2 = exp(-pow(ribbon2 - 0.48, 2.0) * 9.0);

        let dark_base = base * 0.65;
        var col = dark_base
            + u_amb.glow_a.rgb * (band1 * (0.34 + glow_amt * 0.85))
            + u_amb.glow_b.rgb * (band2 * (0.30 + glow_amt * 0.85));
        col += dual_accent * (ptr_halo * 0.36 + ring * 0.48);

        let light_col = clamp(
            base - vec3<f32>(0.03) + u_amb.glow_a.rgb * (band1 * 0.18) + u_amb.glow_b.rgb * (band2 * 0.16)
                + dual_accent * (ptr_halo * 0.14 + ring * 0.22),
            vec3<f32>(0.0),
            vec3<f32>(1.0),
        );
        return vec4<f32>(clamp(mix(col, light_col, is_light) + vec3<f32>(grain * 0.7), vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
    }

    // -------------------------------------------------------------------------
    // MODE 2: Interactive Constellation Nodes & Architectural Grid
    // -------------------------------------------------------------------------
    if style == 2 {
        let p_asp = vec2<f32>(warp_uv.x * aspect, warp_uv.y);
        let cell_scale = 11.0;
        let g = p_asp * cell_scale;
        let cid = floor(g);
        let f = fract(g);

        // Soft lattice lines brightening around pointer & click shockwave
        let line_x = smoothstep(0.035, 0.0, abs(f.x - 0.5));
        let line_y = smoothstep(0.035, 0.0, abs(f.y - 0.5));
        let grid_line = max(line_x, line_y);
        let proximity = clamp(ptr_halo * 1.45 + ring * 1.6, 0.04, 1.0);

        // Drifting luminous node inside each cell
        let rnd = hash21(cid);
        let rnd2 = hash21(cid + vec2<f32>(17.3, 41.7));
        let node_pos = vec2<f32>(
            0.5 + 0.26 * sin(t * (0.5 + rnd * 0.6) + rnd * 6.283),
            0.5 + 0.26 * cos(t * (0.45 + rnd2 * 0.6) + rnd2 * 6.283),
        );
        let nd = length(f - node_pos);
        let node_dot = exp(-nd * nd * 68.0) * (0.45 + 0.95 * proximity);

        let dark_col = base * 0.58
            + dual_accent * (grid_line * (0.04 + 0.22 * proximity))
            + mix(u_amb.glow_a.rgb, u_amb.glow_b.rgb, rnd) * (node_dot * (0.42 + glow_amt))
            + dual_accent * (ring * 0.35);

        let light_col = clamp(
            base - dual_accent * (grid_line * (0.02 + 0.08 * proximity)) * 0.4
                + dual_accent * (node_dot * 0.24 + ring * 0.18),
            vec3<f32>(0.0),
            vec3<f32>(1.0),
        );
        return vec4<f32>(clamp(mix(dark_col, light_col, is_light) + vec3<f32>(grain * 0.6), vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
    }

    // -------------------------------------------------------------------------
    // MODE 3: Interactive Liquid Caustics
    // -------------------------------------------------------------------------
    if style == 3 {
        let p = vec2<f32>(warp_uv.x * aspect, warp_uv.y) * 4.2;
        let c1 = sin(p.x * 1.4 + t * 0.75 + cos(p.y * 1.6 - t * 0.52));
        let c2 = cos(p.y * 1.7 - t * 0.64 + sin(p.x * 1.3 + t * 0.48));
        let caustic = pow(1.0 - clamp(abs(c1 + c2) * 0.5, 0.0, 1.0), 4.0);
        let shimmer = pow(clamp((c1 * c2) * 0.5 + 0.5, 0.0, 1.0), 3.0);

        let dark_col = base * 0.54
            + u_amb.glow_a.rgb * (caustic * (0.38 + glow_amt))
            + u_amb.glow_b.rgb * (shimmer * (0.24 + glow_amt * 0.7))
            + dual_accent * (ptr_halo * 0.30 + ring * 0.45);

        let light_col = clamp(
            base + u_amb.glow_a.rgb * (caustic * 0.20) + u_amb.glow_b.rgb * (shimmer * 0.14)
                + dual_accent * (ptr_halo * 0.12 + ring * 0.20),
            vec3<f32>(0.0),
            vec3<f32>(1.0),
        );
        return vec4<f32>(clamp(mix(dark_col, light_col, is_light) + vec3<f32>(grain * 0.6), vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
    }

    // -------------------------------------------------------------------------
    // MODE 0 (Default): Interactive Sculpted 3D Stepped Contour Waves
    // -------------------------------------------------------------------------
    let eps = 0.0035;
    let h = wave_height(warp_uv, t) + ptr_halo * 0.065 + ring * 0.095;
    let hx = wave_height(warp_uv + vec2<f32>(eps, 0.0), t);
    let hy = wave_height(warp_uv + vec2<f32>(0.0, eps), t);
    let grad = vec2<f32>(hx - h, hy - h) / eps;

    let steps = 17.0;
    let scaled = h * steps;
    let terrace = floor(scaled) / steps;
    let frac = fract(scaled);

    let step_shadow = smoothstep(0.0, 0.14, frac);
    let step_rim = (1.0 - smoothstep(0.03, 0.18, frac)) * 0.18;
    let light_dir = normalize(vec2<f32>(0.55, -0.75));
    let slope_lit = clamp(dot(grad, light_dir) * 0.22 + 0.45, 0.0, 1.0);

    let shadow_col = base * 0.34;
    let mid_col = base * 0.92 + vec3<f32>(0.032, 0.036, 0.044);
    let crest_col = base * 1.38 + vec3<f32>(0.095, 0.105, 0.125);

    var dark_wave = mix(shadow_col, mid_col, terrace * 0.75 + slope_lit * 0.25);
    dark_wave = mix(dark_wave, crest_col, smoothstep(0.45, 0.96, h) * 0.52);
    dark_wave = dark_wave * (0.64 + 0.36 * step_shadow) + vec3<f32>(step_rim * 0.16);

    let ridge_mask = smoothstep(0.30, 0.96, h) * (0.45 + 0.55 * slope_lit);
    dark_wave = mix(dark_wave, dark_wave + dual_accent * 0.34, ridge_mask * glow_amt);
    dark_wave += dual_accent * (ptr_halo * 0.24 + ring * 0.40);
    dark_wave = clamp(dark_wave + vec3<f32>(grain), vec3<f32>(0.0), vec3<f32>(1.0));

    let light_relief = (terrace - 0.5) * 0.026 + (step_shadow - 0.5) * 0.012;
    let light_glaze = dual_accent * (ridge_mask * glow_amt * 0.09 + ptr_halo * 0.08 + ring * 0.16);
    let light_col = clamp(base + vec3<f32>(light_relief + grain * 0.35) + light_glaze, vec3<f32>(0.0), vec3<f32>(1.0));

    let final_rgb = mix(dark_wave, light_col, is_light);
    return vec4<f32>(final_rgb, 1.0);
}
