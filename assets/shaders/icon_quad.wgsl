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
var t_atlas: texture_2d<f32>;

@group(1) @binding(1)
var s_atlas: sampler;

struct IconInstance {
    @location(0) rect: vec4<f32>,    // x, y, w, h
    @location(1) uv_rect: vec4<f32>, // u0, v0, u1, v1
    @location(2) tint: vec4<f32>,
};

struct VertexOutput {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) tint: vec4<f32>,
};

@vertex
fn vs_main(
    @builtin(vertex_index) vid: u32,
    inst: IconInstance,
) -> VertexOutput {
    let corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 1.0),
    );
    let c = corners[vid];
    let pos = inst.rect.xy + c * inst.rect.zw;
    let ndc = vec2<f32>(
        (pos.x / u_globals.screen_size.x) * 2.0 - 1.0,
        1.0 - (pos.y / u_globals.screen_size.y) * 2.0,
    );

    var out: VertexOutput;
    out.clip_pos = vec4<f32>(ndc, 0.0, 1.0);
    out.uv = mix(inst.uv_rect.xy, inst.uv_rect.zw, c);
    out.tint = inst.tint;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let tex = textureSample(t_atlas, s_atlas, in.uv);
    return tex * in.tint;
}
