struct Globals {
    screen_size: vec2<f32>,
    anim_time: f32,
    border_glow_strength: f32,
    border_glow_a: vec4<f32>,
    border_glow_b: vec4<f32>,
};

@group(0) @binding(0)
var<uniform> u_globals: Globals;

struct ShadowInstance {
    @location(0) rect: vec4<f32>,   // x, y, w, h
    @location(1) color: vec4<f32>,  // r, g, b, alpha
    @location(2) params: vec4<f32>, // radius, sigma, offset_x, offset_y
};

struct VertexOutput {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) local_pos: vec2<f32>,
    @location(1) half_size: vec2<f32>,
    @location(2) color: vec4<f32>,
    @location(3) params: vec4<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vid: u32, inst: ShadowInstance) -> VertexOutput {
    let corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 1.0),
    );
    let c = corners[vid];
    let sigma = max(inst.params.y, 1.0);
    let pad = sigma * 2.5;
    let shifted_xy = inst.rect.xy + inst.params.zw;
    let pos = shifted_xy - vec2<f32>(pad, pad) + c * (inst.rect.zw + vec2<f32>(pad * 2.0, pad * 2.0));
    let ndc = vec2<f32>(
        (pos.x / u_globals.screen_size.x) * 2.0 - 1.0,
        1.0 - (pos.y / u_globals.screen_size.y) * 2.0,
    );

    let center = shifted_xy + inst.rect.zw * 0.5;
    var out: VertexOutput;
    out.clip_pos = vec4<f32>(ndc, 0.0, 1.0);
    out.local_pos = pos - center;
    out.half_size = inst.rect.zw * 0.5;
    out.color = inst.color;
    out.params = inst.params;
    return out;
}

fn sd_rounded_box(p: vec2<f32>, b: vec2<f32>, r: f32) -> f32 {
    let q = abs(p) - b + vec2<f32>(r, r);
    return min(max(q.x, q.y), 0.0) + length(max(q, vec2<f32>(0.0, 0.0))) - r;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let r = clamp(in.params.x, 0.0, min(in.half_size.x, in.half_size.y));
    let sigma = max(in.params.y, 1.0);
    let d = sd_rounded_box(in.local_pos, in.half_size, r);

    // Smooth analytical Gaussian-like falloff outside the glass silhouette.
    let falloff = exp(-max(d, 0.0) * max(d, 0.0) / (2.0 * sigma * sigma));
    let inner_mask = smoothstep(0.0, 2.0, d + sigma * 0.45);
    let alpha = in.color.a * falloff * inner_mask;
    if alpha <= 0.002 {
        discard;
    }
    return vec4<f32>(in.color.rgb, alpha);
}
