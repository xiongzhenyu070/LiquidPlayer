@group(0) @binding(0) var scene_tex: texture_2d<f32>;
@group(0) @binding(1) var<uniform> u_bridge: vec4<f32>; // x = is_light (1.0 light, 0.0 dark)

struct VsOut {
    @builtin(position) pos: vec4<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vid: u32) -> VsOut {
    let x = f32(i32(vid & 1u) * 4 - 1);
    let y = f32(i32(vid & 2u) * 2 - 1);
    var out: VsOut;
    out.pos = vec4<f32>(x, y, 0.0, 1.0);
    return out;
}

// Flattens translucent Win11 Acrylic areas over an estimated Acrylic luminance base
// so `liquid-rust` computes crystal-clear refraction & tone mapping on true perceived brightness,
// while writing `alpha = 0.0` so `liquid-rust`'s output alpha becomes an exact anti-aliased
// mask of all glass shapes + drop shadows.
@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let px = vec2<i32>(in.pos.xy);
    let s = textureLoad(scene_tex, px, 0);
    let is_light = u_bridge.x > 0.5;
    let virtual_acrylic = select(
        vec3<f32>(0.13, 0.145, 0.185),
        vec3<f32>(0.85, 0.88, 0.925),
        is_light
    );
    let flat_rgb = clamp(s.rgb + virtual_acrylic * (1.0 - s.a), vec3<f32>(0.0), vec3<f32>(1.0));
    return vec4<f32>(flat_rgb, 0.0);
}
