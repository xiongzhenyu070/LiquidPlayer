@group(0) @binding(0) var scene_tex: texture_2d<f32>;
@group(0) @binding(1) var<uniform> u_bridge: vec4<f32>; // x = is_light (1.0 light, 0.0 dark), y = glass_opacity, z = time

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
    let t = u_bridge.z * 0.18;

    // Smooth optical caustic waves + ambient light swells aligned with Acrylic brightness
    let wave1 = sin(uv.x * 11.0 + uv.y * 5.0 + t) * 0.5 + 0.5;
    let wave2 = cos(uv.x * 7.0 - uv.y * 13.0 - t * 0.8) * 0.5 + 0.5;
    let micro_band = sin((uv.x * 38.0 + uv.y * 22.0) + wave1 * 1.4) * 0.5 + 0.5;
    let grain = (hash12(in.pos.xy * 0.5) - 0.5) * 0.018;

    let orb_a = exp(-dot(uv - vec2<f32>(0.24, 0.16), uv - vec2<f32>(0.24, 0.16)) * 4.2);
    let orb_b = exp(-dot(uv - vec2<f32>(0.76, 0.22), uv - vec2<f32>(0.76, 0.22)) * 3.8);
    let orb_c = exp(-dot(uv - vec2<f32>(0.50, 0.78), uv - vec2<f32>(0.50, 0.78)) * 3.4);

    var virtual_acrylic: vec3<f32>;
    if (is_light) {
        // Dark-adaptive: light field must not wash out dark content below.
        // Blue-white flow, but at mid luminance so bevels refract colour,
        // not white fog.
        let base = vec3<f32>(0.16, 0.21, 0.30);
        let sky = vec3<f32>(0.18, 0.34, 0.55);
        let pearl = vec3<f32>(0.38, 0.48, 0.62);
        let lilac = vec3<f32>(0.32, 0.27, 0.48);
        let warm = vec3<f32>(0.48, 0.36, 0.30);
        virtual_acrylic = base
            + (sky - base) * (orb_a * 0.24 + wave1 * 0.06)
            + (lilac - base) * (orb_b * 0.22 + wave2 * 0.05)
            + (warm - base) * (orb_c * 0.16)
            + (pearl - base) * (micro_band * 0.08)
            + vec3<f32>(grain);
    } else {
        let base = vec3<f32>(0.12, 0.135, 0.165);
        let cobalt = vec3<f32>(0.16, 0.24, 0.36);
        let violet = vec3<f32>(0.23, 0.18, 0.33);
        let cyan = vec3<f32>(0.14, 0.26, 0.32);
        virtual_acrylic = base
            + (cobalt - base) * (orb_a * 0.28 + wave1 * 0.08)
            + (violet - base) * (orb_b * 0.25 + wave2 * 0.07)
            + (cyan - base) * (orb_c * 0.18 + micro_band * 0.06)
            + vec3<f32>(grain * 0.6);
    }

    let flat_rgb = clamp(s.rgb + clamp(virtual_acrylic, vec3<f32>(0.0), vec3<f32>(1.0)) * (1.0 - s.a), vec3<f32>(0.0), vec3<f32>(1.0));
    return vec4<f32>(flat_rgb, 0.0);
}
