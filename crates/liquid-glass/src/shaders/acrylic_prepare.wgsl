@group(0) @binding(0) var scene_tex: texture_2d<f32>;
@group(0) @binding(1) var<uniform> u_bridge: vec4<f32>; // x = is_light (1.0 light, 0.0 dark), y = glass_opacity, z = time, w = is_home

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

// Builds a faint, airy virtual Acrylic optical light field behind transparent areas
// so `liquid-rust` has subtle luminance/chroma structure to bend at bevels while keeping
// non-panel background pixels completely untouched after `acrylic_merge`.
// Time-driven flow is strictly restricted to the top navigation bar zone (`nav_mask`).
// Outputs `alpha = 1.0` into offscreen `content_tex` so `liquid-rust` never alters empty pixels!
@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let dims = vec2<f32>(textureDimensions(scene_tex, 0));
    let px = vec2<i32>(in.pos.xy);
    let s = textureLoad(scene_tex, px, 0);
    let uv = in.pos.xy / max(dims, vec2<f32>(1.0));
    let is_light = u_bridge.x > 0.5;
    // Feeds `liquid-rust` in LiquidNative SDR mode only; motion restricted to top navbar zone.
    let nav_mask = 1.0 - smoothstep(0.08, 0.14, uv.y);
    let t = (u_bridge.z * 0.72) * nav_mask;
    let flow_gain = 0.35 + 0.65 * nav_mask;

    // Gentle optical caustic waves + subtle pearl sheen drifting along the top navbar
    let wave1 = sin(uv.x * 10.0 + uv.y * 5.0 + t) * 0.5 + 0.5;
    let wave2 = cos(uv.x * 7.0 - uv.y * 12.0 - t * 0.85) * 0.5 + 0.5;
    let micro_band = sin((uv.x * 34.0 + uv.y * 20.0) + wave1 * 1.4 - t * 0.8) * 0.5 + 0.5;
    let grain = (hash12(in.pos.xy * 0.5) - 0.5) * 0.012;
    let sheen = exp(-pow((uv.x * 0.88 + uv.y * 0.16) - (0.5 + 0.42 * sin(t * 0.65)), 2.0) * 14.0) * nav_mask;

    let pa = vec2<f32>(0.30 + 0.22 * sin(t * 0.68), 0.10 + 0.08 * cos(t * 0.52));
    let pb = vec2<f32>(0.70 + 0.22 * cos(t * 0.59 + 1.7), 0.14 + 0.08 * sin(t * 0.74 + 0.6));
    let pc = vec2<f32>(0.50 + 0.20 * sin(t * 0.46 + 3.1), 0.66);
    let orb_a = exp(-dot(uv - pa, uv - pa) * 4.4);
    let orb_b = exp(-dot(uv - pb, uv - pb) * 4.0);
    let orb_c = exp(-dot(uv - pc, uv - pc) * 3.8);

    var virtual_acrylic: vec3<f32>;
    if (is_light) {
        // Very faint pale blue-white mist & pure pearl highlight.
        let base = vec3<f32>(0.91, 0.93, 0.96);
        let ice_white = vec3<f32>(0.83, 0.91, 0.99);
        let mist_blue = vec3<f32>(0.86, 0.93, 0.98);
        let pure_pearl = vec3<f32>(0.98, 0.99, 1.0);
        virtual_acrylic = base
            + (ice_white - base) * ((orb_a * 0.26 + wave1 * 0.06) * flow_gain)
            + (mist_blue - base) * ((orb_b * 0.22 + wave2 * 0.05) * flow_gain)
            + (pure_pearl - base) * ((orb_c * 0.14 + micro_band * 0.08) * flow_gain + sheen * 0.24)
            + vec3<f32>(grain);
    } else {
        let base = vec3<f32>(0.11, 0.13, 0.165);
        let pale_ice = vec3<f32>(0.19, 0.26, 0.36);
        let silver_mist = vec3<f32>(0.22, 0.27, 0.35);
        let soft_cyan = vec3<f32>(0.16, 0.24, 0.32);
        virtual_acrylic = base
            + (pale_ice - base) * ((orb_a * 0.26 + wave1 * 0.06) * flow_gain)
            + (silver_mist - base) * ((orb_b * 0.22 + wave2 * 0.05) * flow_gain)
            + (soft_cyan - base) * ((orb_c * 0.16 + micro_band * 0.06) * flow_gain + sheen * 0.24)
            + vec3<f32>(grain * 0.6);
    }

    let flat_rgb = clamp(s.rgb + clamp(virtual_acrylic, vec3<f32>(0.0), vec3<f32>(1.0)) * (1.0 - s.a), vec3<f32>(0.0), vec3<f32>(1.0));
    return vec4<f32>(flat_rgb, 1.0);
}
