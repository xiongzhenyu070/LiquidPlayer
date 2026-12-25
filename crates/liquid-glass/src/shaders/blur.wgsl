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
    return sum * 0.125;
}

@fragment
fn fs_passthrough(in: VsOut) -> @location(0) vec4<f32> {
    return textureSample(src_tex, src_sampler, in.uv);
}

// Secondary-menu backdrop Gaussian blur (Settings, Playlist Drawer, Media Details Modal).
// Reuses BlurUniforms: offset = strength (0..1). Preserves premultiplied alpha so Win11 Acrylic stays translucent.
@fragment
fn fs_backdrop_blur(in: VsOut) -> @location(0) vec4<f32> {
    let strength = clamp(u_blur.offset, 0.0, 1.0);
    let lod = mix(0.5, 2.8, strength);
    let radius = u_blur.texel_size * mix(1.0, 18.0, strength);
    let uv_min = vec2<f32>(0.002);
    let uv_max = vec2<f32>(0.998);

    // 13-tap dual-ring premultiplied Gaussian kernel (weights: 0.20 + 4*0.09 + 8*0.055 = 1.00)
    var sum = textureSampleLevel(src_tex, src_sampler, clamp(in.uv, uv_min, uv_max), lod) * 0.20;

    let w_in = 0.09;
    for (var i = 0u; i < 4u; i = i + 1u) {
        let ang = f32(i) * 1.5707963 + 0.39269908;
        let ofs = vec2<f32>(cos(ang), sin(ang)) * radius * 0.50;
        sum += textureSampleLevel(src_tex, src_sampler, clamp(in.uv + ofs, uv_min, uv_max), lod) * w_in;
    }

    let w_out = 0.055;
    for (var j = 0u; j < 8u; j = j + 1u) {
        let ang = f32(j) * 0.78539816 + 0.19634954;
        let ofs = vec2<f32>(cos(ang), sin(ang)) * radius;
        sum += textureSampleLevel(src_tex, src_sampler, clamp(in.uv + ofs, uv_min, uv_max), lod) * w_out;
    }

    let centered = in.uv - vec2<f32>(0.5, 0.5);
    let vig = 1.0 - dot(centered, centered) * (0.22 * strength);
    return clamp(vec4<f32>(sum.rgb * vig, sum.a), vec4<f32>(0.0), vec4<f32>(1.0));
}

// 4-tap bilinear box downsample into 32x18 Rgba8Unorm grid for non-blocking CPU luminance probing.
@fragment
fn fs_luma_probe(in: VsOut) -> @location(0) vec4<f32> {
    let q = u_blur.texel_size * 0.25;
    let uv_min = vec2<f32>(0.002);
    let uv_max = vec2<f32>(0.998);
    var avg = textureSampleLevel(src_tex, src_sampler, clamp(in.uv + vec2<f32>(-q.x, -q.y), uv_min, uv_max), 0.0);
    avg += textureSampleLevel(src_tex, src_sampler, clamp(in.uv + vec2<f32>(q.x, -q.y), uv_min, uv_max), 0.0);
    avg += textureSampleLevel(src_tex, src_sampler, clamp(in.uv + vec2<f32>(-q.x, q.y), uv_min, uv_max), 0.0);
    avg += textureSampleLevel(src_tex, src_sampler, clamp(in.uv + vec2<f32>(q.x, q.y), uv_min, uv_max), 0.0);
    return clamp(avg * 0.25, vec4<f32>(0.0), vec4<f32>(1.0));
}
