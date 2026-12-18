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
    _pad0: f32,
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
    let scale = 1.0 + hover * 0.018 - press * 0.024;
    let center = inst.rect.xy + inst.rect.zw * 0.5;
    let scaled_size = inst.rect.zw * scale;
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
        let pr = vec2<f32>(p.y, -(p.x - 0.08));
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
        for (var i = 0u; i < 8u; i = i + 1u) {
            let a = f32(i) * 0.78539816;
            let dir_r = vec2<f32>(cos(a), sin(a));
            rays = min(rays, sd_segment(p, dir_r * 0.36, dir_r * 0.50) - 0.048);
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
        for (var i = 0u; i < 8u; i = i + 1u) {
            let a = f32(i) * 0.78539816;
            let dir_t = vec2<f32>(cos(a), sin(a));
            teeth = min(teeth, sd_segment(p, dir_t * 0.28, dir_t * 0.48) - 0.070);
        }
        d = min(ring, teeth);
    } else if (icon_id == 19) {
        let bar = sd_round_box(p - vec2<f32>(-0.34, 0.0), vec2<f32>(0.07, 0.38), 0.04);
        let tri = sd_triangle_equilateral(vec2<f32>(-p.y, p.x - 0.14), 0.36) - 0.04;
        d = min(bar, tri);
    } else if (icon_id == 20) {
        let tri = sd_triangle_equilateral(vec2<f32>(p.y, -(p.x + 0.14)), 0.36) - 0.04;
        let bar = sd_round_box(p - vec2<f32>(0.34, 0.0), vec2<f32>(0.07, 0.38), 0.04);
        d = min(tri, bar);
    }
    return d;
}

@fragment
fn fs_overlay(in: VsOut) -> @location(0) vec4<f32> {
    let opacity = clamp(in.style.w, 0.0, 1.0);
    if (opacity <= 0.002) {
        discard;
    }

    let icon_id = i32(round(in.icon_info.x));
    let has_prog = in.icon_info.w > 0.5 && in.icon_info.z >= 0.0;
    if (icon_id <= 0 && !has_prog) {
        discard;
    }

    let center = in.rect.xy + in.rect.zw * 0.5;
    let half_sz = max(in.rect.zw * 0.5, vec2<f32>(1.0));
    let local_p = in.frag_px - center;
    let radius = in.style.x;
    let d_box = sd_round_box(local_p, half_sz, radius);
    let box_mask = 1.0 - smoothstep(-0.75, 0.75, d_box);

    var out_rgb = vec3<f32>(0.0);
    var out_a = 0.0;

    // 1. Sleek progress / volume slider fill
    if (has_prog && box_mask > 0.001) {
        let prog = clamp(in.icon_info.z, 0.0, 1.0);
        let fill_x = -half_sz.x + in.rect.z * prog;
        let fill_mask = (1.0 - smoothstep(fill_x - 1.0, fill_x + 1.0, local_p.x)) * box_mask;
        let fill_col = select(
            vec3<f32>(0.96, 0.98, 1.0),
            vec3<f32>(0.10, 0.48, 0.98),
            u_glob.light_mode > 0.5
        );
        let fill_a = fill_mask * select(0.86, 0.82, u_glob.light_mode > 0.5);
        out_rgb = fill_col;
        out_a = fill_a;
    }

    // 2. Crisp vector SDF icon with clean Dark/Light ink
    if (icon_id > 0) {
        let icon_radius = min(half_sz.x, half_sz.y) * clamp(in.icon_info.y, 0.25, 0.75);
        let ip = local_p / max(icon_radius, 1.0);
        let idist = eval_vector_icon(ip, icon_id) * icon_radius;
        let icon_alpha = 1.0 - smoothstep(-0.75, 0.75, idist);
        if (icon_alpha > 0.002) {
            let ink_rgb = select(
                vec3<f32>(0.97, 0.985, 1.0),
                vec3<f32>(0.10, 0.12, 0.16),
                u_glob.light_mode > 0.5
            );
            let ia = icon_alpha * 0.94;
            out_rgb = mix(out_rgb, ink_rgb, ia);
            out_a = max(out_a, ia);
        }
    }

    let final_a = out_a * opacity;
    if (final_a <= 0.002) {
        discard;
    }
    return vec4<f32>(out_rgb * final_a, final_a);
}
