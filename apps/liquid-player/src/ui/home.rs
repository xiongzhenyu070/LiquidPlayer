use super::hit_test::{fmt_time, truncate_middle_for_width, HitRegion, WidgetId};
use super::palette::theme_palette;
use super::UiAnimator;
use crate::library::MediaItem;
use liquid_glass::{CoverCard, GlassPanel, Rect, TextLabel, UiLayer};

/// Deterministic organic micro-jitter in [0.0, 1.0) so card exit/entrance waves feel
/// handcrafted and lively rather than rigidly mechanical row-by-row.
#[inline]
fn organic_card_jitter(idx: usize) -> f32 {
    let h = idx.wrapping_mul(37).wrapping_add(13) ^ (idx.wrapping_mul(17) >> 2);
    (h % 13) as f32 / 12.0
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build_efficiency_home(
    win_w: f32,
    win_h: f32,
    s: f32,
    mode_t: f32,
    bg_ui_fade: f32,
    anim: &mut UiAnimator,
    items: &[MediaItem],
    preview_video_idx: Option<usize>,
    cards: &mut Vec<CoverCard>,
    panels: &mut Vec<GlassPanel>,
    labels: &mut Vec<TextLabel>,
    hits: &mut Vec<HitRegion>,
) {
    let pad_x = 32.0 * s;
    let content_w = (win_w - pad_x * 2.0).max(360.0);
    let content_top = 82.0 * s;
    let hero_h = 82.0 * s;
    let gap = 18.0 * s;
    let cols = ((content_w / (245.0 * s)).floor() as usize).clamp(2, 5);
    let card_w = (content_w - gap * ((cols - 1) as f32)) / (cols as f32);
    let thumb_h = card_w * 0.56;
    let card_h = thumb_h + 62.0 * s;

    let rows = (items.len() + cols - 1) / cols;
    let total_content_h = hero_h + 20.0 * s + (rows as f32) * (card_h + gap);
    let visible_h = (win_h - content_top - 24.0 * s).max(120.0);
    anim.grid_max_scroll = (total_content_h - visible_h).max(0.0);
    let scroll_y = anim.grid_scroll.value.clamp(0.0, anim.grid_max_scroll);

    // Hero glides smoothly left with Q-bouncy elasticity as Vinyl enters from the right
    let hero_t = mode_t.clamp(-0.14, 1.15);
    let hero_slide_x = -hero_t * win_w * 0.46;
    let hero_alpha = (1.0 - (hero_t.max(0.0) * 1.45)).clamp(0.0, 1.0);

    let hero_y = content_top - scroll_y;
    let hero_rect = Rect::new(pad_x + hero_slide_x, hero_y, content_w, hero_h);
    let clip_top = (74.0 * s).round() as i32;
    let content_clip: Option<[i32; 4]> = None;

    let pal = theme_palette(anim.theme, anim.color_scheme);
    if hero_y + hero_h > 0.0 && hero_alpha > 0.01 {
        if hero_rect.y + 44.0 * s > clip_top as f32 {
            let hero_title = if crate::i18n::is_en() {
                format!("Library · {} Ready", items.len())
            } else {
                format!("高效片库 · {} 部就绪", items.len())
            };
            labels.push(TextLabel {
                layer: UiLayer::Content,
                text: hero_title,
                x: hero_rect.x + 24.0 * s,
                y: hero_rect.y + 16.0 * s,
                max_w: content_w * 0.58,
                max_h: 28.0 * s,
                font_size: 18.0 * s,
                line_height: 24.0 * s,
                color: [pal.text_primary[0], pal.text_primary[1], pal.text_primary[2], (255.0 * hero_alpha) as u8],
                bold: true,
                centered: false,
                clip_bounds: content_clip,
            });
        }
        if hero_rect.y + 67.0 * s > clip_top as f32 {
            labels.push(TextLabel {
                layer: UiLayer::Content,
                text: crate::i18n::tr(
                    "支持全格式硬解 · 拖入音视频/文件夹/外挂字幕即播 · 按 Tab 切换 3D 唱片氛围",
                    "Hardware decoding · Drop media, folders, or subtitles · Press Tab for 3D Vinyl",
                ).to_string(),
                x: hero_rect.x + 24.0 * s,
                y: hero_rect.y + 45.0 * s,
                max_w: content_w * 0.65,
                max_h: 22.0 * s,
                font_size: 12.5 * s,
                line_height: 18.0 * s,
                color: [pal.text_secondary[0], pal.text_secondary[1], pal.text_secondary[2], (225.0 * hero_alpha) as u8],
                bold: false,
                centered: false,
                clip_bounds: content_clip,
            });
        }

        // Quick action pills inside hero banner
        let btn_w = 122.0 * s;
        let btn_h = 40.0 * s;
        let open_folder_r = Rect::new(
            hero_rect.x + hero_rect.w - btn_w - 20.0 * s,
            hero_rect.y + 21.0 * s,
            btn_w,
            btn_h,
        );
        let open_video_r = Rect::new(
            open_folder_r.x - btn_w - 12.0 * s,
            hero_rect.y + 21.0 * s,
            btn_w,
            btn_h,
        );

        for (wid, rect, text, primary) in [
            (WidgetId::HeroOpenVideo, open_video_r, crate::i18n::tr("+ 打开视频", "+ Open"), true),
            (WidgetId::HeroOpenFolder, open_folder_r, crate::i18n::tr("+ 导入目录", "+ Folder"), false),
        ] {
            // Smoothly dissolve Hero buttons before reaching the Top Navigation Bar or behind centered modals.
            let nav_clear = ((rect.y - 64.0 * s) / (18.0 * s)).clamp(0.0, 1.0);
            let btn_alpha = hero_alpha * nav_clear * bg_ui_fade;
            if btn_alpha <= 0.01 {
                continue;
            }
            let hv = anim.hover_val(wid);
            let pv = anim.press_val(wid);
            let fv = anim.flash_val(wid);
            let jv = anim.jelly_vel(wid);
            let mut p = GlassPanel::capsule(anim.magnet_rect(wid, rect), 20.0 * s);
            p.layer = UiLayer::Overlay;
            p.z_order = 2;
            p.opacity = btn_alpha;
            p.hover = hv;
            p.press = pv;
            p.glow = (if primary { pal.accent_glow } else { 0.08 }) + fv * 0.85;
            p.vel_x = jv[0];
            p.vel_y = jv[1];
            p.tint_rgba = if primary {
                pal.accent_pill
            } else {
                pal.button
            };
            panels.push(p);
            if rect.y + rect.h > clip_top as f32 {
                labels.push(TextLabel {
                    layer: UiLayer::Overlay,
                    text: text.to_string(),
                    x: rect.x,
                    y: rect.y + 10.0 * s,
                    max_w: rect.w,
                    max_h: rect.h,
                    font_size: 13.5 * s,
                    line_height: 19.0 * s,
                    color: if primary {
                        [pal.text_on_accent[0], pal.text_on_accent[1], pal.text_on_accent[2], (255.0 * btn_alpha) as u8]
                    } else {
                        [pal.text_primary[0], pal.text_primary[1], pal.text_primary[2], (255.0 * btn_alpha) as u8]
                    },
                    bold: true,
                    centered: true,
                    clip_bounds: content_clip,
                });
                if mode_t < 0.35 && nav_clear > 0.35 && bg_ui_fade > 0.35 {
                    let hit_top = rect.y.max(clip_top as f32);
                    hits.push(HitRegion {
                        id: wid,
                        rect: Rect::new(rect.x, hit_top, rect.w, (rect.y + rect.h - hit_top).max(1.0)),
                    });
                }
            }
        }
    }

    // Responsive media card grid: Layer 1 Liquid Glass cards over Layer 0 Win11 Acrylic.
    // On view switch, cards sweep left in an organic Q-bouncy staggered wave!
    let grid_top = hero_y + hero_h + 20.0 * s;

    for (idx, item) in items.iter().enumerate() {
        let col = idx % cols;
        let row = idx / cols;

        // Organic, non-robotic stagger: left columns lead slightly, mixed with natural row & per-card rhythm
        let jitter = organic_card_jitter(idx) * 0.11;
        let delay = ((col as f32) * 0.055 + (row as f32) * 0.042 + jitter).clamp(0.0, 0.38);
        let raw_t = if mode_t >= 0.0 {
            ((mode_t - delay) / (1.0 - delay).max(0.25)).clamp(0.0, 1.18)
        } else {
            // Preserve Q-bouncy spring overshoot when returning to Efficiency view!
            mode_t * (1.0 + jitter * 2.2)
        };
        let card_alpha = (1.0 - (raw_t - 0.52).max(0.0) * 2.15).clamp(0.0, 1.0);
        if card_alpha <= 0.01 {
            continue;
        }

        // Smooth elastic horizontal sweep to the left + subtle playful vertical arc
        let ease_slide = if raw_t >= 0.0 {
            let t = raw_t.min(1.0);
            t * t * (3.0 - 2.0 * t)
        } else {
            raw_t * 0.65
        };
        let slide_x = -ease_slide * (win_w * 0.68 + card_w * 0.35);
        let arc_y = -(raw_t.clamp(0.0, 1.0) * std::f32::consts::PI).sin() * 10.0 * s;
        let elastic_scale = 1.0 - raw_t.clamp(0.0, 1.0) * 0.055;

        let cx = pad_x + (col as f32) * (card_w + gap) + slide_x;
        let cy = grid_top + (row as f32) * (card_h + gap) + arc_y;

        if cy + card_h < 0.0 || cy > win_h + 10.0 * s || cx + card_w < -40.0 * s {
            continue;
        }

        let wid = WidgetId::GridCard(idx);
        let hv = anim.hover_val(wid);
        let pv = anim.press_val(wid);
        let fv = anim.flash_val(wid);
        let jv = anim.jelly_vel(wid);
        let lift_y = -hv * 4.5 * s;
        let rect = Rect::new(cx, cy + lift_y, card_w, card_h);

        let mut base = GlassPanel::capsule(rect, 24.0 * s);
        base.opacity = card_alpha;
        base.hover = hv;
        base.press = pv;
        base.shadow = 0.12 + hv * 0.14;
        base.ior_strength = if pal.is_native { 1.22 } else { 1.08 };
        base.blur_mix = 0.16;
        base.glow = hv * (if pal.is_native { 0.18 } else { 0.35 }) + fv * 0.90;
        base.vel_x = jv[0];
        base.vel_y = jv[1];
        base.tint_rgba = if pal.is_native {
            [
                item.primary_rgb[0] * 0.10 + 0.88,
                item.primary_rgb[1] * 0.10 + 0.90,
                item.primary_rgb[2] * 0.10 + 0.94,
                if pal.is_light { 0.34 } else { 0.08 },
            ]
        } else if pal.is_light {
            [
                item.primary_rgb[0] * 0.25 + 0.72,
                item.primary_rgb[1] * 0.25 + 0.72,
                item.primary_rgb[2] * 0.25 + 0.76,
                0.38,
            ]
        } else {
            [
                item.primary_rgb[0] * 0.25 + 0.68,
                item.primary_rgb[1] * 0.25 + 0.72,
                item.primary_rgb[2] * 0.25 + 0.78,
                0.22,
            ]
        };
        panels.push(base);

        // Rounded cover art thumbnail rendered crisp on top of Liquid Glass plate
        let thumb_pad = 8.0 * s;
        let tw = card_w - thumb_pad * 2.0;
        let th = thumb_h - thumb_pad;
        cards.push(CoverCard {
            cover_id: Some(item.id),
            center: [rect.x + card_w * 0.5, rect.y + thumb_pad + th * 0.5],
            size: [tw, th],
            tilt_y_rad: 0.0,
            scale: (1.0 + hv * 0.018 - pv * 0.025) * elastic_scale,
            alpha: card_alpha,
            corner_radius: 16.0 * s,
            accent_rgb: item.primary_rgb,
            vinyl_reveal: 0.0,
            reflection_alpha: 0.0,
            hover_glow: hv + fv * 0.45,
            progress_ratio: item.progress_ratio(),
            spin_angle: 0.0,
            use_live_video: preview_video_idx == Some(idx),
        });

        let text_top = rect.y + thumb_pad + th + 8.0 * s;
        if text_top + 22.0 * s > clip_top as f32 {
            labels.push(TextLabel {
                layer: UiLayer::Content,
                text: truncate_middle_for_width(&item.title, card_w - 28.0 * s, 13.5 * s),
                x: rect.x + 14.0 * s,
                y: text_top,
                max_w: card_w - 28.0 * s,
                max_h: 22.0 * s,
                font_size: 13.5 * s,
                line_height: 19.0 * s,
                color: [pal.text_primary[0], pal.text_primary[1], pal.text_primary[2], (255.0 * card_alpha) as u8],
                bold: true,
                centered: false,
                clip_bounds: Some([
                    (rect.x + 10.0 * s).max(0.0) as i32,
                    (text_top as i32).max(clip_top),
                    (rect.x + card_w - 10.0 * s).max(0.0) as i32,
                    (text_top + 22.0 * s) as i32,
                ]),
            });
        }

        let sub_text = if item.resume_sec > 1.0 && item.duration_sec > 1.0 {
            if crate::i18n::is_en() {
                format!(
                    "Resume {} / {}",
                    fmt_time(item.resume_sec),
                    fmt_time(item.duration_sec)
                )
            } else {
                format!(
                    "继续 {} / {}",
                    fmt_time(item.resume_sec),
                    fmt_time(item.duration_sec)
                )
            }
        } else if item.duration_sec > 0.5 {
            format!("{} · {}", item.subtitle_tag, fmt_time(item.duration_sec))
        } else {
            item.subtitle_tag.clone()
        };

        let sub_top = text_top + 22.0 * s;
        if sub_top + 18.0 * s > clip_top as f32 {
            labels.push(TextLabel {
                layer: UiLayer::Content,
                text: sub_text,
                x: rect.x + 14.0 * s,
                y: sub_top,
                max_w: card_w - 28.0 * s,
                max_h: 18.0 * s,
                font_size: 11.5 * s,
                line_height: 16.0 * s,
                color: [pal.text_secondary[0], pal.text_secondary[1], pal.text_secondary[2], (220.0 * card_alpha) as u8],
                bold: false,
                centered: false,
                clip_bounds: Some([
                    (rect.x + 10.0 * s).max(0.0) as i32,
                    (sub_top as i32).max(clip_top),
                    (rect.x + card_w - 10.0 * s).max(0.0) as i32,
                    (sub_top + 18.0 * s) as i32,
                ]),
            });
        }

        if mode_t < 0.35 && rect.y + rect.h > clip_top as f32 {
            let hit_top = rect.y.max(clip_top as f32);
            hits.push(HitRegion {
                id: wid,
                rect: Rect::new(rect.x, hit_top, rect.w, (rect.y + rect.h - hit_top).max(1.0)),
            });
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build_vinyl_coverflow(
    win_w: f32,
    win_h: f32,
    s: f32,
    mode_t: f32,
    bg_ui_fade: f32,
    anim: &mut UiAnimator,
    items: &[MediaItem],
    preview_video_idx: Option<usize>,
    cards: &mut Vec<CoverCard>,
    panels: &mut Vec<GlassPanel>,
    labels: &mut Vec<TextLabel>,
    hits: &mut Vec<HitRegion>,
) {
    if items.is_empty() {
        return;
    }

    // Opposite-direction Q-bouncy slide: Vinyl CoverFlow enters from the right as Efficiency sweeps left!
    let alpha = ((mode_t - 0.08) * 1.22).clamp(0.0, 1.0);
    if alpha <= 0.01 {
        return;
    }

    let stage_cx = win_w * 0.5;
    let stage_cy = win_h * 0.46;
    let base_size = (win_h * 0.44).clamp(190.0 * s, 340.0 * s);
    let scroll = anim.carousel_pos.value;

    // Sort draw order from outer wings inward so the centered hero vinyl disc sits cleanly on top
    let mut order: Vec<(usize, f32)> = items
        .iter()
        .enumerate()
        .map(|(i, _)| (i, (i as f32) - scroll))
        .filter(|(_, diff)| diff.abs() < 4.6)
        .collect();
    order.sort_by(|a, b| b.1.abs().partial_cmp(&a.1.abs()).unwrap());

    for (idx, diff) in order {
        let item = &items[idx];
        let ad = diff.abs();
        let sign = diff.signum();

        // Subtle organic stagger from hero disc outward so discs fan into place from the right
        let disc_delay = (ad * 0.055 + organic_card_jitter(idx) * 0.04).clamp(0.0, 0.24);
        let disc_t = ((mode_t - disc_delay) / (1.0 - disc_delay).max(0.30)).clamp(0.0, 1.12);
        let slide_in_x = (1.0 - disc_t) * win_w * 0.58;
        let disc_alpha = ((disc_t - 0.06) * 1.35).clamp(0.0, 1.0);

        // Smooth non-linear CoverFlow spacing & perspective tilt
        let spread = if ad < 1.0 {
            diff * base_size * 0.76
        } else {
            sign * (base_size * 0.76 + (ad - 1.0) * base_size * 0.44)
        };
        let cx = stage_cx + spread - (1.0 - ad.min(1.0)) * base_size * 0.08 + slide_in_x;
        let cy = stage_cy + ad.min(2.5) * 6.0 * s;

        let tilt_y = (-diff * 0.62 - (1.0 - disc_t.min(1.0)) * 0.25).clamp(-0.78, 0.78);
        let scale = (1.06 - ad * 0.15).clamp(0.62, 1.08) * (0.90 + 0.10 * disc_t.min(1.05));
        let card_alpha = (1.0 - (ad - 2.6).max(0.0) * 0.55).clamp(0.0, 1.0) * disc_alpha;
        let vinyl_reveal = (1.0 - ad * 1.35).clamp(0.0, 1.0) * disc_t.clamp(0.0, 1.0);

        let wid = WidgetId::VinylCard(idx);
        let hv = anim.hover_val(wid);
        let fv = anim.flash_val(wid);

        cards.push(CoverCard {
            cover_id: Some(item.id),
            center: [cx, cy],
            size: [base_size, base_size],
            tilt_y_rad: tilt_y,
            scale: scale + hv * 0.025 + fv * 0.02,
            alpha: card_alpha,
            corner_radius: 24.0 * s,
            accent_rgb: item.primary_rgb,
            vinyl_reveal,
            reflection_alpha: 0.85,
            hover_glow: hv + vinyl_reveal * 0.35 + fv * 0.5,
            progress_ratio: item.progress_ratio(),
            spin_angle: if ad < 0.6 { anim.vinyl_spin_angle } else { 0.0 },
            use_live_video: preview_video_idx == Some(idx) && ad < 0.6,
        });

        if mode_t > 0.65 {
            let hit_w = base_size * scale * if vinyl_reveal > 0.3 { 1.15 } else { 0.78 };
            let hit_h = base_size * scale;
            hits.push(HitRegion {
                id: wid,
                rect: Rect::new(cx - hit_w * 0.5, cy - hit_h * 0.5, hit_w, hit_h),
            });
        }
    }

    // Bottom floating Liquid Glass Album Info & Play Dock (slides in from right-bottom with elastic settle)
    let active_idx = (scroll.round() as isize).clamp(0, items.len() as isize - 1) as usize;
    let active = &items[active_idx];

    let dock_slide_x = (1.0 - mode_t) * win_w * 0.32;
    let dock_slide_y = (1.0 - mode_t).max(0.0) * 26.0 * s;
    let dock_w = (540.0 * s).min(win_w - 48.0 * s);
    let dock_h = 84.0 * s;
    let dock_rect = Rect::new(
        (win_w - dock_w) * 0.5 + dock_slide_x,
        win_h - dock_h - 26.0 * s + dock_slide_y,
        dock_w,
        dock_h,
    );

    let dock_alpha = alpha * bg_ui_fade;
    if dock_alpha <= 0.01 {
        return;
    }

    let pal = theme_palette(anim.theme, anim.color_scheme);
    let mut dock = GlassPanel::capsule(dock_rect, 30.0 * s);
    dock.layer = UiLayer::Overlay;
    dock.z_order = 2;
    dock.opacity = dock_alpha;
    dock.ior_strength = 1.15;
    dock.blur_mix = 0.52;
    dock.tint_rgba = if pal.is_native || pal.is_light {
        pal.surface
    } else {
        [
            active.primary_rgb[0] * 0.25 + 0.68,
            active.primary_rgb[1] * 0.25 + 0.72,
            active.primary_rgb[2] * 0.25 + 0.78,
            0.24,
        ]
    };
    panels.push(dock);

    // Title & subtitle inside dock
    let title_max_w = (dock_w - 190.0 * s).max(80.0 * s);
    labels.push(TextLabel {
        layer: UiLayer::Overlay,
        text: truncate_middle_for_width(&active.title, title_max_w, 17.0 * s),
        x: dock_rect.x + 26.0 * s,
        y: dock_rect.y + 18.0 * s,
        max_w: title_max_w,
        max_h: 26.0 * s,
        font_size: 17.0 * s,
        line_height: 23.0 * s,
        color: [pal.text_primary[0], pal.text_primary[1], pal.text_primary[2], (255.0 * dock_alpha) as u8],
        bold: true,
        centered: false,
        clip_bounds: Some([
            (dock_rect.x + 22.0 * s).max(0.0) as i32,
            dock_rect.y as i32,
            (dock_rect.x + dock_w - 160.0 * s).max(0.0) as i32,
            (dock_rect.y + dock_h) as i32,
        ]),
    });

    let meta = truncate_middle_for_width(
        &if crate::i18n::is_en() {
            format!(
                "Disc {}/{} · {} · Scroll or swipe to switch",
                active_idx + 1,
                items.len(),
                active.subtitle_tag
            )
        } else {
            format!(
                "唱片 {}/{} · {} · 左右滑动或滚轮切碟",
                active_idx + 1,
                items.len(),
                active.subtitle_tag
            )
        },
        title_max_w,
        12.0 * s,
    );
    labels.push(TextLabel {
        layer: UiLayer::Overlay,
        text: meta,
        x: dock_rect.x + 26.0 * s,
        y: dock_rect.y + 46.0 * s,
        max_w: dock_w - 190.0 * s,
        max_h: 20.0 * s,
        font_size: 12.0 * s,
        line_height: 17.0 * s,
        color: [pal.text_secondary[0], pal.text_secondary[1], pal.text_secondary[2], (225.0 * dock_alpha) as u8],
        bold: false,
        centered: false,
        clip_bounds: None,
    });

    // Primary Q-bouncy Play pill inside dock
    let play_w = 126.0 * s;
    let play_h = 46.0 * s;
    let play_rect = Rect::new(
        dock_rect.x + dock_w - play_w - 18.0 * s,
        dock_rect.y + (dock_h - play_h) * 0.5,
        play_w,
        play_h,
    );
    let hv = anim.hover_val(WidgetId::VinylPlayCurrent);
    let pv = anim.press_val(WidgetId::VinylPlayCurrent);
    let fv = anim.flash_val(WidgetId::VinylPlayCurrent);
    let jv = anim.jelly_vel(WidgetId::VinylPlayCurrent);
    let mut play_btn = GlassPanel::capsule(anim.magnet_rect(WidgetId::VinylPlayCurrent, play_rect), 23.0 * s);
    play_btn.layer = UiLayer::Overlay;
    play_btn.z_order = 3;
    play_btn.opacity = dock_alpha;
    play_btn.hover = hv;
    play_btn.press = pv;
    play_btn.glow = pal.accent_glow + fv * 0.90;
    play_btn.vel_x = jv[0];
    play_btn.vel_y = jv[1];
    play_btn.ior_strength = 1.25;
    play_btn.tint_rgba = if pal.is_native {
        pal.accent_pill
    } else {
        [
            (active.primary_rgb[0] * 0.7 + 0.25).min(1.0),
            (active.primary_rgb[1] * 0.7 + 0.25).min(1.0),
            (active.primary_rgb[2] * 0.7 + 0.30).min(1.0),
            0.42,
        ]
    };
    panels.push(play_btn);

    labels.push(TextLabel {
        layer: UiLayer::Overlay,
        text: crate::i18n::tr("立即播放", "Play Now").to_string(),
        x: play_rect.x,
        y: play_rect.y + 13.0 * s,
        max_w: play_rect.w,
        max_h: play_rect.h,
        font_size: 14.0 * s,
        line_height: 20.0 * s,
        color: if pal.is_native {
            [pal.text_on_accent[0], pal.text_on_accent[1], pal.text_on_accent[2], (255.0 * dock_alpha) as u8]
        } else {
            [255, 255, 255, (255.0 * dock_alpha) as u8]
        },
        bold: true,
        centered: true,
        clip_bounds: None,
    });
    if mode_t > 0.65 && bg_ui_fade > 0.35 {
        hits.push(HitRegion {
            id: WidgetId::VinylPlayCurrent,
            rect: play_rect,
        });
    }
}

pub(super) fn build_audio_vinyl_stage(
    win_w: f32,
    win_h: f32,
    s: f32,
    anim: &UiAnimator,
    item: &MediaItem,
    cards: &mut Vec<CoverCard>,
) {
    let base_size = (win_h * 0.46).clamp(210.0 * s, 360.0 * s);
    let morph = anim.audio_cover_morph.value.clamp(0.0, 1.0);
    let stage_cx = win_w * 0.5 - base_size * 0.08;
    let stage_cy = win_h * 0.44;
    cards.push(CoverCard {
        cover_id: Some(item.id),
        center: [stage_cx, stage_cy],
        size: [base_size, base_size],
        tilt_y_rad: 0.0,
        scale: 0.92 + 0.08 * morph,
        alpha: morph,
        corner_radius: 22.0 * s,
        accent_rgb: item.primary_rgb,
        vinyl_reveal: 1.0,
        reflection_alpha: 0.85,
        hover_glow: 0.35,
        progress_ratio: 0.0,
        spin_angle: anim.vinyl_spin_angle,
        use_live_video: false,
    });
}
