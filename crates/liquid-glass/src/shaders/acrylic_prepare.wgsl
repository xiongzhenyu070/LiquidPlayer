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
// Outputs `alpha = 0.0` so `liquid-rust`'s initial blit leaves empty margins transparent,
// preventing drop-shadow quads (`cov == 0`) from painting grey `virtual_acrylic` halos.
@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let dims = vec2<f32>(textureDimensions(scene_tex, 0));
    let px = vec2<i32>(in.pos.xy);
    let s = textureLoad(scene_tex, px, 0);
    let uv = in.pos.xy / max(dims, vec2<f32>(1.0));
    let is_light = u_bridge.x > 0.5;
    // Feeds `liquid-rust` in LiquidNative SDR mode only; motion restricted to top navbar zone.
    let nav_mask = 1.0 - smoothstep(0.08, 0.15, uv.y);
    let t = (u_bridge.z * 0.95) * nav_mask;
    let flow_gain = 0.25 + 0.75 * nav_mask;

    // Gentle travelling pale blue-white silk waves along the top navbar zone
    let wave1 = sin(uv.x * 11.0 + uv.y * 5.0 + t * 1.15) * 0.5 + 0.5;
    let wave2 = cos(uv.x * 7.5 - uv.y * 10.0 - t * 0.95) * 0.5 + 0.5;
    let micro_band = sin((uv.x * 32.0 + uv.y * 18.0) + wave1 * 1.3 - t * 0.9) * 0.5 + 0.5;
    let grain = (hash12(in.pos.xy * 0.5) - 0.5) * 0.010;
    let sheen = exp(-pow((uv.x * 0.88 + uv.y * 0.16) - (0.5 + 0.44 * sin(t * 0.78)), 2.0) * 11.0) * nav_mask;

    let pa = vec2<f32>(0.5 + 0.42 * sin(t * 0.78), 0.06 + 0.05 * cos(t * 0.52));
    let pb = vec2<f32>(0.5 + 0.40 * cos(t * 0.61 + 1.4), 0.08 + 0.05 * sin(t * 0.74 + 0.6));
    let pc = vec2<f32>(0.50 + 0.20 * sin(t * 0.46 + 3.1), 0.66);
    let orb_a = exp(-dot(uv - pa, uv - pa) * 5.0);
    let orb_b = exp(-dot(uv - pb, uv - pb) * 4.6);
    let orb_c = exp(-dot(uv - pc, uv - pc) * 3.8);

    var virtual_acrylic: vec3<f32>;
    if (is_light) {
        // Very pale cool ice-white mist <-> pure pearl highlight.
        let base = vec3<f32>(0.91, 0.93, 0.96);
        let ice_white = vec3<f32>(0.76, 0.88, 1.0);
        let mist_blue = vec3<f32>(0.82, 0.91, 0.99);
        let pure_pearl = vec3<f32>(1.0, 1.0, 1.0);
        virtual_acrylic = base
            + (ice_white - base) * ((orb_a * 0.58 + wave1 * 0.12) * flow_gain)
            + (mist_blue - base) * ((orb_b * 0.42 + wave2 * 0.10) * flow_gain)
            + (pure_pearl - base) * ((orb_c * 0.18 + micro_band * 0.12) * flow_gain + sheen * 0.45)
            + vec3<f32>(grain);
    } else {
        let base = vec3<f32>(0.10, 0.12, 0.16);
        let pale_ice = vec3<f32>(0.22, 0.32, 0.46);
        let silver_mist = vec3<f32>(0.26, 0.34, 0.44);
        let soft_cyan = vec3<f32>(0.18, 0.28, 0.40);
        virtual_acrylic = base
            + (pale_ice - base) * ((orb_a * 0.58 + wave1 * 0.12) * flow_gain)
            + (silver_mist - base) * ((orb_b * 0.44 + wave2 * 0.10) * flow_gain)
            + (soft_cyan - base) * ((orb_c * 0.18 + micro_band * 0.10) * flow_gain + sheen * 0.45)
            + vec3<f32>(grain * 0.6);
    }

    let flat_rgb = clamp(s.rgb + clamp(virtual_acrylic, vec3<f32>(0.0), vec3<f32>(1.0)) * (1.0 - s.a), vec3<f32>(0.0), vec3<f32>(1.0));
    return vec4<f32>(flat_rgb, 0.0);
}
