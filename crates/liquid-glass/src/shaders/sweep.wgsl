// Full-screen Glass-Sweep Theme Transition Shader (WGSL)
//
// Attribution & MIT License Notices:
// - Theme turn timing & band architecture ported from bilalgursen/liquid-glass (MIT License)
//   (src/site/theme.ts `turnTheme` & src/components/liquid-glass/glass-sweep.ts)
// - Band crest & cosine palette ported from glimm (glimm.dev, MIT License, Noman Ijaz)
// - Radial wave refraction & wake aesthetics inspired by Distortion Waves (MIT License, Jakub Antalik)

struct SweepUniforms {
    screen_size: vec2<f32>,
    origin: vec2<f32>,      // Trigger button center in physical pixels
    progress: f32,          // 0..1 along eased 1 - (1 - k)^2.4 travel
    lean: f32,              // 0..1 anticipation lean towards origin (620ms) & snap release (440ms)
    fade: f32,              // (1 - k)^1.2 band fade-out
    time: f32,
    use_stops: f32,         // 0.0 = template cosine palette (Dark/Light), 1.0 = 4-stop Candy blue-pink
    dusk: f32,              // 0..0.09 page darkening during lean
    tight: f32,             // 28.0 (glimm TURN.tight)
    soft: f32,              // 1.2  (glimm TURN.soft)
    pal_a: vec4<f32>,       // cosine palette A (or Candy stop 0)
    pal_b: vec4<f32>,       // cosine palette B (or Candy stop 1)
    pal_c: vec4<f32>,       // cosine palette C (or Candy stop 2)
    pal_d: vec4<f32>,       // cosine palette D (or Candy stop 3)
};

@group(0) @binding(0) var old_tex: texture_2d<f32>;
@group(0) @binding(1) var new_tex: texture_2d<f32>;
@group(0) @binding(2) var linear_sampler: sampler;
@group(0) @binding(3) var<uniform> u_sw: SweepUniforms;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_sweep(@builtin(vertex_index) vid: u32) -> VsOut {
    let x = f32(i32(vid & 1u) * 4 - 1);
    let y = f32(i32(vid & 2u) * 2 - 1);
    var out: VsOut;
    out.pos = vec4<f32>(x, y, 0.0, 1.0);
    out.uv = vec2<f32>((x + 1.0) * 0.5, (1.0 - y) * 0.5);
    return out;
}

const PI: f32 = 3.14159265359;

fn eval_palette(t: f32) -> vec3<f32> {
    if (u_sw.use_stops < 0.5) {
        return clamp(
            u_sw.pal_a.rgb + u_sw.pal_b.rgb * cos(2.0 * PI * (u_sw.pal_c.rgb * t + u_sw.pal_d.rgb)),
            vec3<f32>(0.0),
            vec3<f32>(1.0)
        );
    }
    // Candy 4-color gradient from wake tail (c0) to wave front (c3)
    let f = clamp(t, 0.0, 1.0) * 3.0;
    let k = smoothstep(0.0, 1.0, fract(f));
    if (f < 1.0) {
        return mix(u_sw.pal_a.rgb, u_sw.pal_b.rgb, k);
    } else if (f < 2.0) {
        return mix(u_sw.pal_b.rgb, u_sw.pal_c.rgb, k);
    }
    return mix(u_sw.pal_c.rgb, u_sw.pal_d.rgb, k);
}

fn sample_soft_old(uv: vec2<f32>, radius_px: f32) -> vec3<f32> {
    let step_uv = vec2<f32>(radius_px) / max(u_sw.screen_size, vec2<f32>(1.0));
    var c = textureSampleLevel(old_tex, linear_sampler, clamp(uv, vec2<f32>(0.001), vec2<f32>(0.999)), 0.0).rgb * 0.36;
    c += textureSampleLevel(old_tex, linear_sampler, clamp(uv + vec2<f32>(step_uv.x, 0.0), vec2<f32>(0.001), vec2<f32>(0.999)), 0.0).rgb * 0.16;
    c += textureSampleLevel(old_tex, linear_sampler, clamp(uv - vec2<f32>(step_uv.x, 0.0), vec2<f32>(0.001), vec2<f32>(0.999)), 0.0).rgb * 0.16;
    c += textureSampleLevel(old_tex, linear_sampler, clamp(uv + vec2<f32>(0.0, step_uv.y), vec2<f32>(0.001), vec2<f32>(0.999)), 0.0).rgb * 0.16;
    c += textureSampleLevel(old_tex, linear_sampler, clamp(uv - vec2<f32>(0.0, step_uv.y), vec2<f32>(0.001), vec2<f32>(0.999)), 0.0).rgb * 0.16;
    return c;
}

@fragment
fn fs_sweep(in: VsOut) -> @location(0) vec4<f32> {
    let res = max(u_sw.screen_size, vec2<f32>(1.0));
    let px = in.uv * res;

    // Anticipation lean towards origin button during gather (620ms) & snap release (440ms)
    let to_orig = u_sw.origin - px;
    let dist_px = length(to_orig);
    let min_dim = min(res.x, res.y);
    let max_reach = max(
        max(length(u_sw.origin), length(u_sw.origin - vec2<f32>(res.x, 0.0))),
        max(length(u_sw.origin - vec2<f32>(0.0, res.y)), length(u_sw.origin - res))
    );

    let lean_pull = u_sw.lean * 0.024 * smoothstep(0.0, max_reach, dist_px);
    let leaned_uv = clamp((px + to_orig * lean_pull) / res, vec2<f32>(0.001), vec2<f32>(0.999));

    // During gather (progress <= 0), only show leaning old frame with subtle dusk darkening
    if (u_sw.progress <= 0.0001) {
        let base_old = textureSampleLevel(old_tex, linear_sampler, leaned_uv, 0.0).rgb;
        let near = exp(-dist_px / (0.45 * min_dim));
        let dusk_mul = 1.0 - u_sw.dusk * (1.0 - near);
        return vec4<f32>(base_old * dusk_mul, 1.0);
    }

    // Radial ring distance from trigger button (normalized by screen reach so wave exits cleanly)
    let norm_r = dist_px / max(max_reach, 1.0);
    let pos = -0.06 + u_sw.progress * 1.24;
    let d = norm_r - pos; // < 0 behind wave (new theme), > 0 ahead of wave (old theme)

    // Wave crest band & glass refraction distortion ahead of front
    let band = exp(-d * d * u_sw.tight);
    let slope = -2.0 * d * u_sw.tight * band;
    let rad_dir = select(vec2<f32>(0.0, 1.0), -to_orig / max(dist_px, 1e-4), dist_px > 1.0);

    // Refract and soften old frame right at the wave front
    let refr_px = rad_dir * (band * 24.0 * u_sw.fade);
    let old_uv = clamp(leaned_uv + refr_px / res, vec2<f32>(0.001), vec2<f32>(0.999));
    let blur_r = band * 8.5 * u_sw.fade;
    let old_col = select(
        textureSampleLevel(old_tex, linear_sampler, old_uv, 0.0).rgb,
        sample_soft_old(old_uv, blur_r),
        blur_r > 0.35
    );

    // Subtle settle refraction on new theme right behind crest
    let new_uv = clamp(leaned_uv - rad_dir * (band * 8.0 * u_sw.fade) / res, vec2<f32>(0.001), vec2<f32>(0.999));
    let new_col = textureSampleLevel(new_tex, linear_sampler, new_uv, 0.0).rgb;

    // Soft dissolve across crest (glimm soft = 1.2 -> smooth transition width ~0.075)
    let half_soft = 0.062 * max(u_sw.soft, 0.15);
    let reveal_new = 1.0 - smoothstep(-half_soft, half_soft, d);
    var rgb = mix(old_col, new_col, reveal_new);

    // Subtle dusk fading out as snap releases
    let near = exp(-dist_px / (0.45 * min_dim));
    let dusk_mul = 1.0 - u_sw.dusk * (1.0 - near);
    rgb *= dusk_mul;

    // glimm band crest colour + wake + halo + fresnel/spec highlight
    let behind = max(-d, 0.0);
    let trail = smoothstep(0.0, 0.06, behind) * (1.0 - smoothstep(0.10, 0.55, behind)) * 0.14;
    let halo = exp(-d * d * 2.5) * 0.06 * 4.0 * u_sw.progress * (1.0 - u_sw.progress);
    let intensity = clamp(max(band, trail) + halo * (1.0 - band), 0.0, 1.0);

    let N = normalize(vec3<f32>(0.0, -slope * 0.18, 1.0));
    let ripple = sin(in.uv.x * 12.0 + in.uv.y * 3.0 + u_sw.time * 0.40) * 0.015;
    let pal_t = select(
        N.y * 0.08 + in.uv.y * 0.90 + in.uv.x * 0.16 + ripple + u_sw.time * 0.04,
        clamp(1.0 - behind * 3.2 + band * 0.25 + ripple, 0.0, 1.0),
        u_sw.use_stops > 0.5
    );
    let near_t = select(0.16, 0.06, u_sw.use_stops > 0.5);
    let band_col = (eval_palette(pal_t) * 0.50
        + eval_palette(pal_t - near_t) * 0.25
        + eval_palette(pal_t + near_t) * 0.25) * 1.15;

    let H = normalize(normalize(vec3<f32>(0.35, 0.55, 0.9)) + vec3<f32>(0.0, 0.0, 1.0));
    let fresnel = pow(1.0 - clamp(N.z, 0.0, 1.0), 3.0);
    let spec = pow(clamp(dot(N, H), 0.0, 1.0), 80.0);

    let entry = mix(0.25, 1.0, clamp(4.0 * u_sw.progress * (1.0 - u_sw.progress), 0.0, 1.0));
    let body_a = clamp(intensity * 0.72 * entry * u_sw.fade, 0.0, 0.85);
    let high = band * 1.1 * entry * 0.15 * u_sw.fade;
    let emit = (band_col * fresnel * 0.55 + vec3<f32>(spec) * 1.1) * high;

    rgb = rgb * (1.0 - body_a) + band_col * body_a + emit;
    return vec4<f32>(clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
