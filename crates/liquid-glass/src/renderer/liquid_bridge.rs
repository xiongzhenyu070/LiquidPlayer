use crate::renderer::{ColorScheme, FrameScene, GlassPanel, GlassTheme, UiLayer};
use liquid_rust::{Appearance, Color, Glass, Material, Rect as LrRect, Scene, Shadow, Shape};

/// Builds a `liquid_rust::Scene` from our declarative `GlassPanel` list.
///
/// Crystal-clear optical Apple Liquid Glass with zero milky frosted-plastic haze:
/// - `glass_opacity == 0.0` -> `frost = 0.0`, `transparency = 0.0` (pure optical crystal refraction).
/// - Live dynamic light angle driven by real-time cursor position instead of hardcoded 315 deg.
/// - Restrained specular/rim/hairline so `liquid-rust` never paints opaque static white bands.
pub(super) fn build_liquid_scene(scene: &FrameScene<'_>, panels: &[GlassPanel], screen_size: [f32; 2]) -> Scene {
    let mut lr = Scene::new();
    let is_dark = scene.color_scheme == ColorScheme::Dark;
    let is_candy = scene.theme == GlassTheme::Candy;
    let clarity = scene.glass_clarity.clamp(0.0, 1.0);
    let glass_op = scene.glass_opacity.clamp(0.0, 1.0);
    let op_curve = glass_op.powf(1.25);

    lr.appearance = Appearance {
        dark: is_dark,
        // Strictly 0.0 at glass_opacity == 0 so crystal mode has zero milky wash (both Home & Video!)
        transparency: (op_curve * 0.34 + (1.0 - clarity) * 0.10).clamp(0.0, 0.52),
        reduce_transparency: false,
        increase_contrast: false,
        reduce_motion: false,
        adapt_to_content: scene.is_video_mode,
    };
    lr.glass_on_glass = false;

    // Live cursor-reactive light angle so optical highlights shift naturally in real time
    let dx = scene.mouse_pos[0] - screen_size[0] * 0.5;
    let dy = scene.mouse_pos[1] - screen_size[1] * 0.5;
    let live_angle = if dx * dx + dy * dy > 16.0 {
        dy.atan2(dx).to_degrees().rem_euclid(360.0)
    } else {
        315.0
    };
    lr.set_light_angle(live_angle);

    let inv_dpi = 1.0 / scene.dpi_scale.max(1.0);
    let content_container = lr.add_container(6.0, 0);
    let overlay_container = lr.add_container(10.0, 2);

    for p in panels {
        if p.layer != UiLayer::Overlay {
            continue;
        }
        // Skip flat fullscreen modal scrims (handled cleanly by ui_overlay without glass refraction)
        if p.corner_radius <= 0.5 && p.ior_strength <= 0.01 {
            continue;
        }
        let opacity = p.opacity.clamp(0.0, 1.0);
        if opacity <= 0.015 || p.rect.w < 2.0 || p.rect.h < 2.0 {
            continue;
        }

        let scale = 1.0 + p.hover * 0.020 - p.press * 0.018;
        let stretch_x = 1.0 + p.vel_x.abs().clamp(0.0, 0.85) * 0.12 - p.vel_y.abs().clamp(0.0, 0.85) * 0.045;
        let stretch_y = 1.0 + p.vel_y.abs().clamp(0.0, 0.85) * 0.12 - p.vel_x.abs().clamp(0.0, 0.85) * 0.045;
        let cx = (p.rect.x + p.rect.w * 0.5) * inv_dpi;
        let cy = (p.rect.y + p.rect.h * 0.5) * inv_dpi;
        let w = p.rect.w * inv_dpi * scale * stretch_x;
        let h = p.rect.h * inv_dpi * scale * stretch_y;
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
            let mut m = if w > 220.0 && h < 88.0 {
                Material::clear_bar()
            } else {
                Material::clear()
            };
            m.frost = (op_curve * 0.22).clamp(0.0, 0.30);
            m.specular = 0.20;
            m.rim = 0.13;
            m.rim_shade = 0.09 + op_curve * 0.03;
            m.hairline = 0.16;
            m.edge = 0.44;
            m
        } else {
            // Pure optical crystal glass: zero milky frost at 0%, crisp optical edge refraction + inner crease
            let mut reg = Material::clear();
            reg.frost = (op_curve * 0.24 + (1.0 - clarity) * 0.10).clamp(0.0, 0.38);
            if !is_dark {
                reg.specular = 0.20;
                reg.rim = 0.12;
                reg.rim_shade = 0.10 + op_curve * 0.04;
                reg.hairline = 0.18;
                reg.edge = 0.46;
                reg.shadow = Shadow {
                    offset_y: 5.0,
                    blur: 13.0,
                    opacity: 0.07 + op_curve * 0.05,
                };
            } else {
                reg.specular = 0.22;
                reg.rim = 0.14;
                reg.rim_shade = 0.08;
                reg.hairline = 0.18;
                reg.edge = 0.44;
                reg.shadow = Shadow {
                    offset_y: 6.0,
                    blur: 15.0,
                    opacity: 0.13 + op_curve * 0.06,
                };
            }
            reg
        };

        // Apply clean luminous OKLab tint ONLY to genuine chromatic CTAs / active accent pills
        let [tr, tg, tb, ta] = p.tint_rgba;
        let chroma = (tr - tg).abs().max((tg - tb).abs()).max((tr - tb).abs());
        let luma = 0.2126 * tr + 0.7152 * tg + 0.0722 * tb;
        let tint_density = 0.36 + glass_op * 0.64;
        if chroma > 0.18 && ta > 0.22 && (!is_candy || luma > 0.42) {
            let tint_a = (ta * 0.42 * tint_density * opacity).clamp(0.05, 0.28);
            mat = mat.tint(Color {
                r: tr,
                g: tg,
                b: tb,
                a: tint_a,
            });
        } else if !scene.is_video_mode && ta > 0.24 && w < 200.0 && !is_candy {
            let active_col = if is_dark {
                Color { r: 0.72, g: 0.82, b: 0.98, a: 0.12 * tint_density * opacity }
            } else {
                Color { r: 0.18, g: 0.46, b: 0.94, a: 0.09 * tint_density * opacity }
            };
            mat = mat.tint(active_col);
        }

        // Deepen optical refraction & specular depth while dragging or pressing switches/sliders
        let drag_boost = (p.press * 0.7 + if p.liquid_knob { 0.65 } else { 0.0 } + (p.glow - 0.5).max(0.0) * 0.6).clamp(0.0, 1.0);
        if drag_boost > 0.02 {
            mat.specular = (mat.specular + 0.18 * drag_boost).min(0.85);
            mat.rim = (mat.rim + 0.12 * drag_boost).min(0.55);
            mat.edge = (mat.edge + 0.16 * drag_boost).min(0.88);
            mat.shadow.opacity = (mat.shadow.opacity + 0.06 * drag_boost).min(0.42);
        }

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

        if p.hover > 0.01 || p.press > 0.01 || p.liquid_knob {
            glass = glass.interactive();
        }
        if p.liquid_knob && p.progress_fill.is_none() {
            glass = glass.lens();
        }

        lr.add(glass);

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

    lr.physics = false;
    lr.update(0.0);
    lr
}
