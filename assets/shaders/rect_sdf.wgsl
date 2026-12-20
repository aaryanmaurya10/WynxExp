struct Globals {
    screen_size: vec2<f32>,
    anim_time: f32,
    border_glow_strength: f32,
    border_glow_a: vec4<f32>,
    border_glow_b: vec4<f32>,
};

@group(0) @binding(0)
var<uniform> u_globals: Globals;

struct InstanceInput {
    @location(0) rect: vec4<f32>,        // x, y, w, h
    @location(1) fill: vec4<f32>,        // r, g, b, a
    @location(2) border: vec4<f32>,      // r, g, b, a
    @location(3) params: vec4<f32>,      // radius, border_width, 0, 0
};

struct VertexOutput {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) local_pos: vec2<f32>,
    @location(1) half_size: vec2<f32>,
    @location(2) fill: vec4<f32>,
    @location(3) border: vec4<f32>,
    @location(4) params: vec4<f32>,
};

@vertex
fn vs_main(
    @builtin(vertex_index) vid: u32,
    inst: InstanceInput,
) -> VertexOutput {
    // Expand quad by 1px for crisp outer anti-aliasing.
    let corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 1.0),
    );
    let uv = corners[vid];
    let pad = 1.0;
    let pos = inst.rect.xy - vec2<f32>(pad, pad) + uv * (inst.rect.zw + vec2<f32>(pad * 2.0, pad * 2.0));
    let ndc = vec2<f32>(
        (pos.x / u_globals.screen_size.x) * 2.0 - 1.0,
        1.0 - (pos.y / u_globals.screen_size.y) * 2.0,
    );

    let center = inst.rect.xy + inst.rect.zw * 0.5;
    var out: VertexOutput;
    out.clip_pos = vec4<f32>(ndc, 0.0, 1.0);
    out.local_pos = pos - center;
    out.half_size = inst.rect.zw * 0.5;
    out.fill = inst.fill;
    out.border = inst.border;
    out.params = inst.params;
    return out;
}

fn sd_rounded_box(p: vec2<f32>, b: vec2<f32>, r: f32) -> f32 {
    let q = abs(p) - b + vec2<f32>(r, r);
    return min(max(q.x, q.y), 0.0) + length(max(q, vec2<f32>(0.0, 0.0))) - r;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let max_r = min(in.half_size.x, in.half_size.y);
    let radius = clamp(in.params.x, 0.0, max_r);
    let border_w = max(in.params.y, 0.0);

    let d = sd_rounded_box(in.local_pos, in.half_size, radius);
    let aa = 0.75;
    let outer_alpha = 1.0 - smoothstep(-aa, aa, d);
    if outer_alpha <= 0.001 {
        discard;
    }

    var col = in.fill;
    if border_w > 0.0 {
        let inner_t = smoothstep(-border_w - aa, -border_w + aa, d);
        var bcol = in.border;
        if in.params.z > 0.5 && u_globals.border_glow_strength > 0.01 {
            let angle = atan2(in.local_pos.y, in.local_pos.x);
            let grad_t = 0.5 + 0.5 * sin(angle * 2.0 + u_globals.anim_time * 1.15);
            let grad_rgb = mix(u_globals.border_glow_a.rgb, u_globals.border_glow_b.rgb, grad_t);
            let gk = clamp(u_globals.border_glow_strength, 0.0, 1.6);
            bcol = vec4<f32>(mix(bcol.rgb, grad_rgb * (0.9 + 0.25 * gk), 0.85), max(bcol.a, 0.78));
        }
        col = mix(in.fill, bcol, inner_t);
    }

    return vec4<f32>(col.rgb, col.a * outer_alpha);
}
