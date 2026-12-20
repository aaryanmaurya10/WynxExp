struct Globals {
    screen_size: vec2<f32>,
    anim_time: f32,
    border_glow_strength: f32,
    border_glow_a: vec4<f32>,
    border_glow_b: vec4<f32>,
};

@group(0) @binding(0)
var<uniform> u_globals: Globals;

@group(1) @binding(0)
var t_scene: texture_2d<f32>;

@group(1) @binding(1)
var t_blur: texture_2d<f32>;

@group(1) @binding(2)
var s_linear: sampler;

struct GlassInstance {
    @location(0) rect: vec4<f32>,    // x, y, w, h (logical/pixel coords matching screen_size)
    @location(1) tint: vec4<f32>,    // r, g, b, tint_opacity
    @location(2) params: vec4<f32>,  // radius, bevel_width, refract_strength, blur_mix
    @location(3) optics: vec4<f32>,  // chromatic_aberration, specular_brightness, contrast_boost, noise_strength
};

struct VertexOutput {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) local_pos: vec2<f32>,
    @location(1) half_size: vec2<f32>,
    @location(2) screen_pos: vec2<f32>,
    @location(3) tint: vec4<f32>,
    @location(4) params: vec4<f32>,
    @location(5) optics: vec4<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vid: u32, inst: GlassInstance) -> VertexOutput {
    let corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 1.0),
    );
    let c = corners[vid];
    let pad = 2.5;
    let pos = inst.rect.xy - vec2<f32>(pad, pad) + c * (inst.rect.zw + vec2<f32>(pad * 2.0, pad * 2.0));
    let ndc = vec2<f32>(
        (pos.x / u_globals.screen_size.x) * 2.0 - 1.0,
        1.0 - (pos.y / u_globals.screen_size.y) * 2.0,
    );

    let center = inst.rect.xy + inst.rect.zw * 0.5;
    var out: VertexOutput;
    out.clip_pos = vec4<f32>(ndc, 0.0, 1.0);
    out.local_pos = pos - center;
    out.half_size = inst.rect.zw * 0.5;
    out.screen_pos = pos;
    out.tint = inst.tint;
    out.params = inst.params;
    out.optics = inst.optics;
    return out;
}

fn sd_rounded_box(p: vec2<f32>, b: vec2<f32>, r: f32) -> f32 {
    let q = abs(p) - b + vec2<f32>(r, r);
    return min(max(q.x, q.y), 0.0) + length(max(q, vec2<f32>(0.0, 0.0))) - r;
}

fn grad_rounded_box(p: vec2<f32>, b: vec2<f32>, r: f32) -> vec2<f32> {
    let s = sign(p);
    let q = abs(p) - b + vec2<f32>(r, r);
    var g: vec2<f32>;
    if q.x > 0.0 && q.y > 0.0 {
        g = normalize(q);
    } else if q.x > q.y {
        g = vec2<f32>(1.0, 0.0);
    } else {
        g = vec2<f32>(0.0, 1.0);
    }
    return g * s;
}

fn interleaved_gradient_noise(px: vec2<f32>) -> f32 {
    let magic = vec3<f32>(0.06711056, 0.00583715, 52.9829189);
    return fract(magic.z * fract(dot(px, magic.xy)));
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let max_r = min(in.half_size.x, in.half_size.y);
    let radius = clamp(in.params.x, 0.0, max_r);
    let bevel_w = max(in.params.y, 1.0);
    let refract_px = in.params.z;
    let blur_mix = clamp(in.params.w, 0.0, 1.0);

    let ca_px = in.optics.x;
    let spec_bright = in.optics.y;
    let contrast_boost = in.optics.z;
    let noise_amt = in.optics.w;

    let d = sd_rounded_box(in.local_pos, in.half_size, radius);
    let aa = 0.85;
    let mask = 1.0 - smoothstep(-aa, aa, d);
    let glow_k = clamp(u_globals.border_glow_strength, 0.0, 2.0);
    let outer_halo = select(0.0, exp(-max(d, 0.0) * 0.85) * 0.28 * glow_k, glow_k > 0.01 && d < 3.0);
    let final_alpha = clamp(max(mask, outer_halo), 0.0, 1.0);
    if final_alpha <= 0.002 {
        discard;
    }

    let n = grad_rounded_box(in.local_pos, in.half_size, radius);

    // Curved meniscus bevel factor: 0.0 in flat interior, smoothly curving up to 1.0 at rim.
    let bevel_t = clamp(1.0 + d / bevel_w, 0.0, 1.0);
    let lens_curve = pow(smoothstep(0.0, 1.0, bevel_t), 2.15);

    let base_uv = in.screen_pos / u_globals.screen_size;
    let inv_screen = vec2<f32>(1.0, 1.0) / u_globals.screen_size;

    // Bend background inward along curved glass meniscus + dispersive RGB edge fringe.
    let disp_uv = -n * (refract_px * lens_curve) * inv_screen;
    let ca_uv = n * (ca_px * lens_curve) * inv_screen;

    let uv_r = clamp(base_uv + disp_uv + ca_uv, vec2<f32>(0.001), vec2<f32>(0.999));
    let uv_g = clamp(base_uv + disp_uv, vec2<f32>(0.001), vec2<f32>(0.999));
    let uv_b = clamp(base_uv + disp_uv - ca_uv, vec2<f32>(0.001), vec2<f32>(0.999));

    let blur_rgb = vec3<f32>(
        textureSample(t_blur, s_linear, uv_r).r,
        textureSample(t_blur, s_linear, uv_g).g,
        textureSample(t_blur, s_linear, uv_b).b,
    );
    let sharp_rgb = vec3<f32>(
        textureSample(t_scene, s_linear, uv_r).r,
        textureSample(t_scene, s_linear, uv_g).g,
        textureSample(t_scene, s_linear, uv_b).b,
    );

    // Optical edge sharpening inside the glass bevel meniscus.
    let effective_blur = blur_mix * (1.0 - 0.55 * lens_curve);
    var backdrop = mix(sharp_rgb, blur_rgb, effective_blur);

    // Contrast & subtle saturation lift inside glass volume.
    backdrop = clamp((backdrop - vec3<f32>(0.5)) * contrast_boost + vec3<f32>(0.5), vec3<f32>(0.0), vec3<f32>(1.0));

    // Inner meniscus shadow curve (creates thick crystal lens wall right inside the rim).
    let inner_lip_shade = smoothstep(-5.5, -2.0, d) * (1.0 - smoothstep(-2.0, -0.5, d));
    var col = mix(backdrop, in.tint.rgb, clamp(in.tint.a, 0.0, 1.0));
    col *= 1.0 - inner_lip_shade * (0.09 + 0.10 * clamp(spec_bright, 0.0, 1.0));

    // Dual-lip optical catchlights (top-left primary key + bottom-right opposing meniscus glint).
    let key_dir = normalize(vec2<f32>(-0.35, -0.94));
    let kd = max(dot(n, key_dir), 0.0);
    let bd = max(dot(n, -key_dir), 0.0);
    let key_fresnel = kd * sqrt(kd);
    let bounce_fresnel = bd * bd * 0.72;
    let rim_band = smoothstep(-2.0, -0.15, d);
    let bevel_sq = bevel_t * bevel_t;
    let bevel_glow = bevel_sq * bevel_t * 0.14 * spec_bright;

    let specular = (0.28 + 0.92 * (key_fresnel + bounce_fresnel)) * rim_band * spec_bright + bevel_glow;
    col += vec3<f32>(0.95, 0.97, 1.0) * specular;

    if glow_k > 0.01 {
        let angle = atan2(in.local_pos.y, in.local_pos.x);
        let grad_t = 0.5 + 0.5 * sin(angle * 2.0 + u_globals.anim_time * 1.15);
        let grad_rgb = mix(u_globals.border_glow_a.rgb, u_globals.border_glow_b.rgb, grad_t);
        let stroke = smoothstep(-2.3, -0.35, d) * (1.0 - smoothstep(-0.15, 1.35, d));
        let inner_bloom = exp(-abs(d) * 0.42) * 0.20;
        col += grad_rgb * (stroke * 0.44 + inner_bloom) * glow_k;
    }

    // Interleaved gradient noise dither removes 8-bit quantization banding.
    let dither = (interleaved_gradient_noise(in.screen_pos) - 0.5) * noise_amt;
    col = clamp(col + vec3<f32>(dither), vec3<f32>(0.0), vec3<f32>(1.0));

    return vec4<f32>(col, final_alpha);
}
