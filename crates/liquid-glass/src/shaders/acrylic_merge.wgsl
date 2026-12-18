@group(0) @binding(0) var m_scene_tex: texture_2d<f32>;
@group(0) @binding(1) var m_content_srgb: texture_2d<f32>;
@group(0) @binding(2) var m_glass_srgb: texture_2d<f32>;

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

// Extracts `liquid-rust`'s exact premultiplied glass + shadow contribution in linear space
// and composites it over the real translucent `scene_tex`, keeping 100% pure Win11 Acrylic
// outside glass and crisp, luminous Apple Liquid Glass inside.
@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let px = vec2<i32>(in.pos.xy);
    let s = textureLoad(m_scene_tex, px, 0);
    let g_lin = textureLoad(m_glass_srgb, px, 0);
    if (g_lin.a <= 0.0005) {
        return s;
    }

    let c_lin = textureLoad(m_content_srgb, px, 0);
    let glass_premul_lin = max(g_lin.rgb - c_lin.rgb * (1.0 - g_lin.a), vec3<f32>(0.0));
    let glass_col_lin = clamp(glass_premul_lin / max(g_lin.a, 1e-4), vec3<f32>(0.0), vec3<f32>(1.0));
    let glass_col_srgb = pow(glass_col_lin, vec3<f32>(1.0 / 2.2));

    // Keep glass pills slightly breathable over empty Win11 Acrylic while 100% opaque over cards/video
    let glass_strength = mix(0.88, 1.0, s.a);
    let eff_a = clamp(g_lin.a * glass_strength, 0.0, 1.0);
    let out_rgb = glass_col_srgb * eff_a + s.rgb * (1.0 - eff_a);
    let out_a = eff_a + s.a * (1.0 - eff_a);
    return vec4<f32>(clamp(out_rgb, vec3<f32>(0.0), vec3<f32>(1.0)), clamp(out_a, 0.0, 1.0));
}
