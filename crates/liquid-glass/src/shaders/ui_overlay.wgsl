// Decoupled crisp GPU vector SDF icon & liquid slider progress overlay pass.
// Rendered cleanly on top of `liquid-rust` Apple Liquid Glass panels.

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

@group(0) @binding(0) var scene_tex: texture_2d<f32>;
@group(0) @binding(1) var linear_sampler: sampler;
@group(0) @binding(2) var<uniform> u_glob: GlassGlobals;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) frag_px: vec2<f32>,
    @location(1) rect: vec4<f32>,
    @location(2) style: vec4<f32>,
    @location(3) tint: vec4<f32>,
    @location(4) interaction: vec4<f32>,
    @location(5) icon_info: vec4<f32>,
    @location(6) motion: vec4<f32>,
};

@vertex
fn vs_overlay(@builtin(vertex_index) vid: u32, inst: GlassPanel) -> VsOut {
    var quad = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(1.0, 1.0)
    );
    let q = quad[vid];
    let hover = inst.interaction.x;
    let press = inst.interaction.y;
    let scale = 1.0 + hover * 0.018 - press * 0.028;
    let jelly_sx = scale + inst.motion.x * 0.048;
    let jelly_sy = scale + inst.motion.y * 0.048;
    let center = inst.rect.xy + inst.rect.zw * 0.5;
    let scaled_size = vec2<f32>(inst.rect.z * jelly_sx, inst.rect.w * jelly_sy);
    let scaled_rect = vec4<f32>(center - scaled_size * 0.5, scaled_size);

    let px = scaled_rect.xy + q * scaled_rect.zw;
    let ndc_x = (px.x / max(u_glob.screen_size.x, 1.0)) * 2.0 - 1.0;
    let ndc_y = 1.0 - (px.y / max(u_glob.screen_size.y, 1.0)) * 2.0;

    var out: VsOut;
    out.pos = vec4<f32>(ndc_x, ndc_y, 0.0, 1.0);
    out.frag_px = px;
    out.rect = scaled_rect;
    out.style = inst.style;
    out.tint = inst.tint;
    out.interaction = inst.interaction;
    out.icon_info = inst.icon_info;
    out.motion = inst.motion;
    return out;
}

fn sd_round_box(p: vec2<f32>, b: vec2<f32>, r: f32) -> f32 {
    let rr = min(r, min(b.x, b.y));
    let q = abs(p) - b + vec2<f32>(rr);
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - rr;
}

fn sd_segment(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> f32 {
    let pa = p - a;
    let ba = b - a;
    let h = clamp(dot(pa, ba) / max(dot(ba, ba), 1e-5), 0.0, 1.0);
    return length(pa - ba * h);
}

fn sd_triangle_equilateral(p_in: vec2<f32>, r: f32) -> f32 {
    let k = sqrt(3.0);
    var p = vec2<f32>(abs(p_in.x) - r, p_in.y + r / k);
    if (p.x + k * p.y > 0.0) {
        p = vec2<f32>(p.x - k * p.y, -k * p.x - p.y) * 0.5;
    }
    p.x -= clamp(p.x, -2.0 * r, 0.0);
    return -length(p) * sign(p.y);
}

fn eval_vector_icon(p_raw: vec2<f32>, icon_id: i32) -> f32 {
    let p = p_raw;
    var d = 1e5;

    if (icon_id == 1) {
        let pr = vec2<f32>(p.y, p.x + 0.06);
        d = sd_triangle_equilateral(pr, 0.50) - 0.05;
    } else if (icon_id == 2) {
        let d1 = sd_round_box(p - vec2<f32>(-0.24, 0.0), vec2<f32>(0.11, 0.46), 0.06);
        let d2 = sd_round_box(p - vec2<f32>(0.24, 0.0), vec2<f32>(0.11, 0.46), 0.06);
        d = min(d1, d2);
    } else if (icon_id == 3) {
        let body = sd_round_box(p - vec2<f32>(0.0, 0.08), vec2<f32>(0.54, 0.36), 0.09);
        let tab = sd_round_box(p - vec2<f32>(-0.24, -0.26), vec2<f32>(0.24, 0.12), 0.06);
        let u = min(body, tab);
        d = abs(u) - 0.055;
    } else if (icon_id == 4) {
        let l1 = sd_segment(p, vec2<f32>(-0.42, -0.30), vec2<f32>(0.44, -0.30)) - 0.065;
        let l2 = sd_segment(p, vec2<f32>(-0.42, 0.0), vec2<f32>(0.44, 0.0)) - 0.065;
        let l3 = sd_segment(p, vec2<f32>(-0.42, 0.30), vec2<f32>(0.22, 0.30)) - 0.065;
        d = min(l1, min(l2, l3));
    } else if (icon_id == 5) {
        let q = abs(p);
        let h_bar = sd_segment(q, vec2<f32>(0.18, 0.46), vec2<f32>(0.46, 0.46)) - 0.055;
        let v_bar = sd_segment(q, vec2<f32>(0.46, 0.18), vec2<f32>(0.46, 0.46)) - 0.055;
        d = min(h_bar, v_bar);
    } else if (icon_id == 6 || icon_id == 7) {
        let box_d = sd_round_box(p - vec2<f32>(-0.34, 0.0), vec2<f32>(0.14, 0.20), 0.04);
        let cone = sd_triangle_equilateral(vec2<f32>(-p.y, p.x + 0.12), 0.36);
        let spk = min(box_d, max(cone, p.x - 0.04));
        if (icon_id == 6) {
            let r = length(p - vec2<f32>(-0.02, 0.0));
            let arc1 = max(abs(r - 0.28) - 0.045, -(p.x - 0.04));
            let arc2 = max(abs(r - 0.48) - 0.045, -(p.x - 0.12));
            d = min(spk, min(arc1, arc2));
        } else {
            let x1 = sd_segment(p, vec2<f32>(0.16, -0.22), vec2<f32>(0.48, 0.22)) - 0.05;
            let x2 = sd_segment(p, vec2<f32>(0.16, 0.22), vec2<f32>(0.48, -0.22)) - 0.05;
            d = min(spk, min(x1, x2));
        }
    } else if (icon_id == 8) {
        d = sd_segment(p, vec2<f32>(-0.36, 0.0), vec2<f32>(0.36, 0.0)) - 0.055;
    } else if (icon_id == 9) {
        d = abs(sd_round_box(p, vec2<f32>(0.36, 0.36), 0.08)) - 0.05;
    } else if (icon_id == 10) {
        let c1 = sd_segment(p, vec2<f32>(-0.32, -0.32), vec2<f32>(0.32, 0.32)) - 0.055;
        let c2 = sd_segment(p, vec2<f32>(-0.32, 0.32), vec2<f32>(0.32, -0.32)) - 0.055;
        d = min(c1, c2);
    } else if (icon_id == 11) {
        let q = abs(p) - vec2<f32>(0.24, 0.24);
        d = sd_round_box(q, vec2<f32>(0.16, 0.16), 0.05);
    } else if (icon_id == 12) {
        let r = length(p);
        let outer = abs(r - 0.44) - 0.055;
        let groove = abs(r - 0.26) - 0.03;
        let dot_c = r - 0.09;
        d = min(outer, min(groove, dot_c));
    } else if (icon_id == 13) {
        let shaft = sd_segment(p, vec2<f32>(-0.38, 0.0), vec2<f32>(0.42, 0.0)) - 0.055;
        let w1 = sd_segment(p, vec2<f32>(-0.40, 0.0), vec2<f32>(-0.08, -0.32)) - 0.055;
        let w2 = sd_segment(p, vec2<f32>(-0.40, 0.0), vec2<f32>(-0.08, 0.32)) - 0.055;
        d = min(shaft, min(w1, w2));
    } else if (icon_id == 14) {
        let b1 = sd_segment(p, vec2<f32>(-0.34, 0.22), vec2<f32>(-0.34, -0.18)) - 0.06;
        let b2 = sd_segment(p, vec2<f32>(-0.11, 0.36), vec2<f32>(-0.11, -0.36)) - 0.06;
        let b3 = sd_segment(p, vec2<f32>(0.12, 0.26), vec2<f32>(0.12, -0.26)) - 0.06;
        let b4 = sd_segment(p, vec2<f32>(0.35, 0.16), vec2<f32>(0.35, -0.14)) - 0.06;
        d = min(min(b1, b2), min(b3, b4));
    } else if (icon_id == 15) {
        let frame = abs(sd_round_box(p, vec2<f32>(0.50, 0.36), 0.09)) - 0.048;
        let c1 = sd_segment(p, vec2<f32>(-0.30, 0.12), vec2<f32>(0.06, 0.12)) - 0.045;
        let c2 = sd_segment(p, vec2<f32>(0.18, 0.12), vec2<f32>(0.30, 0.12)) - 0.045;
        let c3 = sd_segment(p, vec2<f32>(-0.30, -0.08), vec2<f32>(-0.06, -0.08)) - 0.045;
        d = min(frame, min(c1, min(c2, c3)));
    } else if (icon_id == 16) {
        let core = length(p) - 0.24;
        var rays = 1e5;
        // Precomputed unit directions for k * pi/4, k = 0..8 (no per-pixel trig).
        let dirs = array<vec2<f32>, 8>(
            vec2<f32>(1.0, 0.0),
            vec2<f32>(0.70710678, 0.70710678),
            vec2<f32>(0.0, 1.0),
            vec2<f32>(-0.70710678, 0.70710678),
            vec2<f32>(-1.0, 0.0),
            vec2<f32>(-0.70710678, -0.70710678),
            vec2<f32>(0.0, -1.0),
            vec2<f32>(0.70710678, -0.70710678),
        );
        for (var i = 0u; i < 8u; i = i + 1u) {
            rays = min(rays, sd_segment(p, dirs[i] * 0.36, dirs[i] * 0.50) - 0.048);
        }
        d = min(core, rays);
    } else if (icon_id == 17) {
        let outer = length(p) - 0.44;
        let cut = length(p - vec2<f32>(0.20, -0.16)) - 0.36;
        d = max(outer, -cut);
    } else if (icon_id == 18) {
        let r = length(p);
        let ring = abs(r - 0.24) - 0.075;
        var teeth = 1e5;
        // Precomputed unit directions for k * pi/4, k = 0..8 (no per-pixel trig).
        let dirs = array<vec2<f32>, 8>(
            vec2<f32>(1.0, 0.0),
            vec2<f32>(0.70710678, 0.70710678),
            vec2<f32>(0.0, 1.0),
            vec2<f32>(-0.70710678, 0.70710678),
            vec2<f32>(-1.0, 0.0),
            vec2<f32>(-0.70710678, -0.70710678),
            vec2<f32>(0.0, -1.0),
            vec2<f32>(0.70710678, -0.70710678),
        );
        for (var i = 0u; i < 8u; i = i + 1u) {
            teeth = min(teeth, sd_segment(p, dirs[i] * 0.28, dirs[i] * 0.48) - 0.070);
        }
        d = min(ring, teeth);
    } else if (icon_id == 19) {
        let bar = sd_round_box(p - vec2<f32>(-0.34, 0.0), vec2<f32>(0.07, 0.38), 0.04);
        let tri = sd_triangle_equilateral(vec2<f32>(-p.y, -(p.x - 0.14)), 0.36) - 0.04;
        d = min(bar, tri);
    } else if (icon_id == 20) {
        let tri = sd_triangle_equilateral(vec2<f32>(p.y, p.x + 0.14), 0.36) - 0.04;
        let bar = sd_round_box(p - vec2<f32>(0.34, 0.0), vec2<f32>(0.07, 0.38), 0.04);
        d = min(tri, bar);
    }
    return d;
}

// Uniform 5-tap element-wide luminance probe so every pixel of an icon or slider
// switches cleanly between black/white together as one unified element.
fn sample_element_luma(center: vec2<f32>, half_sz: vec2<f32>, inv_scr: vec2<f32>, is_light: bool) -> vec2<f32> {
    let o1 = vec2<f32>(-0.35, -0.25) * half_sz;
    let o2 = vec2<f32>(0.35, -0.25) * half_sz;
    let o3 = vec2<f32>(-0.35, 0.25) * half_sz;
    let o4 = vec2<f32>(0.35, 0.25) * half_sz;
    let s0 = textureSampleLevel(scene_tex, linear_sampler, clamp(center * inv_scr, vec2<f32>(0.005), vec2<f32>(0.995)), 2.0);
    let s1 = textureSampleLevel(scene_tex, linear_sampler, clamp((center + o1) * inv_scr, vec2<f32>(0.005), vec2<f32>(0.995)), 2.0);
    let s2 = textureSampleLevel(scene_tex, linear_sampler, clamp((center + o2) * inv_scr, vec2<f32>(0.005), vec2<f32>(0.995)), 2.0);
    let s3 = textureSampleLevel(scene_tex, linear_sampler, clamp((center + o3) * inv_scr, vec2<f32>(0.005), vec2<f32>(0.995)), 2.0);
    let s4 = textureSampleLevel(scene_tex, linear_sampler, clamp((center + o4) * inv_scr, vec2<f32>(0.005), vec2<f32>(0.995)), 2.0);
    let avg = (s0 + s1 + s2 + s3 + s4) * 0.2;
    let ua = clamp(avg.a, 0.0, 1.0);
    let has_c = smoothstep(0.25, 0.55, ua);
    var luma: f32;
    if (ua > 0.30) {
        let straight = clamp(avg.rgb / max(ua, 0.01), vec3<f32>(0.0), vec3<f32>(1.0));
        luma = dot(straight, vec3<f32>(0.2126, 0.7152, 0.0722));
    } else if (is_light) {
        luma = 0.85;
    } else {
        luma = 0.15;
    }
    return vec2<f32>(luma, has_c);
}

@fragment
fn fs_overlay(in: VsOut) -> @location(0) vec4<f32> {
    let opacity = clamp(in.style.w, 0.0, 1.0);
    if (opacity <= 0.002) {
        discard;
    }

    let dpi = max(u_glob.dpi_scale, 1.0);
    let center = in.rect.xy + in.rect.zw * 0.5;
    let half_sz = max(in.rect.zw * 0.5, vec2<f32>(1.0));
    let local_p = in.frag_px - center;
    let radius = in.style.x;
    let d_box = sd_round_box(local_p, half_sz, radius);
    let box_mask = 1.0 - smoothstep(-0.75, 0.75, d_box);
    if (box_mask <= 0.001) {
        discard;
    }

    let hover = in.interaction.x;
    let press = in.interaction.y;
    let click_glow = clamp(in.interaction.z, 0.0, 1.5);
    let is_light = u_glob.light_mode > 0.5;
    let icon_id = i32(round(in.icon_info.x));
    let has_prog = in.icon_info.w > 0.5 && in.icon_info.z >= 0.0;
    let inv_scr = 1.0 / max(u_glob.screen_size, vec2<f32>(1.0));

    // Analytical outward normal via central differences on the rounded-box SDF
    let eps = 0.75;
    let gx = sd_round_box(local_p + vec2<f32>(eps, 0.0), half_sz, radius)
           - sd_round_box(local_p - vec2<f32>(eps, 0.0), half_sz, radius);
    let gy = sd_round_box(local_p + vec2<f32>(0.0, eps), half_sz, radius)
           - sd_round_box(local_p - vec2<f32>(0.0, eps), half_sz, radius);
    let grad2 = normalize(vec2<f32>(gx, gy) + vec2<f32>(1e-5, 0.0));

    // 1. Real-time optical Liquid Glass Fresnel bevel: live cursor incidence + scene-reactive refraction tint
    let dist_in = max(-d_box, 0.0);
    let fresnel_rim = exp(-dist_in / (1.05 * dpi));
    let outer_hairline = exp(-dist_in / (0.72 * dpi));
    let to_mouse = u_glob.mouse_pos - center;
    let mouse_dir = normalize(to_mouse + vec2<f32>(0.001, -0.001));
    let mouse_dist = length(in.frag_px - u_glob.mouse_pos);
    let mouse_prox = exp(-mouse_dist / (92.0 * dpi));
    let live_light = normalize(mix(vec2<f32>(-0.36, -0.92), mouse_dir, 0.14 + hover * 0.42 + press * 0.25));
    let dir_spec = pow(max(dot(grad2, live_light), 0.0), 2.8);
    let back_spec = pow(max(dot(grad2, -live_light), 0.0), 3.2) * 0.52;
    let mouse_sheen = mouse_prox * (0.03 + hover * 0.26 + press * 0.26);
    let panel_u = clamp((local_p.x + half_sz.x) / max(in.rect.z, 1.0), 0.0, 1.0);
    let panel_v = clamp((local_p.y + half_sz.y) / max(in.rect.w, 1.0), 0.0, 1.0);
    let is_candy = u_glob.theme_mode > 0.5;
    let g_op = clamp(u_glob.glass_opacity, 0.0, 1.0);

    // Sample live underlying scene luminance & refracted edge chroma so specular reacts to real content
    let frag_uv = clamp(in.frag_px * inv_scr, vec2<f32>(0.005), vec2<f32>(0.995));
    let refr_uv = clamp((in.frag_px - grad2 * (4.5 * dpi)) * inv_scr, vec2<f32>(0.005), vec2<f32>(0.995));
    let bg_live = textureSampleLevel(scene_tex, linear_sampler, refr_uv, 0.0);
    let bg_has_content = smoothstep(0.15, 0.65, bg_live.a);
    let bg_rgb = bg_live.rgb / max(bg_live.a, 0.05);
    let bg_luma = select(
        select(0.18, 0.84, is_light),
        dot(clamp(bg_rgb, vec3<f32>(0.0), vec3<f32>(1.0)), vec3<f32>(0.2126, 0.7152, 0.0722)),
        bg_has_content > 0.5
    );
    let bg_chroma = select(
        0.0,
        max(bg_rgb.r, max(bg_rgb.g, bg_rgb.b)) - min(bg_rgb.r, min(bg_rgb.g, bg_rgb.b)),
        bg_has_content > 0.5
    );

    // Fullscreen modal scrim: subtle tint without blacking out the blurred Acrylic backdrop
    let is_fullscreen_scrim = radius < 1.0 && in.rect.z > u_glob.screen_size.x * 0.85;
    if (is_fullscreen_scrim) {
        let scrim_a = select(0.08, 0.06, is_light) * opacity;
        let scrim_col = select(vec3<f32>(0.02, 0.03, 0.06), vec3<f32>(0.90, 0.93, 0.98), is_light);
        return vec4<f32>(scrim_col * scrim_a, scrim_a);
    }

    // Zero milky interior wash on pills/navbars (Pass A liquid-rust already handles optical refraction & tint);
    // only large modal sheets get a light readability veil scaled by glass_opacity
    let top_gloss = 0.0;
    let is_small_btn = min(in.rect.z, in.rect.w) < 46.0 * dpi;
    let is_modal = min(in.rect.z, in.rect.w) > 220.0 * dpi;
    let op_curve = pow(g_op, 1.45);
    let body_tint_a = select(
        select(0.0, op_curve * 0.16, is_modal) + hover * 0.028 + press * 0.032,
        select(0.0, op_curve * 0.18, is_modal) + hover * 0.032 + press * 0.032,
        is_light
    );
    let candy_tint = mix(vec3<f32>(0.68, 0.84, 0.96), vec3<f32>(0.92, 0.72, 0.94), panel_u);
    let body_col = select(
        select(vec3<f32>(0.86, 0.92, 1.0), vec3<f32>(1.0, 1.0, 1.0), is_light),
        mix(vec3<f32>(0.97, 0.99, 1.0), candy_tint, 0.32),
        is_candy
    );

    // Explicit nav_flow flag (`motion.w > 1.5`) ensures ONLY the Top Navigation Bar ever animates.
    let is_top_navbar = in.motion.w > 1.5;
    let nav_t = select(0.0, u_glob.time, is_top_navbar);

    // Dynamic prism & scene-colored specular: restrained so it never double-stacks over liquid-rust Pass 2
    let edge_phase = 0.5 + 0.5 * sin(atan2(grad2.y, grad2.x) * 2.0 + nav_t * 0.4 + mouse_prox * 2.4);
    let prism_spec = mix(vec3<f32>(0.78, 0.94, 1.0), vec3<f32>(1.0, 0.86, 0.98), edge_phase);
    let scene_tinted_spec = mix(prism_spec, clamp(bg_rgb * 0.55 + vec3<f32>(0.45), vec3<f32>(0.0), vec3<f32>(1.0)), bg_has_content * clamp(bg_chroma * 1.4, 0.0, 0.72));
    let bright_damp = 1.0 - smoothstep(0.55, 0.90, bg_luma) * 0.55;
    let spec_a = clamp(
        (fresnel_rim * (dir_spec * 0.36 + back_spec * 0.16 + mouse_sheen * 0.72 + hover * 0.14) * bright_damp
        + top_gloss) * select(0.75, 0.52, is_candy),
        0.0,
        select(0.42, 0.30, is_candy)
    );
    let spec_col = select(
        scene_tinted_spec,
        mix(scene_tinted_spec, candy_tint, 0.28),
        is_candy
    );

    // Crisp outer optical hairline: adapts live to underlying luminance so edges stay clear on both bright & dark
    let dark_edge_mix = smoothstep(0.48, 0.72, bg_luma);
    let line_a = outer_hairline * (0.10 + dark_edge_mix * 0.08 + select(0.0, 0.04, is_small_btn) + hover * 0.08);
    let line_col = mix(
        select(vec3<f32>(0.90, 0.96, 1.0), vec3<f32>(0.84, 0.94, 1.0), is_candy),
        select(vec3<f32>(0.10, 0.16, 0.28), vec3<f32>(0.30, 0.44, 0.74), is_candy),
        dark_edge_mix
    );

    var out_rgb = body_col * body_tint_a;
    var out_a = body_tint_a;
    // Composite specular bevel over body (premultiplied)
    out_rgb = spec_col * spec_a + out_rgb * (1.0 - spec_a);
    out_a = spec_a + out_a * (1.0 - spec_a);
    // Composite crisp hairline edge
    out_rgb = line_col * line_a + out_rgb * (1.0 - line_a);
    out_a = line_a + out_a * (1.0 - line_a);

    // Silky, clearly visible pale blue-white / whisper-candy flowing light field strictly inside the Top Navigation Bar capsule
    if (is_top_navbar) {
        let ft = u_glob.time * 0.95;
        let c1_u = 0.5 + 0.44 * sin(ft * 0.78);
        let c2_u = 0.5 + 0.42 * cos(ft * 0.61 + 1.4);
        let d1 = (panel_u + (panel_v - 0.5) * 0.20) - c1_u;
        let d2 = (panel_u - (panel_v - 0.5) * 0.18) - c2_u;
        let orb1 = exp(-d1 * d1 * 11.5);
        let orb2 = exp(-d2 * d2 * 13.0);
        let wave = 0.5 + 0.5 * sin(panel_u * 5.2 - ft * 1.15 + panel_v * 1.4);

        var col1 = vec3<f32>(0.74, 0.88, 1.0);
        var col2 = vec3<f32>(0.95, 0.98, 1.0);
        var a1 = orb1 * 0.17;
        var a2 = orb2 * 0.13 + wave * 0.04;
        if (is_candy) {
            if (is_light) {
                col1 = vec3<f32>(0.72, 0.87, 1.0);
                col2 = vec3<f32>(0.99, 0.88, 0.99);
                a1 = orb1 * 0.19;
                a2 = orb2 * 0.18 + wave * 0.04;
            } else {
                col1 = vec3<f32>(0.68, 0.84, 1.0);
                col2 = vec3<f32>(0.92, 0.80, 0.98);
                a1 = orb1 * 0.17;
                a2 = orb2 * 0.15 + wave * 0.04;
            }
        } else if (is_light) {
            // Pale ice-sky mist ribbon alternating with luminous pure pearl-white ribbon
            col1 = vec3<f32>(0.62, 0.82, 1.0);
            col2 = vec3<f32>(1.0, 1.0, 1.0);
            a1 = orb1 * 0.23;
            a2 = orb2 * 0.22 + wave * 0.05;
        }
        let field_a = clamp(a1 + a2, 0.0, 0.30);
        let field_col = mix(col1, col2, clamp(a2 / max(a1 + a2, 0.001), 0.0, 1.0));
        out_rgb = field_col * field_a + out_rgb * (1.0 - field_a);
        out_a = field_a + out_a * (1.0 - field_a);

        // Subtle travelling inner Fresnel shimmer hugging the top/bottom navbar rim
        let rim_shimmer = fresnel_rim * orb1 * 0.14;
        out_rgb = col2 * rim_shimmer + out_rgb * (1.0 - rim_shimmer);
        out_a = rim_shimmer + out_a * (1.0 - rim_shimmer);
    }

    // Tactile liquid click ripple & optical burst when genuinely clicked/dragged (never triggered by resting glow)
    if (click_glow > 0.18) {
        let cg = clamp((click_glow - 0.18) / 0.82, 0.0, 1.0);
        let norm_r = length(local_p / max(half_sz, vec2<f32>(1.0)));
        let ring_r = mix(0.18, 1.25, clamp(1.0 - cg * 0.72, 0.0, 1.0));
        let ring = exp(-pow((norm_r - ring_r) * 3.8, 2.0));
        let core = exp(-norm_r * 1.9) * 0.45;
        let burst_a = clamp((ring * 0.26 + core * 0.18 + fresnel_rim * 0.20) * cg, 0.0, 0.32);
        let burst_col = select(
            vec3<f32>(0.92, 0.97, 1.0),
            mix(vec3<f32>(0.68, 0.86, 0.98), vec3<f32>(0.94, 0.74, 0.96), panel_u),
            is_candy
        );
        out_rgb = burst_col * burst_a + out_rgb * (1.0 - burst_a);
        out_a = burst_a + out_a * (1.0 - burst_a);
    }

    let elem_probe = sample_element_luma(center, half_sz, inv_scr, is_light);
    let elem_luma = elem_probe.x;
    let elem_has_content = elem_probe.y;

    // 2. Sleek progress / volume slider fill (unified element-wide contrast over bright/dark video)
    if (has_prog) {
        let prog = clamp(in.icon_info.z, 0.0, 1.0);
        let fill_x = -half_sz.x + in.rect.z * prog;
        let fill_mask = (1.0 - smoothstep(fill_x - 1.0, fill_x + 1.0, local_p.x));
        var slider_dark_mix = f32(is_light);
        if (elem_has_content > 0.5) {
            slider_dark_mix = smoothstep(0.50, 0.68, elem_luma);
        }
        let fill_col = mix(vec3<f32>(0.96, 0.98, 1.0), vec3<f32>(0.10, 0.36, 0.86), slider_dark_mix);
        let track_border_a = outer_hairline * slider_dark_mix * 0.24;
        out_rgb = vec3<f32>(0.08, 0.10, 0.14) * track_border_a + out_rgb * (1.0 - track_border_a);
        out_a = track_border_a + out_a * (1.0 - track_border_a);
        let fa = fill_mask * 0.88;
        out_rgb = fill_col * fa + out_rgb * (1.0 - fa);
        out_a = fa + out_a * (1.0 - fa);
    }

    // 3. Crisp vector SDF icon with unified element-wide adaptive black/white contrast
    if (icon_id > 0) {
        let icon_radius = min(half_sz.x, half_sz.y) * clamp(in.icon_info.y, 0.25, 0.75);
        let ip = local_p / max(icon_radius, 1.0);
        let idist = eval_vector_icon(ip, icon_id) * icon_radius;
        let icon_alpha = 1.0 - smoothstep(-0.75, 0.75, idist);
        if (icon_alpha > 0.002) {
            let dark_ink = smoothstep(0.46, 0.62, elem_luma);
            let ink_rgb = mix(vec3<f32>(0.98, 0.99, 1.0), vec3<f32>(0.08, 0.09, 0.12), dark_ink);
            let ia = icon_alpha * 0.96;
            out_rgb = ink_rgb * ia + out_rgb * (1.0 - ia);
            out_a = ia + out_a * (1.0 - ia);
        }
    }

    let final_mask = box_mask * opacity;
    out_rgb *= final_mask;
    out_a *= final_mask;
    if (out_a <= 0.002) {
        discard;
    }
    return vec4<f32>(clamp(out_rgb, vec3<f32>(0.0), vec3<f32>(1.0)), clamp(out_a, 0.0, 1.0));
}