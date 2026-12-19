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
fn fs_passthrough(in: VsOut) -> @location(0) vec4<f32> {
    return textureSample(src_tex, src_sampler, in.uv);
}

// Secondary-menu backdrop Gaussian blur (Settings, Playlist Drawer, Media Details Modal).
// Reuses BlurUniforms: offset = strength (0..1), _pad = is_light (0.0 dark, 1.0 light).
@fragment
fn fs_backdrop_blur(in: VsOut) -> @location(0) vec4<f32> {
    let strength = clamp(u_blur.offset, 0.0, 1.0);
    let is_light = u_blur._pad > 0.5;
    let lod = mix(0.6, 3.2, strength);
    let radius = u_blur.texel_size * mix(1.0, 12.0, strength);

    var sum = textureSampleLevel(src_tex, src_sampler, in.uv, lod) * 0.24;
    let d1 = vec2<f32>(radius.x, 0.0);
    let d2 = vec2<f32>(0.0, radius.y);
    let d3 = radius * 0.72;
    sum += textureSampleLevel(src_tex, src_sampler, clamp(in.uv + d1, vec2<f32>(0.002), vec2<f32>(0.998)), lod) * 0.10;
    sum += textureSampleLevel(src_tex, src_sampler, clamp(in.uv - d1, vec2<f32>(0.002), vec2<f32>(0.998)), lod) * 0.10;
    sum += textureSampleLevel(src_tex, src_sampler, clamp(in.uv + d2, vec2<f32>(0.002), vec2<f32>(0.998)), lod) * 0.10;
    sum += textureSampleLevel(src_tex, src_sampler, clamp(in.uv - d2, vec2<f32>(0.002), vec2<f32>(0.998)), lod) * 0.10;
    sum += textureSampleLevel(src_tex, src_sampler, clamp(in.uv + d3, vec2<f32>(0.002), vec2<f32>(0.998)), lod) * 0.09;
    sum += textureSampleLevel(src_tex, src_sampler, clamp(in.uv - d3, vec2<f32>(0.002), vec2<f32>(0.998)), lod) * 0.09;
    sum += textureSampleLevel(src_tex, src_sampler, clamp(in.uv + vec2<f32>(d3.x, -d3.y), vec2<f32>(0.002), vec2<f32>(0.998)), lod) * 0.09;
    sum += textureSampleLevel(src_tex, src_sampler, clamp(in.uv + vec2<f32>(-d3.x, d3.y), vec2<f32>(0.002), vec2<f32>(0.998)), lod) * 0.09;

    let scrim_rgb = select(vec3<f32>(0.04, 0.05, 0.08), vec3<f32>(0.93, 0.95, 0.98), is_light);
    let scrim_a = strength * select(0.42, 0.34, is_light);
    let out_rgb = mix(sum.rgb, scrim_rgb, scrim_a);
    let out_a = clamp(max(sum.a, strength * 0.45), 0.0, 1.0);
    return vec4<f32>(out_rgb, out_a);
}
