struct BlurParams {
    texel_size: vec2<f32>,
    offset: f32,
    _pad: f32,
};

@group(0) @binding(0)
var t_src: texture_2d<f32>;

@group(0) @binding(1)
var s_linear: sampler;

@group(0) @binding(2)
var<uniform> u_blur: BlurParams;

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

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let hp = u_blur.texel_size * (0.5 + u_blur.offset);
    var sum = vec4<f32>(0.0);
    sum += textureSample(t_src, s_linear, clamp(in.uv + vec2<f32>(-hp.x * 2.0, 0.0), vec2<f32>(0.0), vec2<f32>(1.0)));
    sum += textureSample(t_src, s_linear, clamp(in.uv + vec2<f32>(-hp.x, hp.y), vec2<f32>(0.0), vec2<f32>(1.0))) * 2.0;
    sum += textureSample(t_src, s_linear, clamp(in.uv + vec2<f32>(0.0, hp.y * 2.0), vec2<f32>(0.0), vec2<f32>(1.0)));
    sum += textureSample(t_src, s_linear, clamp(in.uv + vec2<f32>(hp.x, hp.y), vec2<f32>(0.0), vec2<f32>(1.0))) * 2.0;
    sum += textureSample(t_src, s_linear, clamp(in.uv + vec2<f32>(hp.x * 2.0, 0.0), vec2<f32>(0.0), vec2<f32>(1.0)));
    sum += textureSample(t_src, s_linear, clamp(in.uv + vec2<f32>(hp.x, -hp.y), vec2<f32>(0.0), vec2<f32>(1.0))) * 2.0;
    sum += textureSample(t_src, s_linear, clamp(in.uv + vec2<f32>(0.0, -hp.y * 2.0), vec2<f32>(0.0), vec2<f32>(1.0)));
    sum += textureSample(t_src, s_linear, clamp(in.uv + vec2<f32>(-hp.x, -hp.y), vec2<f32>(0.0), vec2<f32>(1.0))) * 2.0;
    return sum / 12.0;
}
