// Pass 3: Authentic Apple-style Liquid Glass compositor (Snell refraction, Cauchy chromatic dispersion,
// Dual-Kawase backdrop Gaussian sampling, adaptive underlying color extraction, Fresnel specular rim,
// pointer-following sheen, and crisp vector SDF icons).

struct GlassGlobals {
    screen_size: vec2<f32>,
    mouse_pos: vec2<f32>,
    time: f32,
    dpi_scale: f32,
    theme_mode: f32,      // 0.0 = LiquidNative, 1.0 = Candy
    light_mode: f32,      // 0.0 = Dark, 1.0 = Light
    hdr_mode: f32,        // 0.0 = SDR, 1.0 = scRGB HDR
    sdr_white_scale: f32, // SDR=1.0; scRGB HDR=2.5
    glass_clarity: f32,   // liquid=1.0, frosted=0.5, lite=0.0
    glass_opacity: f32,
};

struct GlassPanel {
    @location(0) rect: vec4<f32>,        // [x, y, w, h] in physical pixels
    @location(1) style: vec4<f32>,       // [corner_radius, ior_strength, blur_mix, opacity]
    @location(2) tint: vec4<f32>,        // [r, g, b, tint_strength]
    @location(3) interaction: vec4<f32>, // [hover, press, glow, shadow_strength]
    @location(4) icon_info: vec4<f32>,   // [icon_id, icon_scale, progress_fill, active_flag]
    @location(5) motion: vec4<f32>,      // [vel_x, vel_y, squircle_n, liquid_knob_flag]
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
fn vs_glass(@builtin(vertex_index) vid: u32, inst: GlassPanel) -> VsOut {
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
    let margin = 28.0 * dpi;

    let hover = inst.interaction.x;
    let press = inst.interaction.y;
    let vx = clamp(abs(inst.motion.x), 0.0, 1.0);
    let vy = clamp(abs(inst.motion.y), 0.0, 1.0);
    let scale_x = 1.0 + hover * 0.024 + press * 0.032 + vx * 0.14 - vy * 0.055;
    let scale_y = 1.0 + hover * 0.018 + press * 0.024 + vy * 0.14 - vx * 0.055;
    let scale_xy = vec2<f32>(scale_x, scale_y);

    let center = inst.rect.xy + inst.rect.zw * 0.5;
    let scaled_size = inst.rect.zw * scale_xy;
    let scaled_rect = vec4<f32>(center - scaled_size * 0.5, scaled_size);

    let expanded_min = scaled_rect.xy - vec2<f32>(margin);
    let expanded_size = scaled_rect.zw + vec2<f32>(margin * 2.0);
    let px = expanded_min + q * expanded_size;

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

fn smin(a: f32, b: f32, k: f32) -> f32 {
    let h = max(k - abs(a - b), 0.0) / max(k, 1e-4);
    return min(a, b) - h * h * h * k * (1.0 / 6.0);
}

fn sd_squircle(p: vec2<f32>, b: vec2<f32>, r: f32, n: f32) -> f32 {
    let rr = min(r * 1.18, min(b.x, b.y));
    let q = abs(p) - b + vec2<f32>(rr);
    let q_pos = max(q, vec2<f32>(0.0));
    let exp_n = clamp(n, 2.0, 6.0);
    let corner_d = pow(pow(q_pos.x, exp_n) + pow(q_pos.y, exp_n), 1.0 / exp_n);
    return corner_d + min(max(q.x, q.y), 0.0) - rr;
}

fn sd_panel(p: vec2<f32>, b: vec2<f32>, r: f32, motion: vec4<f32>, icon_info: vec4<f32>, dpi: f32) -> f32 {
    let d_base = sd_squircle(p, b, r, motion.z);
    if (motion.w > 0.5 && motion.w < 1.5 && icon_info.z >= 0.0 && icon_info.w > 0.5) {
        let knob_x = -b.x + (b.x * 2.0) * clamp(icon_info.z, 0.0, 1.0);
        let knob_r = b.y * 1.38;
        let d_knob = length(p - vec2<f32>(knob_x, 0.0)) - knob_r;
        return smin(d_base, d_knob, 9.0 * dpi);
    }
    return d_base;
}

// Convex bevel height profile ported verbatim from bilalgursen/liquid-glass
fn glass_height(d: f32, bevel: f32) -> f32 {
    let t = pow(clamp(-d / max(bevel, 1.0), 0.0, 1.0), 1.0 / 1.4);
    return sqrt(max(1.0 - (1.0 - t) * (1.0 - t), 0.0));
}

// sRGB dimming curve ported verbatim from bilalgursen/liquid-glass
fn dim_f(k: f32) -> f32 {
    return pow(clamp(k, 0.0, 1.0), 1.0 / 2.2);
}

fn dim_v3(k: vec3<f32>) -> vec3<f32> {
    return pow(clamp(k, vec3<f32>(0.0), vec3<f32>(1.0)), vec3<f32>(1.0 / 2.2));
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

// Crisp vector SDF icons rendered directly inside Liquid Glass buttons (zero font/emoji dependency)
// Icon IDs:
// 1 = Play, 2 = Pause, 3 = Folder/Open, 4 = Playlist, 5 = Fullscreen,
// 6 = Volume, 7 = Mute, 8 = Minimize, 9 = Maximize, 10 = Close,
// 11 = Grid (Efficiency), 12 = Vinyl Disc (CoverFlow), 13 = Back Arrow,
// 14 = Audio Wave, 15 = Subtitle CC
fn eval_vector_icon(p_raw: vec2<f32>, icon_id: i32) -> f32 {
    let p = p_raw;
    var d = 1e5;

    if (icon_id == 1) {
        // Play triangle (pointing right)
        let pr = vec2<f32>(p.y, p.x + 0.06);
        d = sd_triangle_equilateral(pr, 0.50) - 0.05;
    } else if (icon_id == 2) {
        // Pause twin bars
        let d1 = sd_round_box(p - vec2<f32>(-0.24, 0.0), vec2<f32>(0.11, 0.46), 0.06);
        let d2 = sd_round_box(p - vec2<f32>(0.24, 0.0), vec2<f32>(0.11, 0.46), 0.06);
        d = min(d1, d2);
    } else if (icon_id == 3) {
        // Folder icon
        let body = sd_round_box(p - vec2<f32>(0.0, 0.08), vec2<f32>(0.54, 0.36), 0.09);
        let tab = sd_round_box(p - vec2<f32>(-0.24, -0.26), vec2<f32>(0.24, 0.12), 0.06);
        let u = min(body, tab);
        d = abs(u) - 0.055;
    } else if (icon_id == 4) {
        // Playlist three horizontal pills
        let l1 = sd_segment(p, vec2<f32>(-0.42, -0.30), vec2<f32>(0.44, -0.30)) - 0.065;
        let l2 = sd_segment(p, vec2<f32>(-0.42, 0.0), vec2<f32>(0.44, 0.0)) - 0.065;
        let l3 = sd_segment(p, vec2<f32>(-0.42, 0.30), vec2<f32>(0.22, 0.30)) - 0.065;
        d = min(l1, min(l2, l3));
    } else if (icon_id == 5) {
        // Fullscreen four corners
        let q = abs(p);
        let h_bar = sd_segment(q, vec2<f32>(0.18, 0.46), vec2<f32>(0.46, 0.46)) - 0.055;
        let v_bar = sd_segment(q, vec2<f32>(0.46, 0.18), vec2<f32>(0.46, 0.46)) - 0.055;
        d = min(h_bar, v_bar);
    } else if (icon_id == 6 || icon_id == 7) {
        // Speaker cone + waves / mute cross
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
        // Minimize dash
        d = sd_segment(p, vec2<f32>(-0.36, 0.0), vec2<f32>(0.36, 0.0)) - 0.055;
    } else if (icon_id == 9) {
        // Maximize rounded square
        d = abs(sd_round_box(p, vec2<f32>(0.36, 0.36), 0.08)) - 0.05;
    } else if (icon_id == 10) {
        // Close X
        let c1 = sd_segment(p, vec2<f32>(-0.32, -0.32), vec2<f32>(0.32, 0.32)) - 0.055;
        let c2 = sd_segment(p, vec2<f32>(-0.32, 0.32), vec2<f32>(0.32, -0.32)) - 0.055;
        d = min(c1, c2);
    } else if (icon_id == 11) {
        // 2x2 efficiency grid
        let q = abs(p) - vec2<f32>(0.24, 0.24);
        d = sd_round_box(q, vec2<f32>(0.16, 0.16), 0.05);
    } else if (icon_id == 12) {
        // Vinyl disc icon
        let r = length(p);
        let outer = abs(r - 0.44) - 0.055;
        let groove = abs(r - 0.26) - 0.03;
        let dot_c = r - 0.09;
        d = min(outer, min(groove, dot_c));
    } else if (icon_id == 13) {
        // Back arrow <-
        let shaft = sd_segment(p, vec2<f32>(-0.38, 0.0), vec2<f32>(0.42, 0.0)) - 0.055;
        let w1 = sd_segment(p, vec2<f32>(-0.40, 0.0), vec2<f32>(-0.08, -0.32)) - 0.055;
        let w2 = sd_segment(p, vec2<f32>(-0.40, 0.0), vec2<f32>(-0.08, 0.32)) - 0.055;
        d = min(shaft, min(w1, w2));
    } else if (icon_id == 14) {
        // Audio equalizer bars
        let b1 = sd_segment(p, vec2<f32>(-0.34, 0.22), vec2<f32>(-0.34, -0.18)) - 0.06;
        let b2 = sd_segment(p, vec2<f32>(-0.11, 0.36), vec2<f32>(-0.11, -0.36)) - 0.06;
        let b3 = sd_segment(p, vec2<f32>(0.12, 0.26), vec2<f32>(0.12, -0.26)) - 0.06;
        let b4 = sd_segment(p, vec2<f32>(0.35, 0.16), vec2<f32>(0.35, -0.14)) - 0.06;
        d = min(min(b1, b2), min(b3, b4));
    } else if (icon_id == 15) {
        // Subtitle frame + caption lines
        let frame = abs(sd_round_box(p, vec2<f32>(0.50, 0.36), 0.09)) - 0.048;
        let c1 = sd_segment(p, vec2<f32>(-0.30, 0.12), vec2<f32>(0.06, 0.12)) - 0.045;
        let c2 = sd_segment(p, vec2<f32>(0.18, 0.12), vec2<f32>(0.30, 0.12)) - 0.045;
        let c3 = sd_segment(p, vec2<f32>(-0.30, -0.08), vec2<f32>(-0.06, -0.08)) - 0.045;
        d = min(frame, min(c1, min(c2, c3)));
    } else if (icon_id == 16) {
        // Sun icon: center core + 8 crisp rays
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
        // Crescent Moon icon (difference of two circles)
        let outer = length(p) - 0.44;
        let cut = length(p - vec2<f32>(0.20, -0.16)) - 0.36;
        d = max(outer, -cut);
    } else if (icon_id == 18) {
        // Settings gear: compact hub ring + 8 pronounced teeth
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
        // PrevTrack: left bar + left-pointing triangle
        let bar = sd_round_box(p - vec2<f32>(-0.34, 0.0), vec2<f32>(0.07, 0.38), 0.04);
        let tri = sd_triangle_equilateral(vec2<f32>(-p.y, -(p.x - 0.14)), 0.36) - 0.04;
        d = min(bar, tri);
    } else if (icon_id == 20) {
        // NextTrack: right-pointing triangle + right bar
        let tri = sd_triangle_equilateral(vec2<f32>(p.y, p.x + 0.14), 0.36) - 0.04;
        let bar = sd_round_box(p - vec2<f32>(0.34, 0.0), vec2<f32>(0.07, 0.38), 0.04);
        d = min(tri, bar);
    }
    return d;
}

// 连续 mip 链 + 13 点双环高斯核采样：单一连续模糊半径，零锐利重影、零低清块感
fn sample_liquid_blur(
    uv_r: vec2<f32>,
    uv_g: vec2<f32>,
    uv_b: vec2<f32>,
    blur_amt: f32,
    dpi: f32,
    inv_scr: vec2<f32>,
) -> vec4<f32> {
    let b = clamp(blur_amt, 0.0, 1.0);
    // 连续三线性 LOD（scene_tex 拥有 5 级 mip，范围 0.0~3.0 过渡极其顺滑）
    let sample_lod = clamp(b * 1.65, 0.0, 2.2);
    let radius = mix(0.4, 8.5, b) * dpi * inv_scr;
    let uv_min = vec2<f32>(0.002);
    let uv_max = vec2<f32>(0.998);

    // 中心权重 0.22
    var acc_r = textureSampleLevel(scene_tex, linear_sampler, uv_r, sample_lod).r * 0.22;
    var acc_g = textureSampleLevel(scene_tex, linear_sampler, uv_g, sample_lod).g * 0.22;
    var acc_b = textureSampleLevel(scene_tex, linear_sampler, uv_b, sample_lod).b * 0.22;
    var acc_a = textureSampleLevel(scene_tex, linear_sampler, uv_g, sample_lod).a * 0.22;

    // 内环 4 点（半径 0.48x，总权重 0.36）
    let w_in = 0.09;
    for (var i = 0u; i < 4u; i = i + 1u) {
        let ang = f32(i) * 1.5707963 + 0.39269908;
        let ofs = vec2<f32>(cos(ang), sin(ang)) * radius * 0.48;
        acc_r += textureSampleLevel(scene_tex, linear_sampler, clamp(uv_r + ofs, uv_min, uv_max), sample_lod).r * w_in;
        acc_g += textureSampleLevel(scene_tex, linear_sampler, clamp(uv_g + ofs, uv_min, uv_max), sample_lod).g * w_in;
        acc_b += textureSampleLevel(scene_tex, linear_sampler, clamp(uv_b + ofs, uv_min, uv_max), sample_lod).b * w_in;
        acc_a += textureSampleLevel(scene_tex, linear_sampler, clamp(uv_g + ofs, uv_min, uv_max), sample_lod).a * w_in;
    }

    // 外环 8 点（半径 1.0x，总权重 0.42）
    let w_out = 0.0525;
    for (var j = 0u; j < 8u; j = j + 1u) {
        let ang = f32(j) * 0.78539816 + 0.19634954;
        let ofs = vec2<f32>(cos(ang), sin(ang)) * radius;
        acc_r += textureSampleLevel(scene_tex, linear_sampler, clamp(uv_r + ofs, uv_min, uv_max), sample_lod).r * w_out;
        acc_g += textureSampleLevel(scene_tex, linear_sampler, clamp(uv_g + ofs, uv_min, uv_max), sample_lod).g * w_out;
        acc_b += textureSampleLevel(scene_tex, linear_sampler, clamp(uv_b + ofs, uv_min, uv_max), sample_lod).b * w_out;
        acc_a += textureSampleLevel(scene_tex, linear_sampler, clamp(uv_g + ofs, uv_min, uv_max), sample_lod).a * w_out;
    }

    return vec4<f32>(acc_r, acc_g, acc_b, acc_a);
}

// Uniform 5-tap element-wide luminance probe for icons and sliders (never per-pixel split).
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
fn fs_glass(in: VsOut) -> @location(0) vec4<f32> {
    let center = in.rect.xy + in.rect.zw * 0.5;
    let half_sz = max(in.rect.zw * 0.5, vec2<f32>(1.0));
    let local_p = in.frag_px - center;
    let radius = in.style.x;
    let ior_strength = in.style.y;
    let blur_mix = clamp(in.style.z, 0.0, 1.0);
    let panel_opacity = clamp(in.style.w, 0.0, 1.0);

    if (panel_opacity <= 0.002) {
        discard;
    }

    let dpi = max(u_glob.dpi_scale, 1.0);
    let d = sd_panel(local_p, half_sz, radius, in.motion, in.icon_info, dpi);
    let hover = in.interaction.x;
    let press = in.interaction.y;
    let glow_boost = in.interaction.z;
    let shadow_strength = in.interaction.w;
    let is_fullscreen_scrim = radius < 1.0 && in.rect.z > u_glob.screen_size.x * 0.85;
    if (is_fullscreen_scrim) {
        let scrim_a = select(0.08, 0.06, u_glob.light_mode > 0.5) * panel_opacity;
        let scrim_col = select(vec3<f32>(0.02, 0.03, 0.06), vec3<f32>(0.90, 0.93, 0.98), u_glob.light_mode > 0.5);
        return vec4<f32>(scrim_col * scrim_a, scrim_a);
    }

    // Exterior soft dual-depth elevation shadow + subtle ambient rim bloom
    if (d > 0.75) {
        if (shadow_strength <= 0.001 && glow_boost <= 0.001) {
            discard;
        }
        let dpi_s = max(u_glob.dpi_scale, 1.0);
        let d_drop = sd_panel(local_p - vec2<f32>(0.0, 6.0 * dpi_s), half_sz, radius, in.motion, in.icon_info, dpi_s);
        let ny_s = local_p.y / max(half_sz.y, 1.0);
        let v_fade = select(0.72, smoothstep(-0.1, 0.9, ny_s) * 0.92 + 0.08, u_glob.theme_mode < 0.5);
        let sh_mul = select(0.28, 1.0, u_glob.theme_mode < 0.5);
        let near_s = exp(-max(d_drop, 0.0) * 0.22) * 0.24 * shadow_strength * v_fade * sh_mul;
        let far_s = exp(-max(d_drop, 0.0) * 0.085) * 0.16 * shadow_strength * v_fade * sh_mul;
        let glow_mul = select(0.22, 0.04, u_glob.theme_mode < 0.5);
        let glow_a = exp(-max(d, 0.0) * 0.18) * glow_mul * glow_boost;
        let total_a = clamp((near_s + far_s + glow_a) * panel_opacity, 0.0, 0.65);
        if (total_a < 0.003) {
            discard;
        }
        let sh_a = select(total_a, (1.0 - dim_f(1.0 - clamp((near_s + far_s) * panel_opacity, 0.0, 0.95))) + glow_a * panel_opacity, u_glob.theme_mode < 0.5);
        let out_a = clamp(sh_a, 0.0, 0.72);
        let glow_rgb = in.tint.rgb * (glow_a * panel_opacity);
        return vec4<f32>(glow_rgb, out_a);
    }

    let aa_mask = 1.0 - smoothstep(-0.75, 0.75, d);
    let screen_uv = clamp(in.frag_px / max(u_glob.screen_size, vec2<f32>(1.0)), vec2<f32>(0.001), vec2<f32>(0.999));

    let is_candy = step(0.5, u_glob.theme_mode);
    let panel_uv = (local_p + half_sz) / max(in.rect.zw, vec2<f32>(1.0));
    let inv_scr = 1.0 / max(u_glob.screen_size, vec2<f32>(1.0));
    var glass_rgb = vec3<f32>(0.0);
    var under_a = 1.0;
    var spec_energy = 0.0;

    if (is_candy < 0.5) {
        // =========================================================================
        // LiquidNative: crisp clear-lens Apple Liquid Glass optics
        // =========================================================================
        let bevel = clamp(min(half_sz.x, half_sz.y) * 0.55, 14.0 * dpi, 38.0 * dpi);
        let e = 1.25 * dpi;
        let d_x = sd_panel(local_p + vec2<f32>(e, 0.0), half_sz, radius, in.motion, in.icon_info, dpi);
        let d_y = sd_panel(local_p + vec2<f32>(0.0, e), half_sz, radius, in.motion, in.icon_info, dpi);
        let h = glass_height(d, bevel);
        let grad_h = vec2<f32>(glass_height(d_x, bevel) - h, glass_height(d_y, bevel) - h) / e;
        let normal = normalize(vec3<f32>(-grad_h * 42.0 * dpi, 1.0));
        let depth = clamp(1.0 - h, 0.0, 1.0);
        let dir = normalize(vec2<f32>(d_x - d, d_y - d) + vec2<f32>(1e-6));
        let edge = 1.0 - smoothstep(0.0, bevel * 0.35, -d);

        let clarity = clamp(u_glob.glass_clarity, 0.0, 1.0);
        let u_mag = (0.025 + press * 0.085) * clarity;
        let magnified = local_p / (u_mag * h + 1.0);
        let refract_px = (15.5 + hover * 2.5 + press * 6.5) * dpi * ior_strength * max(clarity, 0.15);
        let bend_px = -dir * refract_px * pow(edge, 1.45);
        let disp = (0.44 + press * 0.24) * clarity;
        let split = disp * 0.38;

        let base_px = center + magnified;
        let uv_r = clamp((base_px + bend_px * (1.0 + split)) * inv_scr, vec2<f32>(0.002), vec2<f32>(0.998));
        let uv_g = clamp((base_px + bend_px) * inv_scr, vec2<f32>(0.002), vec2<f32>(0.998));
        let uv_b = clamp((base_px + bend_px * (1.0 - split)) * inv_scr, vec2<f32>(0.002), vec2<f32>(0.998));

        // 边缘倒角略微收窄模糊半径，让透镜折射弯曲清晰锐利；中心保持丝滑奶油高斯模糊
        let rim_clear = pow(edge, 1.55) * 0.58 * clarity;
        let blur_amt = clamp(blur_mix * (1.0 - rim_clear), 0.08, 0.95);
        let sampled_n = sample_liquid_blur(uv_r, uv_g, uv_b, blur_amt, dpi, inv_scr);
        under_a = clamp(sampled_n.a, 0.0, 1.0);
        let clear_base_n = select(vec3<f32>(0.86, 0.91, 0.98), vec3<f32>(0.98, 0.99, 1.0), u_glob.light_mode > 0.5);
        let straight_n = select(clear_base_n, clamp(sampled_n.rgb / max(under_a, 0.01), vec3<f32>(0.0), vec3<f32>(1.0)), under_a > 0.02);
        glass_rgb = mix(clear_base_n, straight_n, smoothstep(0.06, 0.35, under_a));

        // Vibrancy + Luminance Lift: crisp translucent Apple Liquid Glass without murky darkening
        let luma = dot(glass_rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
        glass_rgb = max(mix(vec3<f32>(luma), glass_rgb, 1.42), vec3<f32>(0.0));
        let lift_base = select(vec3<f32>(0.94, 0.97, 1.0), vec3<f32>(1.0, 1.0, 1.0), u_glob.light_mode > 0.5);
        let lift_amt = select(0.02 + pow(clamp(u_glob.glass_opacity, 0.0, 1.0), 1.35) * 0.08 + hover * 0.03, pow(clamp(u_glob.glass_opacity, 0.0, 1.0), 1.35) * 0.16 + hover * 0.04, u_glob.light_mode > 0.5);
        glass_rgb = mix(glass_rgb, lift_base, lift_amt);

        // Light top reflection (greatly softened so glass stays bright & airy)
        let ny = local_p.y / max(half_sz.y, 1.0);
        let nx = local_p.x / max(half_sz.x, 1.0);
        let top_v = (1.0 - smoothstep(-0.05, 0.75, ny)) * (1.0 - nx * 0.12) * 0.07 + 0.005;
        glass_rgb *= dim_v3(vec3<f32>(1.0) - vec3<f32>(1.0, 1.0, 0.72) * top_v);

        // Optional whisper-light tint for active/selected pills (zero haze when tint.w is low)
        glass_rgb = mix(glass_rgb, in.tint.rgb, clamp(in.tint.w * 0.30, 0.0, 0.30));

        // Ultra-light inner depth shading (never darkens the crystal center)
        let up = clamp(-dir.y, 0.0, 1.0);
        let right = clamp(dir.x, 0.0, 1.0);
        let left = clamp(-dir.x, 0.0, 1.0);
        let down = clamp(dir.y, 0.0, 1.0);
        let inner = 0.028;
        let inner_band = smoothstep(bevel * -0.19, bevel * -0.024, d);
        glass_rgb *= dim_f(1.0 - inner_band * (up + left * 0.6 + right * 0.3 + down * 0.15) * inner * 2.2);
        let deep_band = smoothstep(bevel * -0.73, bevel * -0.13, d);
        glass_rgb *= dim_f(1.0 - deep_band * left * inner * 2.0);
        let hx = (d + bevel * 0.45) / max(bevel * 0.26, 1.0);
        let ring = exp(-hx * hx);
        glass_rgb *= dim_f(1.0 - ring * (right * 0.9 + up * 0.5 + left * 0.4 + down * 0.3) * inner * 1.5);

        // Clean icy liquid slider fill with unified element-wide contrast over bright/dark video
        let prog = in.icon_info.z;
        if (prog >= 0.0 && in.icon_info.w > 0.5) {
            let elem_p = sample_element_luma(center, half_sz, inv_scr, u_glob.light_mode > 0.5);
            var dark_s = f32(u_glob.light_mode > 0.5);
            if (elem_p.y > 0.5) {
                dark_s = smoothstep(0.50, 0.68, elem_p.x);
            }
            let fill_x = -half_sz.x + in.rect.z * clamp(prog, 0.0, 1.0);
            let fill_mask = 1.0 - smoothstep(fill_x - 1.2, fill_x + 1.2, local_p.x);
            let accent_fill = mix(
                mix(vec3<f32>(0.90, 0.95, 1.0), vec3<f32>(1.0, 1.0, 1.0), panel_uv.x),
                vec3<f32>(0.10, 0.36, 0.86),
                dark_s
            );
            glass_rgb = mix(glass_rgb, accent_fill, fill_mask * 0.82);
            let tip_glow = exp(-abs(local_p.x - fill_x) * 0.18) * 0.24 * step(0.005, prog);
            glass_rgb += mix(vec3<f32>(0.96, 0.99, 1.0), vec3<f32>(0.24, 0.52, 0.96), dark_s) * tip_glow;
        }

        // Rim light + true height-normal Fresnel (verbatim bilal constants, no extra white shine stroke)
        let fresnel = pow(clamp(1.0 - normal.z, 0.0, 1.0), 6.0);
        let rim_w = 1.1 * dpi;
        let rim_line = 1.0 - smoothstep(0.0, rim_w * 1.6, abs(d + rim_w * 1.8));
        let fall = exp(-pow(local_p.y / (30.0 * dpi), 2.0));
        let studio = right * right * fall * 0.9 + down * down * 0.2 + left * left * 0.55;
        let to_mouse = normalize(u_glob.mouse_pos - in.frag_px + vec2<f32>(1e-4));
        let mouse_dist = length(in.frag_px - u_glob.mouse_pos);
        let light_mix = exp(-mouse_dist * 0.0045);
        let light_cos = dot(dir, to_mouse);
        let facing = clamp(light_cos, 0.0, 1.0);
        let away = clamp(-light_cos, 0.0, 1.0);
        let aimed = facing * facing * 0.9 + away * away * 0.55;
        let lean = light_mix * 0.80;
        let rim_dir = mix(studio, aimed, lean);
        let front = mix(right, facing, lean);

        let glare_dir = normalize(vec2<f32>(-0.55, -0.83));
        let glare_angle = pow(max(dot(dir, glare_dir), 0.0), 4.0);
        let glare_band = 1.0 - smoothstep(0.0, bevel * 0.28, -d);
        let glare_energy = glare_band * (glare_angle * 0.42 + pow(facing, 4.0) * light_mix * 0.55) * clarity;

        let dark_edge_pos = abs(d + bevel * 0.22);
        let dark_edge = (1.0 - smoothstep(0.0, bevel * 0.16, dark_edge_pos)) * 0.045 * clarity;
        glass_rgb *= (1.0 - dark_edge);

        let ui_boost = select(1.0, u_glob.sdr_white_scale, u_glob.hdr_mode > 0.5);
        spec_energy = clamp(rim_line * rim_dir * 0.62 + fresnel * front * 0.06 + glare_energy, 0.0, 1.0);
        glass_rgb += vec3<f32>(1.0) * ((rim_line * rim_dir * 0.62 + fresnel * front * 0.06 + glare_energy) * ui_boost);

        // Press/hover internal gamma illumination (GLOW)
        let glow_here = hover * 0.14 + press * 0.50 + glow_boost * 0.22;
        if (glow_here > 0.005) {
            let gl = max(dot(glass_rgb, vec3<f32>(0.2126, 0.7152, 0.0722)), 1e-4);
            glass_rgb *= pow(gl, 1.0 / (1.0 + glow_here)) / gl;
        }

        // Warm bottom caustic: caustic = 0.08
        glass_rgb += vec3<f32>(1.0, 0.92, 0.86) * smoothstep(0.72, 0.98, depth) * down * 0.08;
    } else {
        // =========================================================================
        // Candy theme: luminous crystal candy glass with iridescent prism rim
        // =========================================================================
        let eps = 1.25 * dpi;
        let gx = sd_panel(local_p + vec2<f32>(eps, 0.0), half_sz, radius, in.motion, in.icon_info, dpi)
               - sd_panel(local_p - vec2<f32>(eps, 0.0), half_sz, radius, in.motion, in.icon_info, dpi);
        let gy = sd_panel(local_p + vec2<f32>(0.0, eps), half_sz, radius, in.motion, in.icon_info, dpi)
               - sd_panel(local_p - vec2<f32>(0.0, eps), half_sz, radius, in.motion, in.icon_info, dpi);
        let grad2 = normalize(vec2<f32>(gx, gy) + vec2<f32>(1e-6));
        let bezel_px = clamp(min(half_sz.x, half_sz.y) * 0.52, 9.0, 26.0);
        let edge_t = 1.0 - smoothstep(0.0, bezel_px, -d);
        let lens_curve = pow(edge_t, 1.85);

        let surface_n = normalize(vec3<f32>(grad2 * lens_curve * 0.82, 1.0));
        let incident = vec3<f32>(0.0, 0.0, -1.0);
        let refr_r = refract(incident, surface_n, 1.0 / (1.46 - 0.018));
        let refr_g = refract(incident, surface_n, 1.0 / 1.46);
        let refr_b = refract(incident, surface_n, 1.0 / (1.46 + 0.022));

        let disp_px = (22.0 + hover * 5.0) * ior_strength * dpi;
        let uv_r = clamp(screen_uv + refr_r.xy * disp_px * inv_scr, vec2<f32>(0.002), vec2<f32>(0.998));
        let uv_g = clamp(screen_uv + refr_g.xy * disp_px * inv_scr, vec2<f32>(0.002), vec2<f32>(0.998));
        let uv_b = clamp(screen_uv + refr_b.xy * disp_px * inv_scr, vec2<f32>(0.002), vec2<f32>(0.998));

        let rim_clarity = clamp(lens_curve * 0.58 * ior_strength, 0.0, 0.65);
        let blur_amt_c = clamp(blur_mix * (0.14 + pow(clamp(u_glob.glass_opacity, 0.0, 1.0), 1.3) * 0.72) * (1.0 - rim_clarity), 0.04, 0.76);
        let sampled_c = sample_liquid_blur(uv_r, uv_g, uv_b, blur_amt_c, dpi, inv_scr);
        under_a = clamp(sampled_c.a, 0.0, 1.0);
        // Explicit nav_flow flag (`motion.w > 1.5`) ensures ONLY the Top Navigation Bar ever animates.
        let is_top_navbar = in.motion.w > 1.5;
        let nav_time = select(0.0, u_glob.time, is_top_navbar);

        // Soft ice-blue <-> sakura-lavender candy base (static everywhere except gentle shimmer on top navbar)
        let candy_u = panel_uv.x;
        let candy_dark_mid = mix(vec3<f32>(0.16, 0.24, 0.38), vec3<f32>(0.16, 0.32, 0.34), smoothstep(0.0, 0.55, candy_u));
        let candy_dark = mix(candy_dark_mid, vec3<f32>(0.30, 0.18, 0.36), smoothstep(0.45, 1.0, candy_u));
        let candy_light_mid = mix(vec3<f32>(0.76, 0.89, 1.0), vec3<f32>(0.78, 0.96, 0.93), smoothstep(0.0, 0.55, candy_u));
        let candy_light = mix(candy_light_mid, vec3<f32>(0.96, 0.80, 0.98), smoothstep(0.45, 1.0, candy_u));
        let candy_base = select(candy_dark, candy_light, u_glob.light_mode > 0.5);
        let straight_c = select(candy_base, clamp(sampled_c.rgb / max(under_a, 0.01), vec3<f32>(0.0), vec3<f32>(1.0)), under_a > 0.02);
        glass_rgb = mix(candy_base, straight_c, smoothstep(0.18, 0.72, under_a));
        // Protect dark video regions from amplifying compression chroma noise
        let bg_luma = dot(glass_rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
        let sat_boost = mix(1.0, 1.18, smoothstep(0.06, 0.28, bg_luma));
        glass_rgb = max(mix(vec3<f32>(bg_luma), glass_rgb, sat_boost), vec3<f32>(0.0));
        if (u_glob.light_mode > 0.5) {
            glass_rgb = mix(glass_rgb, candy_base, 0.22 + hover * 0.05);
        } else {
            glass_rgb = mix(glass_rgb, candy_base, 0.18 + hover * 0.05);
        }
        glass_rgb = mix(glass_rgb, in.tint.rgb, clamp(in.tint.w * 0.36 + hover * 0.05 + press * 0.06, 0.0, 0.42));

        let prog = in.icon_info.z;
        if (prog >= 0.0 && in.icon_info.w > 0.5) {
            let elem_p = sample_element_luma(center, half_sz, inv_scr, u_glob.light_mode > 0.5);
            var dark_s = f32(u_glob.light_mode > 0.5);
            if (elem_p.y > 0.5) {
                dark_s = smoothstep(0.50, 0.68, elem_p.x);
            }
            let fill_x = -half_sz.x + in.rect.z * clamp(prog, 0.0, 1.0);
            let fill_mask = 1.0 - smoothstep(fill_x - 1.2, fill_x + 1.2, local_p.x);
            let candy_fill = mix(
                mix(vec3<f32>(0.42, 0.78, 1.0), vec3<f32>(0.86, 0.62, 0.98), panel_uv.x),
                vec3<f32>(0.18, 0.44, 0.88),
                dark_s
            );
            glass_rgb = mix(glass_rgb, candy_fill, fill_mask * 0.84);
            let tip_glow = exp(-abs(local_p.x - fill_x) * 0.18) * 0.16 * step(0.005, prog);
            glass_rgb += vec3<f32>(0.76, 0.90, 1.0) * tip_glow;
        }

        let to_mouse_c = normalize(u_glob.mouse_pos - center + vec2<f32>(0.001, -0.001));
        let light_dir_c = normalize(mix(vec2<f32>(-0.36, -0.92), to_mouse_c, 0.48));
        let dir_spec_c = pow(max(dot(grad2, light_dir_c), 0.0), 2.4);
        let fresnel_rim_c = exp(-max(-d, 0.0) / (1.55 * dpi));
        let inner_caustic_c = exp(-abs(-d - 3.0 * dpi) / (1.8 * dpi)) * 0.14;
        let mouse_dist = length(in.frag_px - u_glob.mouse_pos);
        let mouse_prox = exp(-mouse_dist / (96.0 * dpi));
        let mouse_sheen = mouse_prox * (0.06 + hover * 0.10);

        // Harmonious ice-blue / mint-cyan / sakura-violet prism rim (cool blues/mints lead, pink accents)
        let ice_blue = vec3<f32>(0.44, 0.84, 1.0);
        let mint_cyan = vec3<f32>(0.54, 0.94, 0.90);
        let sakura_violet = vec3<f32>(0.88, 0.62, 1.0);
        let blue_mint_t = 0.5 + 0.5 * sin(panel_uv.x * 2.8 + grad2.y * 1.6 + nav_time * 0.65);
        let accent_t = smoothstep(0.30, 0.95, 0.5 + 0.5 * cos(grad2.x * 2.4 - panel_uv.x * 2.6 + nav_time * 0.52 + mouse_prox * 1.6)) * 0.55;
        let irid_rim = mix(mix(ice_blue, mint_cyan, blue_mint_t), sakura_violet, accent_t);

        let candy_rim_energy =
            fresnel_rim_c * (dir_spec_c * 0.14 + hover * 0.06)
            + inner_caustic_c * (0.35 + dir_spec_c * 0.65)
            + mouse_sheen * fresnel_rim_c;
        spec_energy = clamp(candy_rim_energy, 0.0, 0.85);
        if (is_top_navbar) {
            let ft = u_glob.time * 0.95;
            let c1_u = 0.5 + 0.44 * sin(ft * 0.78);
            let c2_u = 0.5 + 0.42 * cos(ft * 0.61 + 1.4);
            let d1 = (panel_uv.x + (panel_uv.y - 0.5) * 0.20) - c1_u;
            let d2 = (panel_uv.x - (panel_uv.y - 0.5) * 0.18) - c2_u;
            let orb1 = exp(-d1 * d1 * 11.5);
            let orb2 = exp(-d2 * d2 * 13.0);
            let wave = 0.5 + 0.5 * sin(panel_uv.x * 5.2 - ft * 1.15 + panel_uv.y * 1.4);
            let raw_nav = orb1 * 0.78 + orb2 * 0.68 + wave * 0.16;
            if (u_glob.light_mode > 0.5) {
                // Airy pale ice-blue <-> pale sakura-pearl silk ribbon over light Candy navbar
                let nav_ice = vec3<f32>(0.54, 0.80, 1.0);
                let nav_pearl = vec3<f32>(1.0, 0.85, 0.99);
                let nav_sheen = mix(nav_ice, nav_pearl, clamp(orb2 / max(orb1 + orb2, 0.001), 0.0, 1.0));
                let nav_a = clamp(raw_nav * 0.44, 0.0, 0.46);
                glass_rgb = mix(glass_rgb, nav_sheen, nav_a);
            } else {
                let nav_ice = vec3<f32>(0.64, 0.82, 1.0);
                let nav_blush = vec3<f32>(0.84, 0.70, 0.96);
                let nav_sheen = mix(nav_ice, nav_blush, clamp(orb2 / max(orb1 + orb2, 0.001), 0.0, 1.0));
                let nav_a = clamp(raw_nav * 0.24, 0.0, 0.26);
                glass_rgb = mix(glass_rgb, nav_sheen, nav_a);
            }
            spec_energy = clamp(spec_energy + fresnel_rim_c * orb1 * 0.16 + raw_nav * 0.12, 0.0, 0.94);
        }
        glass_rgb += vec3<f32>(0.90, 0.95, 1.0) * candy_rim_energy;
        glass_rgb += irid_rim * (fresnel_rim_c * (0.26 + dir_spec_c * 0.24 + mouse_prox * 0.14 + hover * 0.10) + inner_caustic_c * 0.38);
        // Soft highlight roll-off to prevent glare/clipping
        let peak_c = max(max(glass_rgb.r, glass_rgb.g), glass_rgb.b);
        if (peak_c > 0.92) {
            glass_rgb = glass_rgb * ((0.92 + (peak_c - 0.92) / (1.0 + (peak_c - 0.92) * 2.6)) / peak_c);
        }
    }

    // Vector SDF icon overlay if icon_id >= 1 (unified element-wide adaptive black/white ink)
    var icon_cov = 0.0;
    let icon_id = i32(round(in.icon_info.x));
    if (icon_id > 0) {
        let icon_radius = min(half_sz.x, half_sz.y) * clamp(in.icon_info.y, 0.25, 0.75);
        let ip = local_p / max(icon_radius, 1.0);
        let idist = eval_vector_icon(ip, icon_id) * icon_radius;
        let icon_alpha = 1.0 - smoothstep(-0.75, 0.75, idist);
        let elem_p = sample_element_luma(center, half_sz, inv_scr, u_glob.light_mode > 0.5);
        let under_luma = elem_p.x;
        icon_cov = icon_alpha * 0.96;
        let dark_ink = smoothstep(0.46, 0.62, under_luma);
        let adaptive_icon_rgb = mix(vec3<f32>(0.98, 0.99, 1.0), vec3<f32>(0.08, 0.09, 0.12), dark_ink);
        glass_rgb = mix(glass_rgb, adaptive_icon_rgb, icon_alpha * 0.96);
    }

    let candy_self_floor = mix(0.02, mix(0.20, 0.24, f32(u_glob.light_mode > 0.5)), f32(is_candy > 0.5)); // nested select() breaks DXC
    let self_a = clamp(
        max(select(0.02, 0.03, u_glob.light_mode > 0.5), candy_self_floor)
        + pow(clamp(u_glob.glass_opacity, 0.0, 1.0), 1.45) * select(0.28, 0.34, min(in.rect.z, in.rect.w) > 220.0 * dpi)
        + hover * 0.06
        + press * 0.08
        + in.tint.w * select(0.35, 0.46, is_candy > 0.5)
        + spec_energy * 0.65,
        0.0,
        0.95
    );
    let effective_a = max(clamp(under_a + self_a * (1.0 - under_a), 0.0, 1.0), icon_cov);
    let out_a = aa_mask * panel_opacity * effective_a;
    if (u_glob.hdr_mode > 0.5) {
        return vec4<f32>(max(glass_rgb, vec3<f32>(0.0)) * out_a, out_a);
    }
    return vec4<f32>(clamp(glass_rgb, vec3<f32>(0.0), vec3<f32>(1.0)) * out_a, out_a);
}
