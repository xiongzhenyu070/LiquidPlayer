// Pass 1b: 3D perspective CoverFlow vinyl album/video cards & crisp rounded thumbnail cards.

struct CardUniforms {
    screen_size: vec2<f32>,
    time: f32,
    spin_angle: f32,
    center_size: vec4<f32>,          // [cx, cy, w, h] in pixels
    tilt_scale_alpha_rad: vec4<f32>, // [tilt_y_rad, scale, alpha, corner_radius]
    accent_vinyl: vec4<f32>,         // [r, g, b, vinyl_reveal (0..1)]
    extra: vec4<f32>,                // [reflection_alpha, has_texture, hover_glow, progress_ratio]
};

@group(0) @binding(0) var cover_tex: texture_2d<f32>;
@group(0) @binding(1) var cover_sampler: sampler;
@group(0) @binding(2) var<uniform> u_card: CardUniforms;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) local_uv: vec2<f32>, // [-0.5..1.35, -0.5..1.25] expanded quad for vinyl disc & reflection
};

@vertex
fn vs_card(@builtin(vertex_index) vid: u32) -> VsOut {
    // 6-vertex quad covering expanded normalized coordinates:
    // X: [-0.55, 0.92] (extra room on right for emerging vinyl disc)
    // Y: [-0.55, 1.05] (extra room at bottom for mirror reflection)
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(-0.55, -0.55),
        vec2<f32>(0.92, -0.55),
        vec2<f32>(-0.55, 1.05),
        vec2<f32>(-0.55, 1.05),
        vec2<f32>(0.92, -0.55),
        vec2<f32>(0.92, 1.05)
    );
    let c = corners[vid];

    let cx = u_card.center_size.x;
    let cy = u_card.center_size.y;
    let w = u_card.center_size.z * u_card.tilt_scale_alpha_rad.y;
    let h = u_card.center_size.w * u_card.tilt_scale_alpha_rad.y;
    let tilt = u_card.tilt_scale_alpha_rad.x;

    // 3D rotation around Y axis with perspective focal length
    let lx = c.x * w;
    let ly = c.y * h;
    let cos_t = cos(tilt);
    let sin_t = sin(tilt);
    let rx = lx * cos_t;
    let rz = lx * sin_t;

    let focal = 1150.0;
    let persp = focal / max(focal + rz, 180.0);
    let px = cx + rx * persp;
    let py = cy + ly * persp;

    let ndc_x = (px / max(u_card.screen_size.x, 1.0)) * 2.0 - 1.0;
    let ndc_y = 1.0 - (py / max(u_card.screen_size.y, 1.0)) * 2.0;

    var out: VsOut;
    out.pos = vec4<f32>(ndc_x, ndc_y, 0.0, 1.0);
    out.local_uv = c + vec2<f32>(0.5, 0.5); // Main card occupies [0..1, 0..1]
    return out;
}

fn sd_rbox(p: vec2<f32>, b: vec2<f32>, r: f32) -> f32 {
    let q = abs(p) - b + vec2<f32>(r);
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - r;
}

fn sample_cover_art(uv: vec2<f32>) -> vec3<f32> {
    let clamped = clamp(uv, vec2<f32>(0.0), vec2<f32>(1.0));
    if (u_card.extra.y > 0.5) {
        return textureSample(cover_tex, cover_sampler, clamped).rgb;
    }
    // Procedural rich silk gradient cover when thumbnail is still generating
    let acc = u_card.accent_vinyl.rgb;
    let comp = vec3<f32>(acc.b * 0.7 + 0.15, acc.r * 0.6 + 0.1, acc.g * 0.8 + 0.2);
    let wave = 0.5 + 0.5 * sin(clamped.x * 4.2 + clamped.y * 3.1 + u_card.time * 0.6);
    var col = mix(acc * 0.45, comp, clamped.y * 0.75 + wave * 0.25);
    col += acc * exp(-length(clamped - vec2<f32>(0.3, 0.28)) * 2.4) * 0.55;
    return clamp(col, vec3<f32>(0.03), vec3<f32>(0.96));
}

@fragment
fn fs_card(in: VsOut) -> @location(0) vec4<f32> {
    let uv = in.local_uv;
    let w = max(u_card.center_size.z, 1.0);
    let h = max(u_card.center_size.w, 1.0);
    let radius = u_card.tilt_scale_alpha_rad.w;
    let alpha_mul = u_card.tilt_scale_alpha_rad.z;
    let vinyl_reveal = u_card.accent_vinyl.w;
    let refl_strength = u_card.extra.x;
    let hover = u_card.extra.z;

    let p_px = (uv - vec2<f32>(0.5, 0.5)) * vec2<f32>(w, h);
    let half_sz = vec2<f32>(w, h) * 0.5;
    let d_card = sd_rbox(p_px, half_sz, radius);

    var out_rgb = vec3<f32>(0.0);
    var out_a = 0.0;

    // 1. Ambient drop shadow under main sleeve (floating 3D CoverFlow / Vinyl only; never on flat Home grid cards)
    let is_3d_stage = clamp(max(vinyl_reveal, refl_strength) * 2.0, 0.0, 1.0);
    let d_shadow = sd_rbox(p_px - vec2<f32>(0.0, 14.0), half_sz * 0.96, radius);
    let shadow_a = (1.0 - smoothstep(-3.0, mix(16.0, 28.0, is_3d_stage), d_shadow)) * mix(0.14 + hover * 0.14, 0.42, is_3d_stage);
    out_a = shadow_a;

    // 2. Emerging spinning pearl-colored vinyl record disc on the right side (CoverFlow active album feel)
    if (vinyl_reveal > 0.01) {
        let disc_r = min(w, h) * 0.46;
        let disc_center = vec2<f32>(half_sz.x * (0.20 + 0.58 * vinyl_reveal), 0.0);
        let dp = p_px - disc_center;
        let dist = length(dp);
        let disc_mask = 1.0 - smoothstep(disc_r - 1.2, disc_r + 1.2, dist);
        let hole_mask = smoothstep(disc_r * 0.095 - 1.0, disc_r * 0.095 + 1.0, dist);
        let v_mask = disc_mask * hole_mask * clamp(vinyl_reveal * 1.25, 0.0, 1.0);

        if (v_mask > 0.002) {
            let spin = u_card.spin_angle;
            let angle = atan2(dp.y, dp.x) + spin;
            let r_norm = clamp(dist / max(disc_r, 1.0), 0.0, 1.0);

            // Multi-frequency fine vinyl micro-grooves + bright track-divider silent bands
            let grooves = 0.5 + 0.5 * sin(dist * 1.55) * 0.65 + 0.35 * sin(dist * 0.42);
            let track_sep1 = exp(-pow((r_norm - 0.56) * 55.0, 2.0));
            let track_sep2 = exp(-pow((r_norm - 0.74) * 55.0, 2.0));
            let track_sep3 = exp(-pow((r_norm - 0.89) * 55.0, 2.0));
            let track_bands = clamp(track_sep1 + track_sep2 + track_sep3, 0.0, 1.0);

            // Theme-tinted translucent jewel pearl colored vinyl base (never dead black)
            let acc = u_card.accent_vinyl.rgb;
            let jewel_dark = mix(vec3<f32>(0.10, 0.12, 0.18), acc * 0.48 + vec3<f32>(0.08), 0.72);
            let jewel_mid = mix(vec3<f32>(0.18, 0.22, 0.30), acc * 0.82 + vec3<f32>(0.12), 0.65);
            var vinyl_col = mix(jewel_dark, jewel_mid, grooves * 0.55 + r_norm * 0.28);
            vinyl_col += (acc * 0.35 + vec3<f32>(0.24, 0.28, 0.36)) * track_bands * 0.45;

            // Dual-wing anisotropic laser/iridescent prism sheen sweeping across rotating grooves
            let sheen_primary = pow(0.5 + 0.5 * sin(angle * 2.0 - 0.55), 5.5);
            let sheen_secondary = pow(0.5 + 0.5 * cos(angle * 2.0 + 0.9), 9.0);
            let irid = vec3<f32>(
                0.55 + 0.45 * sin(angle * 2.0 + r_norm * 4.0),
                0.65 + 0.35 * sin(angle * 2.0 + r_norm * 4.0 + 2.1),
                0.78 + 0.22 * sin(angle * 2.0 + r_norm * 4.0 + 4.2)
            );
            let champagne = vec3<f32>(0.96, 0.88, 0.74);
            vinyl_col += mix(acc * 0.5 + vec3<f32>(0.35), irid, 0.58) * sheen_primary * 0.62;
            vinyl_col += champagne * sheen_secondary * 0.32;

            // Spinning enlarged circular center album label with rotated cover art
            let label_r = disc_r * 0.41;
            let label_mask = 1.0 - smoothstep(label_r - 1.1, label_r + 1.1, dist);
            if (label_mask > 0.001) {
                let c_s = cos(-spin);
                let s_s = sin(-spin);
                let rot_dp = vec2<f32>(
                    dp.x * c_s - dp.y * s_s,
                    dp.x * s_s + dp.y * c_s
                );
                let label_uv = rot_dp / (label_r * 2.0) + vec2<f32>(0.5);
                let art_col = sample_cover_art(label_uv);
                let label_col = mix(acc * 0.75 + vec3<f32>(0.12), art_col, 0.84);
                vinyl_col = mix(vinyl_col, label_col, label_mask);
            }

            // Fine champagne-gold & icy-silver double metallic rings around the center label
            let ring_outer = 1.0 - smoothstep(0.0, 2.0, abs(dist - label_r));
            let ring_inner = 1.0 - smoothstep(0.0, 1.4, abs(dist - label_r * 0.86));
            vinyl_col = mix(vinyl_col, vec3<f32>(0.95, 0.86, 0.68), ring_outer * 0.75);
            vinyl_col = mix(vinyl_col, vec3<f32>(0.88, 0.94, 1.0), ring_inner * 0.48);

            // Brushed metal center spindle collar ring (0.095..0.155 * disc_r)
            let collar_mask = smoothstep(disc_r * 0.095 - 0.8, disc_r * 0.095 + 0.8, dist)
                * (1.0 - smoothstep(disc_r * 0.155 - 0.8, disc_r * 0.155 + 0.8, dist));
            let collar_col = mix(vec3<f32>(0.68, 0.72, 0.78), vec3<f32>(0.96, 0.92, 0.82), 0.5 + 0.5 * sin(angle * 2.0));
            vinyl_col = mix(vinyl_col, collar_col, collar_mask * 0.92);

            // Crisp frosted bevel specular on disc outer perimeter
            let rim = 1.0 - smoothstep(0.0, 2.2, abs(dist - disc_r + 1.0));
            vinyl_col += mix(vec3<f32>(0.75, 0.88, 1.0), acc * 0.5 + vec3<f32>(0.5), 0.4) * rim * 0.85;

            out_rgb = mix(out_rgb, clamp(vinyl_col, vec3<f32>(0.0), vec3<f32>(1.0)), v_mask);
            out_a = max(out_a, v_mask);
        }
    }

    // 3. Soft mirror reflection below the card (for CoverFlow stage floor)
    if (refl_strength > 0.01 && uv.y > 1.01) {
        let gap = 0.035;
        let r_uv = vec2<f32>(uv.x, 1.0 - (uv.y - 1.0 - gap));
        if (r_uv.y >= 0.0 && r_uv.y <= 1.0 && r_uv.x >= 0.0 && r_uv.x <= 1.0) {
            let rp_px = (r_uv - vec2<f32>(0.5, 0.5)) * vec2<f32>(w, h);
            let rd = sd_rbox(rp_px, half_sz, radius);
            let r_mask = (1.0 - smoothstep(-1.0, 1.0, rd));
            let fade = pow(clamp(1.0 - (uv.y - 1.0 - gap) * 2.1, 0.0, 1.0), 2.2);
            let r_col = sample_cover_art(r_uv) * 0.75;
            let ra = r_mask * fade * refl_strength * 0.36;
            out_rgb = mix(out_rgb, r_col, ra);
            out_a = max(out_a, ra);
        }
    }

    // 4. Main album / video sleeve cover
    let card_mask = 1.0 - smoothstep(-0.8, 0.8, d_card);
    if (card_mask > 0.001) {
        var cover = sample_cover_art(uv);

        // Diagonal glossy glass sheen across sleeve
        let sheen_band = exp(-pow((uv.x * 0.8 + uv.y * 0.55 - 0.42), 2.0) * 9.0);
        cover += vec3<f32>(1.0) * sheen_band * (0.07 + hover * 0.08);

        // Bottom subtle gradient for playback progress strip if present
        let prog = u_card.extra.w;
        if (prog > 0.005 && uv.y > 0.945) {
            let track_bg = cover * 0.35;
            let bar_fill = mix(u_card.accent_vinyl.rgb, vec3<f32>(0.55, 0.86, 1.0), 0.55);
            let in_prog = 1.0 - smoothstep(prog - 0.005, prog + 0.005, uv.x);
            cover = mix(track_bg, bar_fill, in_prog);
        }

        // Crisp inner specular rim
        let rim = (1.0 - smoothstep(0.0, 1.8, abs(d_card + 0.9))) * (0.32 + hover * 0.28) * (1.15 - uv.y * 0.65);
        cover += vec3<f32>(0.92, 0.96, 1.0) * rim;

        out_rgb = mix(out_rgb, clamp(cover, vec3<f32>(0.0), vec3<f32>(1.0)), card_mask);
        out_a = max(out_a, card_mask);
    }

    return vec4<f32>(out_rgb, out_a * alpha_mul);
}
