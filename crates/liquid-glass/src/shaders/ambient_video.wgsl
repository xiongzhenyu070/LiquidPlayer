// Pass 1: Aspect-ratio video renderer + subtle edge-extracted Gaussian ambient letterbox/pillarbox
// & Home/CoverFlow flowing ambient aurora backdrop.

struct AmbientUniforms {
    screen_size: vec2<f32>,
    time: f32,
    mode: f32, // 0.0 = Home/CoverFlow ambient aurora, 1.0 = Video playback with edge-tinted ambient blur
    video_rect: vec4<f32>,      // [x, y, w, h] in pixels
    primary_color: vec4<f32>,   // [r, g, b, ambient_intensity]
    secondary_color: vec4<f32>, // [r, g, b, video_corner_radius]
    extra: vec4<f32>,           // [light_mode, transparent, theme_mode (0 native, 1 candy), 0]
};

@group(0) @binding(0) var video_tex: texture_2d<f32>;
@group(0) @binding(1) var video_sampler: sampler;
@group(0) @binding(2) var<uniform> u_amb: AmbientUniforms;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vid: u32) -> VsOut {
    let x = f32(i32(vid & 1u) * 4 - 1);
    let y = f32(i32(vid & 2u) * 2 - 1);
    var out: VsOut;
    out.pos = vec4<f32>(x, y, 0.0, 1.0);
    out.uv = vec2<f32>((x + 1.0) * 0.5, (1.0 - y) * 0.5);
    return out;
}

fn hash12(p: vec2<f32>) -> f32 {
    let p3 = fract(vec3<f32>(p.xyx) * 0.1031);
    let d = dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * d);
}

fn sd_round_rect(p: vec2<f32>, half_ext: vec2<f32>, r: f32) -> f32 {
    let q = abs(p) - half_ext + vec2<f32>(r);
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - r;
}

// Pipeline uses non-sRGB textures so video samples stay in their native sRGB-encoded values.
fn decode_video_sample(raw_rgb: vec3<f32>) -> vec3<f32> {
    return raw_rgb;
}

// Multi-tap soft Gaussian edge color sampling inside video perimeter so letterbox/pillarbox
// margins gently breathe with the exact adjacent colors of the playing video without harshness.
fn sample_soft_video_edge(clamped_uv: vec2<f32>) -> vec3<f32> {
    let inset_uv = clamp(clamped_uv, vec2<f32>(0.025), vec2<f32>(0.975));
    var acc = vec3<f32>(0.0);
    var wsum = 0.0;

    let offsets = array<vec2<f32>, 9>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(-0.035, -0.020),
        vec2<f32>(0.035, -0.020),
        vec2<f32>(-0.035, 0.020),
        vec2<f32>(0.035, 0.020),
        vec2<f32>(-0.075, 0.0),
        vec2<f32>(0.075, 0.0),
        vec2<f32>(0.0, -0.065),
        vec2<f32>(0.0, 0.065)
    );
    let weights = array<f32, 9>(0.26, 0.12, 0.12, 0.12, 0.12, 0.065, 0.065, 0.065, 0.065);

    for (var i = 0u; i < 9u; i = i + 1u) {
        let suv = clamp(inset_uv + offsets[i], vec2<f32>(0.015), vec2<f32>(0.985));
        let c = decode_video_sample(textureSampleLevel(video_tex, video_sampler, suv, 0.0).rgb);
        acc += c * weights[i];
        wsum += weights[i];
    }

    var avg = acc / max(wsum, 0.001);
    // Gentle highlight compression so bright white subtitles near edges never cause jarring glare
    let luma = dot(avg, vec3<f32>(0.2126, 0.7152, 0.0722));
    let compressed = avg / (1.0 + max(luma - 0.55, 0.0) * 1.15);
    // Slightly boost chroma warmth for atmospheric depth
    let gray = vec3<f32>(dot(compressed, vec3<f32>(0.299, 0.587, 0.114)));
    return clamp(mix(gray, compressed, 1.22), vec3<f32>(0.0), vec3<f32>(1.0));
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let px = in.uv * u_amb.screen_size;
    let dither = (hash12(px) - 0.5) / 255.0;

    // Mode 0: Home / CoverFlow flowing ambient aurora background
    if (u_amb.mode < 0.5) {
        let aspect = u_amb.screen_size.x / max(u_amb.screen_size.y, 1.0);
        let p = vec2<f32>((in.uv.x - 0.5) * aspect, in.uv.y - 0.5);
        let t = u_amb.time * 0.50;

        let is_light = step(0.5, u_amb.extra.x);
        let base_dark = mix(vec3<f32>(0.035, 0.041, 0.062), vec3<f32>(0.905, 0.925, 0.960), is_light);
        let is_candy = u_amb.extra.z > 0.5;
        let pal1 = select(vec3<f32>(0.36, 0.58, 0.92), vec3<f32>(0.40, 0.72, 0.98), is_candy);
        let pal2 = select(vec3<f32>(0.62, 0.76, 0.96), vec3<f32>(0.94, 0.58, 0.88), is_candy);
        let pal3 = select(vec3<f32>(0.48, 0.68, 0.90), vec3<f32>(0.52, 0.92, 0.84), is_candy);
        let c1 = mix(u_amb.primary_color.rgb, pal1, 0.62);
        let c2 = mix(u_amb.secondary_color.rgb, pal2, 0.62);
        let c3 = mix(mix(c1, c2, 0.5) * vec3<f32>(0.85, 1.05, 1.15), pal3, 0.55);

        let orb1 = vec2<f32>(sin(t * 0.8) * 0.34, cos(t * 0.65) * 0.22 - 0.06);
        let orb2 = vec2<f32>(cos(t * 0.55 + 1.4) * -0.38, sin(t * 0.72 + 0.8) * 0.24 + 0.08);
        let orb3 = vec2<f32>(sin(t * 0.45 + 2.7) * 0.15, cos(t * 0.50 + 2.1) * -0.26);

        let g1 = exp(-dot(p - orb1, p - orb1) * 2.35);
        let g2 = exp(-dot(p - orb2, p - orb2) * 2.15);
        let g3 = exp(-dot(p - orb3, p - orb3) * 3.10);

        let intensity = clamp(u_amb.primary_color.w, 0.18, 0.65);
        var col = base_dark
            + c1 * (g1 * 0.42 * intensity)
            + c2 * (g2 * 0.36 * intensity)
            + c3 * (g3 * 0.24 * intensity);
        if (is_light > 0.5) {
            col = base_dark
                + (c1 - vec3<f32>(0.55)) * (g1 * 0.28 * intensity)
                + (c2 - vec3<f32>(0.55)) * (g2 * 0.24 * intensity)
                + (c3 - vec3<f32>(0.55)) * (g3 * 0.18 * intensity);
        }

        let final_col = clamp(col + dither, vec3<f32>(0.0), vec3<f32>(1.0));
        if (u_amb.extra.y > 0.5) {
            let bg_tint = select(
                mix(vec3<f32>(0.07, 0.08, 0.11), final_col, 0.22),
                mix(vec3<f32>(0.13, 0.17, 0.24), final_col, 0.18),
                is_light > 0.5
            );
            // Home base must read as DARK acrylic even in light scheme:
            // a deep blue-grey veil over DWM, never a pale white wash.
            let bg_alpha = select(0.55, 0.58, is_light > 0.5);
            return vec4<f32>(bg_tint * bg_alpha, bg_alpha);
        }
        return vec4<f32>(final_col, 1.0);
    }

    // Mode 1: Video playback with aspect-preserving viewport + subtle edge-extracted Gaussian margin
    let vr = u_amb.video_rect;
    let v_size = max(vr.zw, vec2<f32>(1.0));
    let v_center = vr.xy + v_size * 0.5;
    let v_half = v_size * 0.5;
    let corner_r = u_amb.secondary_color.w;

    let raw_uv = (px - vr.xy) / v_size;
    let sdf_video = sd_round_rect(px - v_center, v_half, corner_r);

    // Fast path: 99%+ of video pixels are strictly inside video_rect — single texture fetch only!
    if (sdf_video <= -1.0) {
        let safe_uv = clamp(raw_uv, vec2<f32>(0.0), vec2<f32>(1.0));
        let video_rgb = decode_video_sample(textureSampleLevel(video_tex, video_sampler, safe_uv, 0.0).rgb);
        return vec4<f32>(clamp(video_rgb + dither, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
    }

    // Subtle ambient margin calculation (ONLY runs outside video_rect & on the 1px anti-aliased seam)
    let clamped_uv = clamp(raw_uv, vec2<f32>(0.0), vec2<f32>(1.0));
    let local_edge = sample_soft_video_edge(clamped_uv);
    // In zero-copy GPU mode (mode > 1.5), 100% of perimeter color extraction runs live in GPU shader with zero CPU readback
    let theme_mix = select(0.32, 0.0, u_amb.mode > 1.5);
    let edge_palette = mix(local_edge, u_amb.primary_color.rgb, theme_mix);

    // Normalized distance away from the video edge into the uncovered window area
    let norm_dist = max(sdf_video, 0.0) / max(min(u_amb.screen_size.x, u_amb.screen_size.y) * 0.38, 1.0);
    let falloff = exp(-norm_dist * 1.45);
    let base_glass_dark = vec3<f32>(0.042, 0.046, 0.064);

    // Balanced 0.30 atmospheric Gaussian tint: noticeable, organic, never overwhelming
    let ambient_strength = clamp(u_amb.primary_color.w, 0.20, 0.38);
    var ambient_col = mix(base_glass_dark, edge_palette, ambient_strength * (0.45 + 0.55 * falloff));
    // Soft inner halo right next to the video frame border
    let border_halo = exp(-max(sdf_video, 0.0) * 0.045) * 0.06;
    ambient_col += edge_palette * border_halo;

    if (sdf_video >= 1.0) {
        return vec4<f32>(clamp(ambient_col + dither, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
    }

    // Crisp video pixel (force alpha = 1.0)
    let safe_uv = clamp(raw_uv, vec2<f32>(0.0), vec2<f32>(1.0));
    let video_rgb = decode_video_sample(textureSampleLevel(video_tex, video_sampler, safe_uv, 0.0).rgb);

    // Anti-aliased seam between crisp video and soft ambient margin
    let video_mask = 1.0 - smoothstep(-0.75, 0.75, sdf_video);
    let final_rgb = mix(ambient_col, video_rgb, video_mask);
    return vec4<f32>(clamp(final_rgb + dither, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
