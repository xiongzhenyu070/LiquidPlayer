use crate::renderer::{ColorScheme, FrameScene, GlassPanel, UiLayer};
use liquid_rust::{Appearance, Color, Glass, Material, Rect as LrRect, Scene, Shape};

/// Builds a `liquid_rust::Scene` from our declarative `GlassPanel` list.
///
/// Follows Apple iOS/macOS 26 Liquid Glass HIG:
/// - Video playback (`is_video_mode = true`): `Material::clear()` with `adapt_to_content = true`
///   for crisp, real-time video refraction and adaptive luminance.
/// - Library / Home (`is_video_mode = false`): `Material::regular()` with `adapt_to_content = false`
///   so floating navigation and control pills maintain reliable contrast against translucent backdrops.
/// - Adjacent floating overlay controls share a `Container` for `smin_w` liquid edge fusion.
pub(super) fn build_liquid_scene(scene: &FrameScene<'_>, panels: &[GlassPanel]) -> Scene {
    let mut lr = Scene::new();
    let is_dark = scene.color_scheme == ColorScheme::Dark;
    let clarity = scene.glass_clarity.clamp(0.0, 1.0);

    lr.appearance = Appearance {
        dark: is_dark,
        // clarity=1.0 -> ultra-clear crystal glass (0.06); lower clarity -> frostier
        transparency: (1.0 - clarity) * 0.45 + 0.06,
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
        if p.opacity <= 0.015 || p.rect.w < 2.0 || p.rect.h < 2.0 {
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
            Material::regular()
        };

        // Apply subtle OKLab tint only for intentional accent/CTA pills (avoiding muddy grey wash)
        let [tr, tg, tb, ta] = p.tint_rgba;
        let chroma = (tr - tg).abs().max((tg - tb).abs()).max((tr - tb).abs());
        if chroma > 0.14 && ta > 0.12 {
            let tint_a = (ta * 0.72 * p.opacity).clamp(0.08, 0.46);
            mat = mat.tint(Color {
                r: tr,
                g: tg,
                b: tb,
                a: tint_a,
            });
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

    lr
}
