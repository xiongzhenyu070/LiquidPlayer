// Crystal-clear Liquid Glass card lens shader for `UiLayer::Content` video items.
// Renders directly into `scene_tex` right after `ambient_video` and BEFORE crisp unmasked
// thumbnails & text (zero texture read/write hazard), so Layer 0 is Win11 Acrylic while
// Layer 1 video cards unmistakably wear sculpted Liquid Glass plates with Fresnel bevels,
// inner optical refraction rims, jelly click physics, and responsive `glass_opacity`.

struct GlassGlobals {
    screen_size: vec2<f32>,
    mouse_pos: vec2<f32>,
    time: f32,
    dpi_scale: f32,
    theme_mode: f32,
    light_mode: f32,
    hdr_mode: f32,
    sdr_white_scale: f32,
    glass_clarity: f32,
    glass_opacity: f32,
};

struct GlassPanel {
    @location(0) rect: vec4<f32>,
    @location(1) style: vec4<f32>,
    @location(2) tint: vec4<f32>,
    @location(3) interaction: vec4<f32>,
    @location(4) icon_info: vec4<f32>,
    @location(5) motion: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u_glob: GlassGlobals;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) frag_px: vec2<f32>,
    @location(1) rect: vec4<f32>,
    @location(2) style: vec4<f32>,
    @location(3) tint: vec4<f32>,
    @location(4) interaction: vec4<f32>,
};

@vertex
fn vs_card_glass(@builtin(vertex_index) vid: u32, inst: GlassPanel) -> VsOut {
    var quad = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(1.0, 1.0)
    );
    let q = quad[vid];
    let dpi = max(u_glob.dpi_scale, 1.0);
    let margin = 24.0 * dpi;
    let hover = inst.interaction.x;
    let press = inst.interaction.y;
    let scale = 1.0 + hover * 0.016 - press * 0.022;
    let sx = scale + inst.motion.x * 0.036;
    let sy = scale + inst.motion.y * 0.036;
    let center = inst.rect.xy + inst.rect.zw * 0.5;
    let scaled_size = vec2<f32>(inst.rect.z * sx, inst.rect.w * sy);
    let scaled_rect = vec4<f32>(center - scaled_size * 0.5, scaled_size);

    let px = (scaled_rect.xy - vec2<f32>(margin)) + q * (scaled_rect.zw + vec2<f32>(margin * 2.0));
    let ndc_x = (px.x / max(u_glob.screen_size.x, 1.0)) * 2.0 - 1.0;
    let ndc_y = 1.0 - (px.y / max(u_glob.screen_size.y, 1.0)) * 2.0;

    var out: VsOut;
    out.pos = vec4<f32>(ndc_x, ndc_y, 0.0, 1.0);
    out.frag_px = px;
    out.rect = scaled_rect;
    out.style = inst.style;
    out.tint = inst.tint;
    out.interaction = inst.interaction;
    return out;
}

fn sd_round_box(p: vec2<f32>, b: vec2<f32>, r: f32) -> f32 {
    let rr = min(r, min(b.x, b.y));
    let q = abs(p) - b + vec2<f32>(rr);
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - rr;
}

@fragment
fn fs_card_glass(in: VsOut) -> @location(0) vec4<f32> {
    let opacity = clamp(in.style.w, 0.0, 1.0);
    if (opacity <= 0.002) {
        discard;
    }

    let dpi = max(u_glob.dpi_scale, 1.0);
    let is_light = u_glob.light_mode > 0.5;
    let is_candy = u_glob.theme_mode > 0.5;
    let g_op = clamp(u_glob.glass_opacity, 0.0, 1.0);
    let hover = in.interaction.x;
    let click_glow = clamp(in.interaction.z, 0.0, 1.4);
    let center = in.rect.xy + in.rect.zw * 0.5;
    let half_sz = max(in.rect.zw * 0.5, vec2<f32>(1.0));
    let local_p = in.frag_px - center;
    let radius = in.style.x;

    let d = sd_round_box(local_p, half_sz, radius);
    let box_mask = 1.0 - smoothstep(-0.75, 0.75, d);

    // Floating glass elevation shadow over Win11 Acrylic
    let d_shadow = sd_round_box(local_p - vec2<f32>(0.0, (6.0 + hover * 5.0) * dpi), half_sz, radius);
    let shadow_blur = (14.0 + hover * 7.0) * dpi;
    let shadow_a = exp(-max(d_shadow, 0.0) / max(shadow_blur, 1.0))
        * (1.0 - box_mask)
        * select(0.24 + hover * 0.14, 0.11 + hover * 0.08, is_light);

    if (box_mask <= 0.001) {
        let sa = shadow_a * opacity;
        if (sa <= 0.002) {
            discard;
        }
        return vec4<f32>(0.0, 0.0, 0.0, sa);
    }

    // Analytical rounded-box outward normal for true optical Fresnel bevel
    let eps = 0.75;
    let gx = sd_round_box(local_p + vec2<f32>(eps, 0.0), half_sz, radius)
           - sd_round_box(local_p - vec2<f32>(eps, 0.0), half_sz, radius);
    let gy = sd_round_box(local_p + vec2<f32>(0.0, eps), half_sz, radius)
           - sd_round_box(local_p - vec2<f32>(0.0, eps), half_sz, radius);
    let grad2 = normalize(vec2<f32>(gx, gy) + vec2<f32>(1e-5, 0.0));

    let dist_in = max(-d, 0.0);
    // Double-layered Liquid Glass lens rim: sharp outer edge + soft inner refraction band
    let fresnel_rim = exp(-dist_in / (2.1 * dpi));
    let inner_refract = exp(-pow((dist_in - 3.6 * dpi) / (3.2 * dpi), 2.0));
    let outer_line = exp(-dist_in / (0.95 * dpi));

    let light_dir = normalize(vec2<f32>(-0.52, -0.85));
    let dir_spec = pow(max(dot(grad2, light_dir), 0.0), 1.9);
    let bounce_spec = pow(max(dot(grad2, -light_dir), 0.0), 2.4) * 0.58;
    let mouse_sheen = exp(-length(in.frag_px - u_glob.mouse_pos) / (155.0 * dpi)) * (0.18 + hover * 0.28);

    let panel_u = clamp((local_p.x + half_sz.x) / max(in.rect.z, 1.0), 0.0, 1.0);
    let panel_v = clamp((local_p.y + half_sz.y) / max(in.rect.w, 1.0), 0.0, 1.0);
    let diag_sheen = pow(clamp(1.0 - abs((panel_u * 0.65 + panel_v) - 0.36) * 2.8, 0.0, 1.0), 3.0)
        * (0.045 + hover * 0.065);
    let top_gloss = pow(clamp(1.0 - panel_v * 1.65, 0.0, 1.0), 2.2) * (0.06 + g_op * 0.06 + hover * 0.05);

    // Crystal-clear Liquid Glass body with delicate ambient color tint (responsive to `glass_opacity`)
    let candy_pastel = mix(vec3<f32>(0.70, 0.89, 1.0), vec3<f32>(0.97, 0.78, 1.0), panel_u);
    let base_col = select(
        select(
            mix(vec3<f32>(0.15, 0.19, 0.28), in.tint.rgb, 0.24),
            mix(vec3<f32>(0.98, 0.99, 1.0), in.tint.rgb, 0.14),
            is_light
        ),
        select(
            mix(candy_pastel, vec3<f32>(0.96, 0.99, 1.0), 0.30),
            mix(vec3<f32>(0.98, 0.99, 1.0), candy_pastel, 0.26),
            is_light
        ),
        is_candy
    );
    let base_a = select(
        0.05 + g_op * 0.34 + hover * 0.06,
        0.07 + g_op * 0.40 + hover * 0.07,
        is_light
    );

    // Subtle prismatic chromatic edge catchlight so cards unmistakably read as Liquid Glass
    let prism_col = mix(
        mix(vec3<f32>(0.82, 0.94, 1.0), vec3<f32>(1.0, 0.96, 0.92), panel_u),
        mix(vec3<f32>(0.74, 0.92, 1.0), vec3<f32>(1.0, 0.82, 0.98), panel_u),
        select(0.28, 0.85, is_candy)
    );
    let spec_a = clamp(
        fresnel_rim * (0.34 + dir_spec * 0.56 + bounce_spec * 0.32 + mouse_sheen + hover * 0.22)
        + inner_refract * (0.14 + dir_spec * 0.18 + hover * 0.10)
        + top_gloss
        + diag_sheen,
        0.0,
        0.90
    );

    let line_a = outer_line * select(0.24 + hover * 0.16, 0.18 + hover * 0.12, is_light);
    let line_col = select(
        select(vec3<f32>(0.94, 0.97, 1.0), vec3<f32>(0.12, 0.18, 0.32), is_light),
        select(vec3<f32>(0.84, 0.94, 1.0), vec3<f32>(0.34, 0.48, 0.78), is_light),
        is_candy
    );

    var rgb = base_col * base_a;
    var a = base_a;
    rgb = prism_col * spec_a + rgb * (1.0 - spec_a);
    a = spec_a + a * (1.0 - spec_a);
    rgb = line_col * line_a + rgb * (1.0 - line_a);
    a = line_a + a * (1.0 - line_a);

    // Tactile click shimmer on card press
    if (click_glow > 0.02) {
        let burst_a = clamp((fresnel_rim * 0.40 + 0.14) * click_glow, 0.0, 0.55);
        rgb = prism_col * burst_a + rgb * (1.0 - burst_a);
        a = burst_a + a * (1.0 - burst_a);
    }

    let final_a = clamp(a * box_mask * opacity, 0.0, 1.0);
    return vec4<f32>(clamp(rgb * box_mask * opacity, vec3<f32>(0.0), vec3<f32>(1.0)), final_a);
}
