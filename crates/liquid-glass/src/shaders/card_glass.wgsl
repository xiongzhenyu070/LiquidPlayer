// Fast, crystal-clear Liquid Glass card frame shader for `UiLayer::Content` video items.
// Renders directly into `scene_tex` right after `ambient_video` and BEFORE crisp unmasked
// thumbnails & text (zero texture read/write hazard), so thumbnails stay 100% sharp on top
// while the whole card refracts live when scrolled beneath the floating Top Bar!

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
    let margin = 22.0 * dpi;
    let hover = inst.interaction.x;
    let press = inst.interaction.y;
    let scale = 1.0 + hover * 0.014 - press * 0.016;
    let center = inst.rect.xy + inst.rect.zw * 0.5;
    let scaled_size = inst.rect.zw * scale;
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
    let center = in.rect.xy + in.rect.zw * 0.5;
    let half_sz = max(in.rect.zw * 0.5, vec2<f32>(1.0));
    let local_p = in.frag_px - center;
    let radius = in.style.x;

    let d = sd_round_box(local_p, half_sz, radius);
    let box_mask = 1.0 - smoothstep(-0.75, 0.75, d);

    // Soft floating drop shadow outside the card
    let d_shadow = sd_round_box(local_p - vec2<f32>(0.0, (5.0 + hover * 4.0) * dpi), half_sz, radius);
    let shadow_blur = (12.0 + hover * 6.0) * dpi;
    let shadow_a = exp(-max(d_shadow, 0.0) / max(shadow_blur, 1.0))
        * (1.0 - box_mask)
        * select(0.20 + hover * 0.12, 0.08 + hover * 0.07, is_light);

    if (box_mask <= 0.001) {
        let sa = shadow_a * opacity;
        if (sa <= 0.002) {
            discard;
        }
        return vec4<f32>(0.0, 0.0, 0.0, sa);
    }

    // Crystal-clear translucent Liquid Glass plate with Fresnel specular bevel & hairline rim
    let eps = 0.75;
    let gx = sd_round_box(local_p + vec2<f32>(eps, 0.0), half_sz, radius)
           - sd_round_box(local_p - vec2<f32>(eps, 0.0), half_sz, radius);
    let gy = sd_round_box(local_p + vec2<f32>(0.0, eps), half_sz, radius)
           - sd_round_box(local_p - vec2<f32>(0.0, eps), half_sz, radius);
    let grad2 = normalize(vec2<f32>(gx, gy) + vec2<f32>(1e-5, 0.0));

    let dist_in = max(-d, 0.0);
    let fresnel_rim = exp(-dist_in / (1.8 * dpi));
    let outer_line = exp(-dist_in / (0.9 * dpi));
    let light_dir = normalize(vec2<f32>(-0.48, -0.88));
    let dir_spec = pow(max(dot(grad2, light_dir), 0.0), 2.0);
    let mouse_sheen = exp(-length(in.frag_px - u_glob.mouse_pos) / (150.0 * dpi)) * (0.14 + hover * 0.22);
    let panel_u = clamp((local_p.x + half_sz.x) / max(in.rect.z, 1.0), 0.0, 1.0);
    let panel_v = clamp((local_p.y + half_sz.y) / max(in.rect.w, 1.0), 0.0, 1.0);
    let top_gloss = pow(clamp(1.0 - panel_v * 1.7, 0.0, 1.0), 2.4) * (0.04 + g_op * 0.05 + hover * 0.04);

    // Clean, non-muddy crystal body scaled smoothly by user `glass_opacity`
    let candy_pastel = mix(vec3<f32>(0.68, 0.88, 1.0), vec3<f32>(0.96, 0.76, 1.0), panel_u);
    let base_col = select(
        select(
            mix(vec3<f32>(0.16, 0.19, 0.26), in.tint.rgb, 0.18),
            mix(vec3<f32>(0.98, 0.99, 1.0), in.tint.rgb, 0.10),
            is_light
        ),
        select(
            mix(candy_pastel, vec3<f32>(0.95, 0.98, 1.0), 0.35),
            mix(vec3<f32>(0.98, 0.99, 1.0), candy_pastel, 0.24),
            is_light
        ),
        is_candy
    );
    let base_a = select(
        0.04 + g_op * 0.30 + hover * 0.05,
        0.05 + g_op * 0.36 + hover * 0.06,
        is_light
    );

    let spec_col = select(
        vec3<f32>(1.0, 1.0, 1.0),
        mix(vec3<f32>(0.78, 0.94, 1.0), vec3<f32>(1.0, 0.86, 1.0), panel_u),
        is_candy
    );
    let spec_a = clamp(fresnel_rim * (0.26 + dir_spec * 0.48 + mouse_sheen + hover * 0.18) + top_gloss, 0.0, 0.82);
    let line_a = outer_line * select(0.20 + hover * 0.14, 0.15 + hover * 0.10, is_light);
    let line_col = select(
        select(vec3<f32>(0.92, 0.96, 1.0), vec3<f32>(0.12, 0.18, 0.30), is_light),
        select(vec3<f32>(0.84, 0.94, 1.0), vec3<f32>(0.36, 0.50, 0.76), is_light),
        is_candy
    );

    var rgb = base_col * base_a;
    var a = base_a;
    rgb = spec_col * spec_a + rgb * (1.0 - spec_a);
    a = spec_a + a * (1.0 - spec_a);
    rgb = line_col * line_a + rgb * (1.0 - line_a);
    a = line_a + a * (1.0 - line_a);

    let final_a = clamp(a * box_mask * opacity, 0.0, 1.0);
    return vec4<f32>(clamp(rgb * box_mask * opacity, vec3<f32>(0.0), vec3<f32>(1.0)), final_a);
}
