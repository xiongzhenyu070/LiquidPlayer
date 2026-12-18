use crate::renderer::{ColorScheme, FrameScene, GlassPanel, UiLayer};
use liquid_rust::{Appearance, Color, Glass, Material, Rect as LrRect, Scene, Shadow, Shape};

/// Builds a `liquid_rust::Scene` from our declarative `GlassPanel` list.
///
/// Follows Apple iOS/macOS 26 Liquid Glass HIG:
/// - Video playback (`is_video_mode = true`): `Material::clear()` with `adapt_to_content = true`
///   for crisp, real-time video refraction and adaptive luminance.
/// - Library / Home (`is_video_mode = false`): `Material::regular()` tuned for crisp physical
///   tactility over translucent Win11 Acrylic (visible floating shadow, specular rim, hairline).
/// - Adjacent floating overlay controls share a `Container` for `smin_w` liquid edge fusion.
/// - Calls `lr.physics = false; lr.update(0.0);` so newly constructed nodes settle immediately
///   to `presence = 1.0` (our own O(1) analytic springs drive motion/hover/press/fade).
pub(super) fn build_liquid_scene(scene: &FrameScene<'_>, panels: &[GlassPanel]) -> Scene {
    let mut lr = Scene::new();
    let is_dark = scene.color_scheme == ColorScheme::Dark;
    let clarity = scene.glass_clarity.clamp(0.0, 1.0);

    lr.appearance = Appearance {
        dark: is_dark,
        // clarity=1.0 -> crystal-clear glass (0.08); lower clarity -> frostier
        transparency: (1.0 - clarity) * 0.42 + 0.08,
        reduce_transparency: false,
        increase_contrast: false,
        reduce_motion: false,
        adapt_to_content: scene.is_video_mode,
    };
    lr.glass_on_glass = false;
    lr.set_light_angle(315.0);

    let inv_dpi = 1.0 / scene.dpi_scale.max(1.0);
    let content_container = lr.add_container(6.0, 0);
    let overlay_container = lr.add_container(10.0, 2);

    for p in panels {
        if p.layer != UiLayer::Overlay {
            continue;
        }
        let opacity = p.opacity.clamp(0.0, 1.0);
        if opacity <= 0.015 || p.rect.w < 2.0 || p.rect.h < 2.0 {
            continue;
        }

        let scale = 1.0 + p.hover * 0.020 - p.press * 0.022;
        let cx = (p.rect.x + p.rect.w * 0.5) * inv_dpi;
        let cy = (p.rect.y + p.rect.h * 0.5) * inv_dpi;
        let w = p.rect.w * inv_dpi * scale;
        let h = p.rect.h * inv_dpi * scale;
        let rx = cx - w * 0.5;
        let ry = cy - h * 0.5;
        let rect = LrRect::new(rx, ry, w, h);

        let r_pt = p.corner_radius * inv_dpi;
        let min_dim = w.min(h);
        let shape = if r_pt >= min_dim * 0.44 {
            Shape::Capsule
        } else {
            Shape::Rounded(r_pt.clamp(2.0, min_dim * 0.5))
        };

        let mut mat = if scene.is_video_mode {
            if w > 220.0 && h < 88.0 {
                Material::clear_bar()
            } else {
                Material::clear()
            }
        } else {
            let mut reg = Material::regular();
            // Boost tactile Apple macOS 26 glass definition so floating pills read cleanly
            // over bright translucent Light Acrylic without ever looking muddy or invisible.
            if !is_dark {
                reg.specular = 0.44;
                reg.rim = 0.20;
                reg.rim_shade = 0.08;
                reg.hairline = 0.30;
                reg.edge = 0.28;
                reg.shadow = Shadow {
                    offset_y: 6.0,
                    blur: 14.0,
                    opacity: 0.11,
                };
            } else {
                reg.specular = 0.38;
                reg.rim = 0.19;
                reg.hairline = 0.26;
                reg.shadow = Shadow {
                    offset_y: 7.0,
                    blur: 16.0,
                    opacity: 0.16,
                };
            }
            reg
        };

        // Apply subtle OKLab tint for chromatic CTAs AND highlighted active pills
        let [tr, tg, tb, ta] = p.tint_rgba;
        let chroma = (tr - tg).abs().max((tg - tb).abs()).max((tr - tb).abs());
        if chroma > 0.12 && ta > 0.12 {
            let tint_a = (ta * 0.65 * opacity).clamp(0.08, 0.42);
            mat = mat.tint(Color {
                r: tr,
                g: tg,
                b: tb,
                a: tint_a,
            });
        } else if !scene.is_video_mode && ta > 0.24 && w < 200.0 {
            // Subtle tactile highlight for active segmented tabs (e.g. 效率视图 / 原生)
            let active_col = if is_dark {
                Color { r: 0.72, g: 0.80, b: 0.96, a: 0.16 * opacity }
            } else {
                Color { r: 0.20, g: 0.42, b: 0.88, a: 0.11 * opacity }
            };
            mat = mat.tint(active_col);
        }

        // Smoothly scale optical effects when a panel (HUD / drawer) is fading in or out
        if opacity < 0.99 {
            mat.refraction *= opacity;
            mat.frost *= opacity;
            mat.specular *= opacity;
            mat.rim *= opacity;
            mat.rim_shade *= opacity;
            mat.hairline *= opacity;
            mat.edge *= opacity;
            mat.shadow.opacity *= opacity;
        }

        let container = match p.layer {
            UiLayer::Content => content_container,
            UiLayer::Overlay => overlay_container,
        };

        let mut glass = Glass::new(rect)
            .shape(shape)
            .material(mat)
            .container(container);

        if p.hover > 0.01 || p.press > 0.01 {
            glass = glass.interactive();
        }
        if p.liquid_knob && p.progress_fill.is_none() {
            glass = glass.lens();
        }

        lr.add(glass);

        // When dragging a progress/volume bar, spawn a real refracting liquid-lens thumb!
        if let Some(prog) = p.progress_fill {
            if p.liquid_knob {
                let knob_x = rx + w * prog.clamp(0.0, 1.0);
                let knob_y = ry + h * 0.5;
                let stretch = 1.0 + p.vel_x.abs().clamp(0.0, 0.6) * 0.35;
                let kw = (h * 2.25).clamp(18.0, 34.0) * stretch;
                let kh = (h * 1.85).clamp(16.0, 26.0) / stretch.sqrt();
                let knob_rect = LrRect::new(knob_x - kw * 0.5, knob_y - kh * 0.5, kw, kh);
                lr.add(
                    Glass::new(knob_rect)
                        .shape(Shape::Capsule)
                        .material(Material::clear())
                        .lens()
                        .interactive()
                        .z(3),
                );
            }
        }
    }

    // Critical: `Scene::add()` spawns every node at `presence = 0.0`. Snap immediately to `1.0`
    // because our own analytic springs drive hover/press/fade/layout motion per frame.
    lr.physics = false;
    lr.update(0.0);
    lr
}
