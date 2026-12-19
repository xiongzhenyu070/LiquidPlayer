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
    let grain = (hash12(in.pos.xy * 0.5) - 0.5) * 0.045;

    let orb_a = exp(-dot(uv - vec2<f32>(0.24, 0.16), uv - vec2<f32>(0.24, 0.16)) * 5.5);
    let orb_b = exp(-dot(uv - vec2<f32>(0.76, 0.22), uv - vec2<f32>(0.76, 0.22)) * 5.0);
    let orb_c = exp(-dot(uv - vec2<f32>(0.50, 0.78), uv - vec2<f32>(0.50, 0.78)) * 4.2);

    var virtual_acrylic: vec3<f32>;
    if (is_light) {
        let base = vec3<f32>(0.82, 0.85, 0.90);
        let sky = vec3<f32>(0.68, 0.84, 0.99);
        let pearl = vec3<f32>(0.97, 0.96, 1.00);
        let lilac = vec3<f32>(0.86, 0.76, 0.98);
        let warm = vec3<f32>(0.98, 0.89, 0.84);
        virtual_acrylic = base
            + (sky - base) * (orb_a * 0.55 + wave1 * 0.16)
            + (lilac - base) * (orb_b * 0.50 + wave2 * 0.14)
            + (warm - base) * (orb_c * 0.35)
            + (pearl - base) * (micro_band * 0.22)
            + vec3<f32>(grain);
    } else {
        let base = vec3<f32>(0.11, 0.13, 0.17);
        let cobalt = vec3<f32>(0.18, 0.34, 0.56);
        let violet = vec3<f32>(0.30, 0.20, 0.48);
        let cyan = vec3<f32>(0.14, 0.38, 0.48);
        virtual_acrylic = base
            + (cobalt - base) * (orb_a * 0.65 + wave1 * 0.22)
            + (violet - base) * (orb_b * 0.60 + wave2 * 0.18)
            + (cyan - base) * (orb_c * 0.45 + micro_band * 0.16)
            + vec3<f32>(grain * 0.7);
    }

    let flat_rgb = clamp(s.rgb + clamp(virtual_acrylic, vec3<f32>(0.0), vec3<f32>(1.0)) * (1.0 - s.a), vec3<f32>(0.0), vec3<f32>(1.0));
    return vec4<f32>(flat_rgb, 0.0);
}
