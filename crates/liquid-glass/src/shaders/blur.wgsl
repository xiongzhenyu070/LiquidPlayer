// Dual-Kawase pyramid Gaussian blur (downsample + upsample) for real-time 120Hz backdrop sampling.

struct BlurUniforms {
    texel_size: vec2<f32>,
    offset: f32,
    _pad: f32,
};

@group(0) @binding(0) var src_tex: texture_2d<f32>;
@group(0) @binding(1) var src_sampler: sampler;
@group(0) @binding(2) var<uniform> u_blur: BlurUniforms;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_fullscreen(@builtin(vertex_index) vid: u32) -> VsOut {
    let x = f32(i32(vid & 1u) * 4 - 1);
    let y = f32(i32(vid & 2u) * 2 - 1);
    var out: VsOut;
    out.pos = vec4<f32>(x, y, 0.0, 1.0);
    out.uv = vec2<f32>((x + 1.0) * 0.5, (1.0 - y) * 0.5);
    return out;
}

@fragment
fn fs_downsample(in: VsOut) -> @location(0) vec4<f32> {
    let half_px = u_blur.texel_size * (0.5 + u_blur.offset);
    var sum = textureSample(src_tex, src_sampler, in.uv) * 4.0;
    sum += textureSample(src_tex, src_sampler, in.uv - half_px);
    sum += textureSample(src_tex, src_sampler, in.uv + half_px);
    sum += textureSample(src_tex, src_sampler, in.uv + vec2<f32>(half_px.x, -half_px.y));
    sum += textureSample(src_tex, src_sampler, in.uv + vec2<f32>(-half_px.x, half_px.y));
    let rgb = (sum * 0.125).rgb;
    return vec4<f32>(rgb, 1.0);
}

@fragment
fn fs_upsample(in: VsOut) -> @location(0) vec4<f32> {
    let hp = u_blur.texel_size * (0.5 + u_blur.offset);
    var sum = vec4<f32>(0.0);
    sum += textureSample(src_tex, src_sampler, in.uv + vec2<f32>(-hp.x * 2.0, 0.0));
    sum += textureSample(src_tex, src_sampler, in.uv + vec2<f32>(-hp.x, hp.y)) * 2.0;
    sum += textureSample(src_tex, src_sampler, in.uv + vec2<f32>(0.0, hp.y * 2.0));
    sum += textureSample(src_tex, src_sampler, in.uv + vec2<f32>(hp.x, hp.y)) * 2.0;
    sum += textureSample(src_tex, src_sampler, in.uv + vec2<f32>(hp.x * 2.0, 0.0));
    sum += textureSample(src_tex, src_sampler, in.uv + vec2<f32>(hp.x, -hp.y)) * 2.0;
    sum += textureSample(src_tex, src_sampler, in.uv + vec2<f32>(0.0, -hp.y * 2.0));
    sum += textureSample(src_tex, src_sampler, in.uv + vec2<f32>(-hp.x, -hp.y)) * 2.0;
    let rgb = (sum / 12.0).rgb;
    return vec4<f32>(rgb, 1.0);
}

@fragment
fn fs_passthrough(in: VsOut) -> @location(0) vec4<f32> {
    let rgb = textureSample(src_tex, src_sampler, in.uv).rgb;
    return vec4<f32>(rgb, 1.0);
}
