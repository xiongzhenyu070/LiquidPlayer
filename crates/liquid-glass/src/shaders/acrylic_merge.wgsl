@group(0) @binding(0) var m_scene_tex: texture_2d<f32>;
@group(0) @binding(1) var m_content_srgb: texture_2d<f32>;
@group(0) @binding(2) var m_glass_srgb: texture_2d<f32>;
@group(0) @binding(3) var<uniform> u_bridge: vec4<f32>; // x = is_light, y = glass_opacity (0..1), z = time, w = is_home + 2*is_candy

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
// and composites it over the real translucent `scene_tex`:
// - Preserves sharp optical refraction bevels, chromatic dispersion, dark creases & speculars
//   at high fidelity even over empty Win11 Acrylic (`optical_delta`), while keeping the flat
//   interior crystal-clear (scaled down to ~0 at `glass_opacity == 0` so there is zero milky fog).
// - Over scrolling video cards or playing video (high `s.a`): smoothly ramps to 1.0 for full
//   real-time optical Snell refraction & chromatic dispersion of live content.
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

    let glass_op = clamp(u_bridge.y, 0.0, 1.0);
    // Measure how much the lens optically deviated from the underlying virtual acrylic
    // (high at refracted bevels, chromatic dispersion, speculars & dark inner crease; ~0 in flat center)
    let optical_delta = clamp(length(glass_col_lin - c_lin.rgb) * 3.2, 0.0, 1.0);
    let interior_strength = pow(glass_op, 1.45) * 0.52;
    let bevel_presence = smoothstep(0.05, 0.42, optical_delta) * 0.78;
    let empty_strength = max(interior_strength, bevel_presence);

    // Home vs Playing thresholds: on Home the scene alpha is mostly
    // the translucent ambient tint, so require much stronger content
    // alpha before ramping to full refraction — otherwise faint
    // residual alpha (e.g. right after returning from playback) gets
    // amplified into a visible ghost. Playing (audio stage / chrome
    // over content) keeps the sensitive ramp.
    let is_home = (u_bridge.w - floor(u_bridge.w * 0.5) * 2.0) > 0.5;
    let content_presence = select(
        smoothstep(0.10, 0.55, s.a),
        smoothstep(0.38, 0.88, s.a),
        is_home
    );
    // On Home, empty-area glass is only card bevels over real DWM acrylic:
    // keep it subtle so the virtual field never paints a pale sheet over
    // dark desktop/content. Full strength only where real content is.
    let home_empty = select(empty_strength, empty_strength * 0.25, is_home);
    let glass_strength = mix(home_empty, 1.0, content_presence);
    let eff_a = clamp(g_lin.a * glass_strength, 0.0, 1.0);
    let out_rgb = glass_col_srgb * eff_a + s.rgb * (1.0 - eff_a);
    let out_a = eff_a + s.a * (1.0 - eff_a);
    return vec4<f32>(clamp(out_rgb, vec3<f32>(0.0), vec3<f32>(1.0)), clamp(out_a, 0.0, 1.0));
}
