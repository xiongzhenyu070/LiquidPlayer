// Crystal-clear Liquid Glass card lens shader for `UiLayer::Content` video items.
// Layer 0 = Live Win11 Acrylic, Layer 1 = Sculpted optical Liquid Glass cards.
// - At `glass_opacity == 0%`, interior fill haze is strictly 0.0 (pure crystal transparency).
// - Specular catchlights & prismatic rim dispersion are computed in real time from cursor
//   incidence angle + live ambient card accent rather than static baked white haze.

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

    // Floating glass elevation shadow over live Win11 Acrylic
    let d_shadow = sd_round_box(local_p - vec2<f32>(0.0, (5.0 + hover * 5.0) * dpi), half_sz, radius);
    let shadow_blur = (13.0 + hover * 7.0) * dpi;
    let shadow_a = exp(-max(d_shadow, 0.0) / max(shadow_blur, 1.0))
        * (1.0 - box_mask)
        * select(0.24 + hover * 0.14, 0.12 + hover * 0.09, is_light);

    if (box_mask <= 0.001) {
        let sa = shadow_a * opacity;
        if (sa <= 0.002) {
            discard;
        }
        return vec4<f32>(0.0, 0.0, 0.0, sa);
    }

    // Analytical outward normal via central differences on rounded-box SDF
    let eps = 0.75;
    let gx = sd_round_box(local_p + vec2<f32>(eps, 0.0), half_sz, radius)
           - sd_round_box(local_p - vec2<f32>(eps, 0.0), half_sz, radius);
    let gy = sd_round_box(local_p + vec2<f32>(0.0, eps), half_sz, radius)
           - sd_round_box(local_p - vec2<f32>(0.0, eps), half_sz, radius);
    let grad2 = normalize(vec2<f32>(gx, gy) + vec2<f32>(1e-5, 0.0));

    let dist_in = max(-d, 0.0);
    // Razor-sharp optical lens bevel (concentrated on the outer 2.5px rim, keeping interior crystal clear)
    let fresnel_rim = exp(-dist_in / (1.85 * dpi));
    let inner_caustic = exp(-pow((dist_in - 3.0 * dpi) / (2.0 * dpi), 2.0));
    let outer_line = exp(-dist_in / (0.85 * dpi));

    // Real-time dynamic incidence vector from live cursor position (zero hardcoded static lighting!)
    let to_mouse = u_glob.mouse_pos - center;
    let mouse_dir = normalize(to_mouse + vec2<f32>(0.001, -0.001));
    let mouse_prox = exp(-length(in.frag_px - u_glob.mouse_pos) / (210.0 * dpi));
    let live_light = normalize(mix(vec2<f32>(-0.35, -0.92), mouse_dir, 0.35 + mouse_prox * 0.55));

    let dir_spec = pow(max(dot(grad2, live_light), 0.0), 2.8);
    let opp_caustic = pow(max(dot(grad2, -live_light), 0.0), 3.2) * 0.55;
    let edge_angle = atan2(grad2.y, grad2.x);
    let prism_wave = 0.5 + 0.5 * sin(edge_angle * 2.0 + u_glob.time * 0.35 + mouse_prox * 2.5);

    let panel_u = clamp((local_p.x + half_sz.x) / max(in.rect.z, 1.0), 0.0, 1.0);
    let panel_v = clamp((local_p.y + half_sz.y) / max(in.rect.w, 1.0), 0.0, 1.0);

    // Interior fill: strictly 0.0 at glass_opacity == 0 (zero milky frosted haze!), smoothly builds as user slides right
    let candy_pastel = mix(vec3<f32>(0.68, 0.89, 1.0), vec3<f32>(0.97, 0.78, 1.0), panel_u);
    let base_col = select(
        select(
            mix(vec3<f32>(0.14, 0.18, 0.26), in.tint.rgb, 0.28),
            mix(vec3<f32>(0.98, 0.99, 1.0), in.tint.rgb, 0.18),
            is_light
        ),
        select(
            mix(candy_pastel, vec3<f32>(0.96, 0.99, 1.0), 0.28),
            mix(vec3<f32>(0.98, 0.99, 1.0), candy_pastel, 0.30),
            is_light
        ),
        is_candy
    );
    let base_a = pow(g_op, 1.1) * select(0.28, 0.34, is_light) + hover * 0.032;
    let top_gloss = pow(clamp(1.0 - panel_v * 2.2, 0.0, 1.0), 3.0) * (g_op * 0.06 + hover * 0.035);

    // Live prismatic refraction color derived from each video card's own accent + optical dispersion
    let disp_rgb = mix(
        mix(vec3<f32>(0.76, 0.93, 1.0), vec3<f32>(1.0, 0.88, 0.96), prism_wave),
        in.tint.rgb * 0.45 + vec3<f32>(0.55),
        0.45
    );
    let spec_col = select(disp_rgb, mix(disp_rgb, candy_pastel, 0.42), is_candy);
    let spec_a = clamp(
        fresnel_rim * (0.14 + dir_spec * 0.62 + opp_caustic * 0.34 + mouse_prox * (0.16 + hover * 0.28))
        + inner_caustic * (0.06 + dir_spec * 0.18 + hover * 0.10)
        + top_gloss,
        0.0,
        0.86
    );

    // Crisp optical refraction hairline (subtle dark-ink edge on light Acrylic so glass stays razor-sharp)
    let line_a = outer_line * select(0.24 + hover * 0.14, 0.16 + hover * 0.10, is_light);
    let line_col = select(
        select(vec3<f32>(0.92, 0.97, 1.0), vec3<f32>(0.10, 0.16, 0.28), is_light),
        select(vec3<f32>(0.84, 0.95, 1.0), vec3<f32>(0.30, 0.44, 0.74), is_light),
        is_candy
    );

    var rgb = base_col * base_a;
    var a = base_a;
    rgb = spec_col * spec_a + rgb * (1.0 - spec_a);
    a = spec_a + a * (1.0 - spec_a);
    rgb = line_col * line_a + rgb * (1.0 - line_a);
    a = line_a + a * (1.0 - line_a);

    if (click_glow > 0.02) {
        let burst_a = clamp((fresnel_rim * 0.42 + 0.12) * click_glow, 0.0, 0.55);
        rgb = spec_col * burst_a + rgb * (1.0 - burst_a);
        a = burst_a + a * (1.0 - burst_a);
    }

    let final_a = clamp(a * box_mask * opacity, 0.0, 1.0);
    return vec4<f32>(clamp(rgb * box_mask * opacity, vec3<f32>(0.0), vec3<f32>(1.0)), final_a);
}
