@group(0) @binding(0) var scene_tex: texture_2d<f32>;
@group(0) @binding(1) var<uniform> u_bridge: vec4<f32>; // x = is_light (1.0 light, 0.0 dark), y = glass_opacity, z = time, w = is_home + 2*is_candy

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

fn hash12(p: vec2<f32>) -> f32 {
    let p3 = fract(vec3<f32>(p.xyx) * 0.1031);
    let d = dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * d);
}

// Builds a rich, micro-textured virtual Acrylic optical light field behind transparent areas
// so `liquid-rust` has real luminance/chroma structure to bend, magnify, and disperse at bevels
// even when Home sits over empty Win11 Acrylic (which DWM composites after our swapchain).
// Outputs `alpha = 0.0` so this field is NEVER drawn directly onto the background — only where
// Liquid Glass lenses refract it!
@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let dims = vec2<f32>(textureDimensions(scene_tex, 0));
    let px = vec2<i32>(in.pos.xy);
    let s = textureLoad(scene_tex, px, 0);
    let uv = in.pos.xy / max(dims, vec2<f32>(1.0));
    let is_light = u_bridge.x > 0.5;
    let is_candy = u_bridge.w >= 1.5;
    // Home flow: full-rate redraws drive this clock; keep motion
    // clearly visible but slow enough to read as flowing light,
    // not flicker. Amplitudes stay restrained (dark base stays dark;
    // this field is only seen through card-glass refraction).
    let t = u_bridge.z * 0.45;

    // Smooth optical caustic waves + ambient light swells aligned with Acrylic brightness
    let wave1 = sin(uv.x * 11.0 + uv.y * 5.0 + t) * 0.5 + 0.5;
    let wave2 = cos(uv.x * 7.0 - uv.y * 13.0 - t * 0.8) * 0.5 + 0.5;
    let micro_band = sin((uv.x * 38.0 + uv.y * 22.0) + wave1 * 1.4 - t * 0.6) * 0.5 + 0.5;
    let grain = (hash12(in.pos.xy * 0.5) - 0.5) * 0.018;
    // Diagonal sheen band travelling across the field.
    let sheen = exp(-pow((uv.x * 0.72 + uv.y * 0.42) - (0.5 + 0.38 * sin(t * 0.55)), 2.0) * 9.0);

    // Orbs drift on slow Lissajous paths instead of sitting still.
    let pa = vec2<f32>(0.24 + 0.13 * sin(t * 0.62), 0.18 + 0.10 * cos(t * 0.47));
    let pb = vec2<f32>(0.76 + 0.12 * cos(t * 0.53 + 1.7), 0.24 + 0.11 * sin(t * 0.71 + 0.6));
    let pc = vec2<f32>(0.50 + 0.16 * sin(t * 0.41 + 3.1), 0.76 + 0.09 * cos(t * 0.58 + 2.0));
    let orb_a = exp(-dot(uv - pa, uv - pa) * 4.2);
    let orb_b = exp(-dot(uv - pb, uv - pb) * 3.8);
    let orb_c = exp(-dot(uv - pc, uv - pc) * 3.4);

    var virtual_acrylic: vec3<f32>;
    if (is_candy) {
        // Candy flow: ice-blue / mint / sakura-violet, still at mid
        // luminance over a deep base so dark Home never washes pale.
        let base = select(vec3<f32>(0.42, 0.38, 0.58), vec3<f32>(0.86, 0.84, 0.94), is_light);
        let ice = vec3<f32>(0.55, 0.80, 0.98);
        let sakura = vec3<f32>(0.96, 0.62, 0.88);
        let mint = vec3<f32>(0.52, 0.94, 0.84);
        virtual_acrylic = base
            + (ice - base) * (orb_a * 0.30 + wave1 * 0.07 + sheen * 0.10)
            + (sakura - base) * (orb_b * 0.28 + wave2 * 0.06)
            + (mint - base) * (orb_c * 0.22 + micro_band * 0.07)
            + vec3<f32>(grain);
    } else if (is_light) {
        // Dark-adaptive: light field must not wash out dark content below.
        // Blue-white flow, but at mid luminance so bevels refract colour,
        // not white fog.
        let base = vec3<f32>(0.85, 0.87, 0.91);
        let sky = vec3<f32>(0.78, 0.86, 0.95);
        let pearl = vec3<f32>(0.93, 0.93, 0.96);
        let lilac = vec3<f32>(0.87, 0.83, 0.94);
        let warm = vec3<f32>(0.94, 0.89, 0.87);
        virtual_acrylic = base
            + (sky - base) * (orb_a * 0.24 + wave1 * 0.06)
            + (lilac - base) * (orb_b * 0.22 + wave2 * 0.05)
            + (warm - base) * (orb_c * 0.16)
            + (pearl - base) * (micro_band * 0.08 + sheen * 0.12)
            + vec3<f32>(grain);
    } else {
        let base = vec3<f32>(0.12, 0.135, 0.165);
        let cobalt = vec3<f32>(0.16, 0.24, 0.36);
        let violet = vec3<f32>(0.23, 0.18, 0.33);
        let cyan = vec3<f32>(0.14, 0.26, 0.32);
        virtual_acrylic = base
            + (cobalt - base) * (orb_a * 0.28 + wave1 * 0.08)
            + (violet - base) * (orb_b * 0.25 + wave2 * 0.07)
            + (cyan - base) * (orb_c * 0.18 + micro_band * 0.06 + sheen * 0.10)
            + vec3<f32>(grain * 0.6);
    }

    let flat_rgb = clamp(s.rgb + clamp(virtual_acrylic, vec3<f32>(0.0), vec3<f32>(1.0)) * (1.0 - s.a), vec3<f32>(0.0), vec3<f32>(1.0));
    return vec4<f32>(flat_rgb, 0.0);
}
