use super::hit_test::{HitRegion, WidgetId};
use super::palette::theme_palette;
use super::UiAnimator;
use crate::config::AppConfig;
use liquid_glass::{ColorScheme, GlassPanel, GlassTheme, IconId, Rect, TextLabel, UiLayer};

pub(super) fn build_settings_backdrop(
    win_w: f32,
    win_h: f32,
    settings_t: f32,
    anim: &UiAnimator,
    panels: &mut Vec<GlassPanel>,
    hits: &mut Vec<HitRegion>,
) {
    let alpha = settings_t.clamp(0.0, 1.0);
    let pal = theme_palette(anim.theme, anim.color_scheme);
    let full_rect = Rect::new(0.0, 0.0, win_w, win_h);
    let mut backdrop = GlassPanel::capsule(full_rect, 0.0);
    backdrop.layer = UiLayer::Overlay;
    backdrop.opacity = alpha * 0.94;
    backdrop.ior_strength = 0.0;
    backdrop.blur_mix = 0.94;
    backdrop.shadow = 0.0;
    backdrop.tint_rgba = if pal.is_light {
        [0.92, 0.94, 0.98, 0.42]
    } else {
        [0.02, 0.03, 0.06, 0.62]
    };
    panels.push(backdrop);
    hits.push(HitRegion {
        id: WidgetId::SettingsBackdrop,
        rect: full_rect,
    });
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build_settings_modal(
    win_w: f32,
    win_h: f32,
    s: f32,
    settings_t: f32,
    anim: &mut UiAnimator,
    cfg: &AppConfig,
    panels: &mut Vec<GlassPanel>,
    labels: &mut Vec<TextLabel>,
    hits: &mut Vec<HitRegion>,
) {
    let alpha = settings_t.clamp(0.0, 1.0);
    let pal = theme_palette(anim.theme, anim.color_scheme);
    let tp = pal.text_primary;
    let ts = pal.text_secondary;

    // Centered floating Liquid Glass Settings Card with adaptive height
    let base_w = (580.0 * s).min(win_w - 44.0 * s);
    let base_h = (win_h - 68.0 * s).clamp(360.0 * s, 680.0 * s);
    let scale = 0.94 + 0.06 * settings_t;
    let cw = base_w * scale;
    let ch = base_h * scale;
    let cx = (win_w - cw) * 0.5;
    let cy = ((win_h - ch) * 0.5) + (1.0 - settings_t) * 26.0 * s;
    let card_r = Rect::new(cx, cy, cw, ch);

    let mut card = GlassPanel::capsule(card_r, 28.0 * s);
    card.layer = UiLayer::Overlay;
    card.z_order = 4;
    card.opacity = alpha;
    card.blur_mix = 0.78;
    card.ior_strength = if pal.is_native { 1.18 } else { 1.06 };
    card.shadow = 0.95;
    card.tint_rgba = if pal.is_light {
        [0.95, 0.97, 1.0, 0.68]
    } else {
        [0.07, 0.09, 0.14, 0.62]
    };
    panels.push(card);
    // Block backdrop clicks inside card bounds
    hits.push(HitRegion {
        id: WidgetId::SettingsCardBody,
        rect: card_r,
    });

    // Header: Title + Segmented [常规设置 | 关于] switch + Close button
    let head_y = card_r.y + 18.0 * s;
    labels.push(TextLabel {
        layer: UiLayer::Overlay,
        text: crate::i18n::tr("偏好设置", "Preferences").to_string(),
        x: card_r.x + 24.0 * s,
        y: head_y + 4.0 * s,
        max_w: 140.0 * s,
        max_h: 26.0 * s,
        font_size: 16.5 * s,
        line_height: 22.0 * s,
        color: [tp[0], tp[1], tp[2], (255.0 * alpha) as u8],
        bold: true,
        centered: false,
        clip_bounds: None,
    });

    let tab_w = 176.0 * s;
    let tab_h = 32.0 * s;
    let tab_r = Rect::new(card_r.x + (cw - tab_w) * 0.5, head_y, tab_w, tab_h);
    anim.settings_tab_rect = Some(tab_r);
    let mut tab_track = GlassPanel::capsule(tab_r, 16.0 * s);
    tab_track.layer = UiLayer::Overlay;
    tab_track.z_order = 5;
    tab_track.opacity = alpha;
    tab_track.shadow = 0.2;
    tab_track.tint_rgba = pal.switch_track;
    panels.push(tab_track);

    let tab_slide = anim.settings_tab_morph.value.clamp(0.0, 1.0);
    let tab_dragging = matches!(
        anim.dragging_switch,
        Some(WidgetId::SettingsTabGeneral | WidgetId::SettingsTabAbout)
    );
    let tab_hv = anim
        .hover_val(WidgetId::SettingsTabGeneral)
        .max(anim.hover_val(WidgetId::SettingsTabAbout));
    let tab_pv = anim
        .press_val(WidgetId::SettingsTabGeneral)
        .max(anim.press_val(WidgetId::SettingsTabAbout));
    let tab_fv = anim
        .flash_val(WidgetId::SettingsTabGeneral)
        .max(anim.flash_val(WidgetId::SettingsTabAbout));
    let tab_half = (tab_w - 4.0 * s) * 0.5;
    let mut tab_pill = GlassPanel::capsule(
        Rect::new(tab_r.x + 2.0 * s + tab_half * tab_slide, tab_r.y + 2.0 * s, tab_half, tab_h - 4.0 * s),
        (tab_h - 4.0 * s) * 0.5,
    );
    tab_pill.layer = UiLayer::Overlay;
    tab_pill.z_order = 6;
    tab_pill.opacity = alpha;
    tab_pill.hover = if tab_dragging { 1.0 } else { tab_hv };
    tab_pill.press = if tab_dragging { 1.0 } else { tab_pv };
    tab_pill.liquid_knob = tab_dragging || tab_pv > 0.08;
    tab_pill.vel_x = if tab_dragging {
        anim.switch_drag_vel_x
    } else {
        (anim.settings_tab_morph.velocity * 0.14).clamp(-1.0, 1.0)
    };
    tab_pill.ior_strength = 1.22;
    tab_pill.shadow = 0.35;
    tab_pill.glow = pal.accent_glow + tab_fv * 0.85 + if tab_dragging { 0.55 } else { 0.0 };
    tab_pill.tint_rgba = pal.accent_pill;
    panels.push(tab_pill);

    let tab_gen_r = Rect::new(tab_r.x, tab_r.y, tab_w * 0.5, tab_h);
    let tab_abt_r = Rect::new(tab_r.x + tab_w * 0.5, tab_r.y, tab_w * 0.5, tab_h);
    for (r, txt, active, wid) in [
        (tab_gen_r, crate::i18n::tr("常规", "General"), anim.settings_tab == 0, WidgetId::SettingsTabGeneral),
        (tab_abt_r, crate::i18n::tr("关于", "About"), anim.settings_tab == 1, WidgetId::SettingsTabAbout),
    ] {
        labels.push(TextLabel {
            layer: UiLayer::Overlay,
            text: txt.to_string(),
            x: r.x,
            y: r.y + 7.0 * s,
            max_w: r.w,
            max_h: r.h,
            font_size: 12.5 * s,
            line_height: 17.0 * s,
            color: if active {
                [pal.text_on_accent[0], pal.text_on_accent[1], pal.text_on_accent[2], (255.0 * alpha) as u8]
            } else {
                [ts[0], ts[1], ts[2], (230.0 * alpha) as u8]
            },
            bold: active,
            centered: true,
            clip_bounds: None,
        });
        hits.push(HitRegion { id: wid, rect: r });
    }

    let close_sz = 30.0 * s;
    let close_r = Rect::new(card_r.x + cw - close_sz - 20.0 * s, head_y + 1.0 * s, close_sz, close_sz);
    let mut close_btn = GlassPanel::capsule(close_r, close_sz * 0.5);
    close_btn.layer = UiLayer::Overlay;
    close_btn.z_order = 5;
    close_btn.opacity = alpha;
    close_btn.hover = anim.hover_val(WidgetId::SettingsClose);
    close_btn.press = anim.press_val(WidgetId::SettingsClose);
    close_btn.shadow = 0.25;
    close_btn.icon = IconId::Close;
    close_btn.icon_scale = 0.38;
    close_btn.tint_rgba = pal.button;
    panels.push(close_btn);
    hits.push(HitRegion {
        id: WidgetId::SettingsClose,
        rect: close_r,
    });

    let body_x = card_r.x + 22.0 * s;
    let body_w = cw - 44.0 * s;
    let body_top = head_y + 46.0 * s;
    let body_bottom = card_r.y + ch - 18.0 * s;
    let visible_h = (body_bottom - body_top).max(120.0 * s);
    let body_clip = Some([
        body_x as i32,
        body_top as i32,
        (body_x + body_w) as i32,
        body_bottom as i32,
    ]);

    if anim.settings_tab == 0 {
        let row_h = 52.0 * s;
        let row_gap = 8.0 * s;
        let total_rows = 14usize;
        let total_h = (total_rows as f32) * row_h + ((total_rows - 1) as f32) * row_gap;
        anim.settings_max_scroll = (total_h - visible_h).max(0.0);
        let scroll_y = anim.settings_scroll.value.clamp(0.0, anim.settings_max_scroll);
        let mut y = body_top - scroll_y;

        let row_visible = |ry: f32| -> bool {
            ry >= body_top - 4.0 * s && ry + row_h <= body_bottom + 4.0 * s
        };

        let push_row_bg = |panels: &mut Vec<GlassPanel>, ry: f32| {
            let mut rp = GlassPanel::capsule(Rect::new(body_x, ry, body_w, row_h), 18.0 * s);
            rp.layer = UiLayer::Overlay;
            rp.z_order = 5;
            rp.opacity = alpha * 0.92;
            rp.blur_mix = 0.50;
            rp.shadow = 0.15;
            rp.tint_rgba = if pal.is_light {
                [0.98, 0.99, 1.0, 0.18]
            } else {
                [0.11, 0.14, 0.21, 0.34]
            };
            panels.push(rp);
        };
        let push_row_label = |labels: &mut Vec<TextLabel>, ry: f32, title: &str, desc: &str, max_lbl_w: f32| {
            labels.push(TextLabel {
                layer: UiLayer::Overlay,
                text: title.to_string(),
                x: body_x + 14.0 * s,
                y: ry + 8.0 * s,
                max_w: max_lbl_w,
                max_h: 18.0 * s,
                font_size: 13.0 * s,
                line_height: 18.0 * s,
                color: [tp[0], tp[1], tp[2], (255.0 * alpha) as u8],
                bold: true,
                centered: false,
                clip_bounds: body_clip,
            });
            labels.push(TextLabel {
                layer: UiLayer::Overlay,
                text: desc.to_string(),
                x: body_x + 14.0 * s,
                y: ry + 28.0 * s,
                max_w: max_lbl_w,
                max_h: 16.0 * s,
                font_size: 10.5 * s,
                line_height: 15.0 * s,
                color: [ts[0], ts[1], ts[2], (220.0 * alpha) as u8],
                bold: false,
                centered: false,
                clip_bounds: body_clip,
            });
        };
        let push_seg_switch = |panels: &mut Vec<GlassPanel>,
                               labels: &mut Vec<TextLabel>,
                               hits: &mut Vec<HitRegion>,
                               anim: &mut UiAnimator,
                               wid: WidgetId,
                               rect: Rect,
                               left_lbl: &str,
                               right_lbl: &str,
                               is_right: bool| {
            let mut trk = GlassPanel::capsule(rect, rect.h * 0.5);
            trk.layer = UiLayer::Overlay;
            trk.z_order = 5;
            trk.opacity = alpha;
            trk.hover = anim.hover_val(wid);
            trk.press = anim.press_val(wid);
            trk.shadow = 0.18;
            trk.tint_rgba = pal.switch_track;
            panels.push(trk);

            let half = (rect.w - 4.0 * s) * 0.5;
            let sw_dragging = anim.dragging_switch == Some(wid);
            let sw_hv = anim.hover_val(wid);
            let sw_pv = anim.press_val(wid);
            let sw_t = anim.switch_val(wid, if is_right { 1.0 } else { 0.0 }).clamp(-0.08, 1.08);
            let sw_v = anim.switch_vel(wid);
            let jv = anim.jelly_vel(wid);
            let fv = anim.flash_val(wid);
            let th_x = rect.x + 2.0 * s + sw_t * half;
            let mut th = GlassPanel::capsule(
                Rect::new(th_x, rect.y + 2.0 * s, half, rect.h - 4.0 * s),
                (rect.h - 4.0 * s) * 0.5,
            );
            th.layer = UiLayer::Overlay;
            th.z_order = 6;
            th.opacity = alpha;
            th.hover = if sw_dragging { 1.0 } else { sw_hv };
            th.press = if sw_dragging { 1.0 } else { sw_pv };
            th.liquid_knob = sw_dragging || sw_pv > 0.08;
            th.ior_strength = 1.24;
            th.shadow = 0.30;
            th.glow = (if is_right { pal.accent_glow } else { 0.06 })
                + fv * 0.90
                + if sw_dragging { 0.55 } else { 0.0 };
            th.vel_x = (jv[0] + sw_v * 0.9 + if sw_dragging { anim.switch_drag_vel_x } else { 0.0 }).clamp(-1.0, 1.0);
            th.vel_y = (jv[1] - sw_v.abs() * 0.45).clamp(-1.0, 1.0);
            th.tint_rgba = pal.accent_pill;
            panels.push(th);

            for (i, txt) in [left_lbl, right_lbl].iter().enumerate() {
                let active = (i == 1) == is_right;
                labels.push(TextLabel {
                    layer: UiLayer::Overlay,
                    text: (*txt).to_string(),
                    x: rect.x + 2.0 * s + (i as f32) * half,
                    y: rect.y + 6.0 * s,
                    max_w: half,
                    max_h: rect.h,
                    font_size: 11.0 * s,
                    line_height: 15.0 * s,
                    color: if active {
                        [pal.text_on_accent[0], pal.text_on_accent[1], pal.text_on_accent[2], (255.0 * alpha) as u8]
                    } else {
                        [ts[0], ts[1], ts[2], (220.0 * alpha) as u8]
                    },
                    bold: active,
                    centered: true,
                    clip_bounds: body_clip,
                });
            }
            hits.push(HitRegion { id: wid, rect });
        };

        let seg_w = 104.0 * s;
        let seg_h = 28.0 * s;
        let seg_x = body_x + body_w - seg_w - 12.0 * s;
        let std_lbl_w = (body_w - seg_w - 36.0 * s).max(120.0 * s);

        // 1. 深浅外观
        if row_visible(y) {
            push_row_bg(&mut *panels, y);
            push_row_label(
                &mut *labels,
                y,
                crate::i18n::tr("外观模式", "Appearance"),
                crate::i18n::tr("白天与黑夜调色板即时切换", "Instant Light / Dark palette switch"),
                std_lbl_w,
            );
            push_seg_switch(
                &mut *panels, &mut *labels, &mut *hits, anim,
                WidgetId::SetToggleScheme,
                Rect::new(seg_x, y + (row_h - seg_h) * 0.5, seg_w, seg_h),
                crate::i18n::tr("黑夜", "Dark"),
                crate::i18n::tr("白天", "Light"),
                anim.color_scheme == ColorScheme::Light,
            );
        }
        y += row_h + row_gap;

        // 2. 玻璃主题
        if row_visible(y) {
            push_row_bg(&mut *panels, y);
            push_row_label(
                &mut *labels,
                y,
                crate::i18n::tr("玻璃风格", "Glass Style"),
                crate::i18n::tr("原生清透光学 / 糖果极光质感", "Native crystal optics / Candy aurora"),
                std_lbl_w,
            );
            push_seg_switch(
                &mut *panels, &mut *labels, &mut *hits, anim,
                WidgetId::SetToggleTheme,
                Rect::new(seg_x, y + (row_h - seg_h) * 0.5, seg_w, seg_h),
                crate::i18n::tr("原生", "Native"),
                crate::i18n::tr("糖果", "Candy"),
                anim.theme == GlassTheme::Candy,
            );
        }
        y += row_h + row_gap;

        // 2b. 液态玻璃不透明度（iOS 风格清透 <-> 柔光连续滑条）
        if row_visible(y) {
            let op_pct = (cfg.glass_opacity.clamp(0.0, 1.0) * 100.0).round() as i32;
            let slider_w = 136.0 * s;
            let slider_h = 12.0 * s;
            let pct_w = 40.0 * s;
            let op_lbl_w = (body_w - slider_w - pct_w - 42.0 * s).max(110.0 * s);
            push_row_bg(&mut *panels, y);
            push_row_label(
                &mut *labels,
                y,
                crate::i18n::tr("液态玻璃不透明度", "Glass Opacity"),
                crate::i18n::tr("左滑清透通亮 · 右滑柔光磨砂（实时生效）", "Clear crystal to soft frost (live)"),
                op_lbl_w,
            );
            let track_x = body_x + body_w - slider_w - 14.0 * s;
            let track_y = y + (row_h - slider_h) * 0.5;
            let track_r = Rect::new(track_x, track_y, slider_w, slider_h);
            let hv = anim.hover_val(WidgetId::SetGlassOpacityBar);
            let mut track = GlassPanel::capsule(track_r, slider_h * 0.5);
            track.layer = UiLayer::Overlay;
            track.z_order = 5;
            track.opacity = alpha;
            track.hover = hv;
            track.press = if anim.dragging_glass_opacity { 1.0 } else { 0.0 };
            track.shadow = 0.16;
            track.tint_rgba = pal.slider_track;
            track.progress_fill = Some(cfg.glass_opacity.clamp(0.0, 1.0));
            track.liquid_knob = anim.dragging_glass_opacity || hv > 0.12;
            track.vel_x = anim.glass_opacity_vel_x;
            panels.push(track);

            labels.push(TextLabel {
                layer: UiLayer::Overlay,
                text: format!("{op_pct}%"),
                x: track_x - pct_w - 6.0 * s,
                y: y + (row_h - 16.0 * s) * 0.5,
                max_w: pct_w,
                max_h: 18.0 * s,
                font_size: 11.5 * s,
                line_height: 15.0 * s,
                color: [tp[0], tp[1], tp[2], (240.0 * alpha) as u8],
                bold: true,
                centered: true,
                clip_bounds: body_clip,
            });
            // Generous vertical hit region so dragging the slider feels effortless
            hits.push(HitRegion {
                id: WidgetId::SetGlassOpacityBar,
                rect: Rect::new(track_x - 8.0 * s, y + 8.0 * s, slider_w + 16.0 * s, row_h - 16.0 * s),
            });
        }
        y += row_h + row_gap;

        // 3. 切换波浪动效
        if row_visible(y) {
            push_row_bg(&mut *panels, y);
            push_row_label(
                &mut *labels,
                y,
                crate::i18n::tr("切换波浪动效", "Wave Transition"),
                crate::i18n::tr("切换主题/日夜时触发全屏玻璃波浪", "Glass wave ripple on theme switch"),
                std_lbl_w,
            );
            push_seg_switch(
                &mut *panels, &mut *labels, &mut *hits, anim,
                WidgetId::SetToggleWave,
                Rect::new(seg_x, y + (row_h - seg_h) * 0.5, seg_w, seg_h),
                crate::i18n::tr("关闭", "Off"),
                crate::i18n::tr("开启", "On"),
                cfg.wave_transition,
            );
        }
        y += row_h + row_gap;

        // 4. 预选自动预览 + 时长 pill
        if row_visible(y) {
            let dur_w = 56.0 * s;
            let prev_seg_w = 90.0 * s;
            let prev_lbl_w = (body_w - dur_w - prev_seg_w - 44.0 * s).max(110.0 * s);
            push_row_bg(&mut *panels, y);
            push_row_label(
                &mut *labels,
                y,
                crate::i18n::tr("预选自动预览", "Hover Preview"),
                crate::i18n::tr("停留卡片自动试播，划过不乱播", "Auto-preview after hovering a card"),
                prev_lbl_w,
            );
            let sw_y = y + (row_h - seg_h) * 0.5;
            let dur_r = Rect::new(body_x + body_w - dur_w - 12.0 * s, sw_y, dur_w, seg_h);
            let mut dur_p = GlassPanel::capsule(dur_r, seg_h * 0.5);
            dur_p.layer = UiLayer::Overlay;
            dur_p.z_order = 5;
            dur_p.opacity = alpha;
            dur_p.hover = anim.hover_val(WidgetId::SetCyclePreviewDur);
            dur_p.press = anim.press_val(WidgetId::SetCyclePreviewDur);
            dur_p.shadow = 0.25;
            dur_p.tint_rgba = pal.button;
            panels.push(dur_p);
            labels.push(TextLabel {
                layer: UiLayer::Overlay,
                text: if crate::i18n::is_en() {
                    format!("{}s", cfg.preview_duration_secs)
                } else {
                    format!("{}秒", cfg.preview_duration_secs)
                },
                x: dur_r.x,
                y: dur_r.y + 6.0 * s,
                max_w: dur_r.w,
                max_h: dur_r.h,
                font_size: 11.5 * s,
                line_height: 15.0 * s,
                color: [tp[0], tp[1], tp[2], (245.0 * alpha) as u8],
                bold: true,
                centered: true,
                clip_bounds: body_clip,
            });
            hits.push(HitRegion {
                id: WidgetId::SetCyclePreviewDur,
                rect: dur_r,
            });
            push_seg_switch(
                &mut *panels, &mut *labels, &mut *hits, anim,
                WidgetId::SetTogglePreview,
                Rect::new(dur_r.x - prev_seg_w - 8.0 * s, sw_y, prev_seg_w, seg_h),
                crate::i18n::tr("关", "Off"),
                crate::i18n::tr("开", "On"),
                cfg.preview_enabled,
            );
        }
        y += row_h + row_gap;

        // 5. 自动续播进度
        if row_visible(y) {
            push_row_bg(&mut *panels, y);
            push_row_label(
                &mut *labels,
                y,
                crate::i18n::tr("断点续播", "Resume Playback"),
                crate::i18n::tr("再次打开视频时自动跳到上次进度", "Continue from last saved position"),
                std_lbl_w,
            );
            push_seg_switch(
                &mut *panels, &mut *labels, &mut *hits, anim,
                WidgetId::SetToggleResume,
                Rect::new(seg_x, y + (row_h - seg_h) * 0.5, seg_w, seg_h),
                crate::i18n::tr("关闭", "Off"),
                crate::i18n::tr("开启", "On"),
                cfg.resume_playback,
            );
        }
        y += row_h + row_gap;

        // 6. 记住上次音量
        if row_visible(y) {
            push_row_bg(&mut *panels, y);
            push_row_label(
                &mut *labels,
                y,
                crate::i18n::tr("记住音量", "Remember Volume"),
                crate::i18n::tr("重启播放器后保持上次调整的音量", "Keep volume across restarts"),
                std_lbl_w,
            );
            push_seg_switch(
                &mut *panels, &mut *labels, &mut *hits, anim,
                WidgetId::SetToggleRememberVol,
                Rect::new(seg_x, y + (row_h - seg_h) * 0.5, seg_w, seg_h),
                crate::i18n::tr("关闭", "Off"),
                crate::i18n::tr("开启", "On"),
                cfg.remember_volume,
            );
        }
        y += row_h + row_gap;

        // 7. 默认首页视图
        if row_visible(y) {
            push_row_bg(&mut *panels, y);
            push_row_label(
                &mut *labels,
                y,
                crate::i18n::tr("默认首页视图", "Default Home"),
                crate::i18n::tr("启动时打开效率网格或唱片氛围", "Start in Grid or 3D Vinyl view"),
                std_lbl_w,
            );
            push_seg_switch(
                &mut *panels, &mut *labels, &mut *hits, anim,
                WidgetId::SetToggleDefaultHome,
                Rect::new(seg_x, y + (row_h - seg_h) * 0.5, seg_w, seg_h),
                crate::i18n::tr("效率", "Grid"),
                crate::i18n::tr("唱片", "Vinyl"),
                cfg.default_home_style == "vinyl",
            );
        }
        y += row_h + row_gap;

        // 8. 液态玻璃质感（三档分段开关）
        if row_visible(y) {
            let q_total_w = 186.0 * s;
            let q_lbl_w = (body_w - q_total_w - 36.0 * s).max(110.0 * s);
            push_row_bg(&mut *panels, y);
            push_row_label(
                &mut *labels,
                y,
                crate::i18n::tr("液态玻璃质感", "Glass Quality"),
                crate::i18n::tr("满血液态 / 柔和磨砂 / 精简省电", "Liquid / Frosted / Lite"),
                q_lbl_w,
            );
            let q_idx = match cfg.glass_quality.as_str() {
                "frosted" => 1u8,
                "lite" => 2u8,
                _ => 0u8,
            };
            let q_x = body_x + body_w - q_total_w - 12.0 * s;
            let q_y = y + (row_h - seg_h) * 0.5;
            let mut q_track = GlassPanel::capsule(Rect::new(q_x, q_y, q_total_w, seg_h), seg_h * 0.5);
            q_track.layer = UiLayer::Overlay;
            q_track.z_order = 5;
            q_track.opacity = alpha;
            q_track.shadow = 0.08;
            q_track.tint_rgba = pal.switch_track;
            panels.push(q_track);
            let seg3_w = (q_total_w - 6.0 * s) / 3.0;
            let q_t = anim.switch_val(WidgetId::SetGlassQuality(0), q_idx as f32).clamp(-0.12, 2.12);
            let q_v = anim.switch_vel(WidgetId::SetGlassQuality(0));
            let q_fv = anim.flash_val(WidgetId::SetGlassQuality(q_idx));
            let pill_r = Rect::new(
                q_x + 3.0 * s + q_t * seg3_w,
                q_y + 2.0 * s,
                seg3_w,
                seg_h - 4.0 * s,
            );
            let mut pill = GlassPanel::capsule(pill_r, (seg_h - 4.0 * s) * 0.5);
            pill.layer = UiLayer::Overlay;
            pill.z_order = 6;
            pill.opacity = alpha;
            pill.glow = pal.accent_glow + q_fv * 0.85;
            pill.vel_x = (q_v * 0.9).clamp(-1.0, 1.0);
            pill.vel_y = (-q_v.abs() * 0.4).clamp(-1.0, 1.0);
            pill.shadow = 0.25;
            pill.tint_rgba = pal.accent_pill;
            panels.push(pill);
            let q_labels = if crate::i18n::is_en() {
                ["Liquid", "Frost", "Lite"]
            } else {
                ["液态", "磨砂", "精简"]
            };
            for (i, qlbl) in q_labels.iter().enumerate() {
                let sr = Rect::new(q_x + 3.0 * s + (i as f32) * seg3_w, q_y + 2.0 * s, seg3_w, seg_h - 4.0 * s);
                let active = q_idx == i as u8;
                if false {
                    let mut pill = GlassPanel::capsule(sr, (seg_h - 4.0 * s) * 0.5);
                    pill.layer = UiLayer::Overlay;
                    pill.opacity = alpha;
                    pill.glow = pal.accent_glow;
                    pill.shadow = 0.25;
                    pill.tint_rgba = pal.accent_pill;
                    panels.push(pill);
                }
                labels.push(TextLabel {
                    layer: UiLayer::Overlay,
                    text: qlbl.to_string(),
                    x: sr.x,
                    y: sr.y + 4.0 * s,
                    max_w: sr.w,
                    max_h: sr.h,
                    font_size: 11.0 * s,
                    line_height: 15.0 * s,
                    color: if active {
                        [pal.text_on_accent[0], pal.text_on_accent[1], pal.text_on_accent[2], (255.0 * alpha) as u8]
                    } else {
                        [ts[0], ts[1], ts[2], (230.0 * alpha) as u8]
                    },
                    bold: active,
                    centered: true,
                    clip_bounds: body_clip,
                });
                hits.push(HitRegion {
                    id: WidgetId::SetGlassQuality(i as u8),
                    rect: sr,
                });
            }
        }
        y += row_h + row_gap;

        // 9. 音频源码直通
        if row_visible(y) {
            push_row_bg(&mut *panels, y);
            push_row_label(
                &mut *labels,
                y,
                crate::i18n::tr("音频源码直通", "Audio Passthrough"),
                crate::i18n::tr("杜比全景声 / TrueHD / DTS-HD 直出功放", "Bitstream Atmos / TrueHD / DTS-HD"),
                std_lbl_w,
            );
            push_seg_switch(
                &mut *panels, &mut *labels, &mut *hits, anim,
                WidgetId::SetTogglePassthrough,
                Rect::new(seg_x, y + (row_h - seg_h) * 0.5, seg_w, seg_h),
                crate::i18n::tr("关闭", "Off"),
                crate::i18n::tr("开启", "On"),
                cfg.audio_passthrough,
            );
        }
        y += row_h + row_gap;

        // 10. WASAPI 独占音频
        if row_visible(y) {
            push_row_bg(&mut *panels, y);
            push_row_label(
                &mut *labels,
                y,
                crate::i18n::tr("WASAPI 独占音频", "WASAPI Exclusive"),
                crate::i18n::tr("绕过系统混音器以匹配源码采样率", "Bypass mixer for bit-perfect output"),
                std_lbl_w,
            );
            push_seg_switch(
                &mut *panels, &mut *labels, &mut *hits, anim,
                WidgetId::SetToggleExclusive,
                Rect::new(seg_x, y + (row_h - seg_h) * 0.5, seg_w, seg_h),
                crate::i18n::tr("关闭", "Off"),
                crate::i18n::tr("开启", "On"),
                cfg.audio_exclusive,
            );
        }
        y += row_h + row_gap;

        // 11. HDR 动态峰值计算
        if row_visible(y) {
            push_row_bg(&mut *panels, y);
            push_row_label(
                &mut *labels,
                y,
                crate::i18n::tr("HDR 动态峰值计算", "HDR Dynamic Peak"),
                crate::i18n::tr("实时分析每帧亮度以优化色调映射", "Per-frame luminance tone mapping"),
                std_lbl_w,
            );
            push_seg_switch(
                &mut *panels, &mut *labels, &mut *hits, anim,
                WidgetId::SetToggleHdrPeak,
                Rect::new(seg_x, y + (row_h - seg_h) * 0.5, seg_w, seg_h),
                crate::i18n::tr("关闭", "Off"),
                crate::i18n::tr("开启", "On"),
                cfg.hdr_compute_peak,
            );
        }
        y += row_h + row_gap;

        // 12. 真 HDR 显示器直出
        if row_visible(y) {
            push_row_bg(&mut *panels, y);
            push_row_label(
                &mut *labels,
                y,
                crate::i18n::tr("真 HDR 显示器直出", "Native HDR Output"),
                crate::i18n::tr("实验性 scRGB 16bit 直出（重启生效）", "Experimental scRGB 16-bit (restart)"),
                std_lbl_w,
            );
            push_seg_switch(
                &mut *panels, &mut *labels, &mut *hits, anim,
                WidgetId::SetToggleHdrOutput,
                Rect::new(seg_x, y + (row_h - seg_h) * 0.5, seg_w, seg_h),
                crate::i18n::tr("关闭", "Off"),
                crate::i18n::tr("开启", "On"),
                cfg.hdr_output,
            );
        }
        y += row_h + row_gap;

        // 13. 自动检查更新
        if row_visible(y) {
            push_row_bg(&mut *panels, y);
            push_row_label(
                &mut *labels,
                y,
                crate::i18n::tr("自动检查更新", "Auto Check Updates"),
                crate::i18n::tr("多源 CDN 自动检测新版本（可随时关闭）", "Multi-CDN update check on startup"),
                std_lbl_w,
            );
            push_seg_switch(
                &mut *panels, &mut *labels, &mut *hits, anim,
                WidgetId::SetToggleAutoUpdate,
                Rect::new(seg_x, y + (row_h - seg_h) * 0.5, seg_w, seg_h),
                crate::i18n::tr("关闭", "Off"),
                crate::i18n::tr("开启", "On"),
                cfg.auto_check_updates,
            );
        }
    } else {
        // About Page: concise description + multi-source update check
        anim.settings_max_scroll = 0.0;
        let mut y = body_top;
        let hero_h = 90.0 * s;
        let mut about_hero = GlassPanel::capsule(Rect::new(body_x, y, body_w, hero_h), 20.0 * s);
        about_hero.layer = UiLayer::Overlay;
        about_hero.z_order = 5;
        about_hero.opacity = alpha;
        about_hero.blur_mix = 0.48;
        about_hero.glow = pal.accent_glow;
        about_hero.tint_rgba = pal.accent_pill;
        panels.push(about_hero);

        labels.push(TextLabel {
            layer: UiLayer::Overlay,
            text: format!("LiquidPlayer v{}", env!("CARGO_PKG_VERSION")),
            x: body_x + 18.0 * s,
            y: y + 18.0 * s,
            max_w: body_w - 36.0 * s,
            max_h: 26.0 * s,
            font_size: 18.0 * s,
            line_height: 24.0 * s,
            color: [pal.text_on_accent[0], pal.text_on_accent[1], pal.text_on_accent[2], (255.0 * alpha) as u8],
            bold: true,
            centered: false,
            clip_bounds: body_clip,
        });
        labels.push(TextLabel {
            layer: UiLayer::Overlay,
            text: crate::i18n::tr(
                "一个优雅、小巧的液态玻璃媒体播放器（仍在开发中）",
                "An elegant, lightweight Liquid Glass media player (in development)",
            ).to_string(),
            x: body_x + 18.0 * s,
            y: y + 48.0 * s,
            max_w: body_w - 36.0 * s,
            max_h: 22.0 * s,
            font_size: 12.5 * s,
            line_height: 18.0 * s,
            color: [pal.text_on_accent[0], pal.text_on_accent[1], pal.text_on_accent[2], (230.0 * alpha) as u8],
            bold: false,
            centered: false,
            clip_bounds: body_clip,
        });

        y += hero_h + 12.0 * s;

        // Multi-source version check card
        let upd_h = 54.0 * s;
        let mut upd_card = GlassPanel::capsule(Rect::new(body_x, y, body_w, upd_h), 18.0 * s);
        upd_card.layer = UiLayer::Overlay;
        upd_card.z_order = 5;
        upd_card.opacity = alpha * 0.94;
        upd_card.blur_mix = 0.50;
        upd_card.shadow = 0.14;
        upd_card.tint_rgba = if pal.is_light {
            [0.98, 0.99, 1.0, 0.24]
        } else {
            [0.11, 0.14, 0.21, 0.36]
        };
        panels.push(upd_card);

        let (upd_title, upd_desc, btn_txt, is_avail) = match &anim.update_status {
            crate::updater::UpdateStatus::Idle => (
                crate::i18n::tr("软件更新", "Software Update").to_string(),
                crate::i18n::tr("多源 CDN / GitHub 自动回退检测", "Multi-CDN / GitHub fallback checker").to_string(),
                crate::i18n::tr("检查更新", "Check").to_string(),
                false,
            ),
            crate::updater::UpdateStatus::Checking => (
                crate::i18n::tr("正在检查更新...", "Checking for updates...").to_string(),
                crate::i18n::tr("正在尝试 jsDelivr CDN 与 GitHub 接口", "Trying jsDelivr CDN & GitHub API").to_string(),
                crate::i18n::tr("检查中...", "Checking...").to_string(),
                false,
            ),
            crate::updater::UpdateStatus::UpToDate { current, source } => (
                if crate::i18n::is_en() {
                    format!("Up to date (v{current})")
                } else {
                    format!("已是最新版本 (v{current})")
                },
                if crate::i18n::is_en() {
                    format!("Verified via {source}")
                } else {
                    format!("检测来源：{source}")
                },
                crate::i18n::tr("重新检查", "Recheck").to_string(),
                false,
            ),
            crate::updater::UpdateStatus::Available(info) => (
                if crate::i18n::is_en() {
                    format!("New version v{} available", info.version)
                } else {
                    format!("发现新版本 v{}", info.version)
                },
                if !info.notes.is_empty() {
                    info.notes.clone()
                } else if crate::i18n::is_en() {
                    format!("Source: {}", info.source_label)
                } else {
                    format!("来源：{}", info.source_label)
                },
                if crate::i18n::is_en() {
                    format!("Get v{}", info.version)
                } else {
                    format!("下载 v{}", info.version)
                },
                true,
            ),
            crate::updater::UpdateStatus::Failed(_) => (
                crate::i18n::tr("暂时无法连接更新源", "Unable to reach update servers").to_string(),
                crate::i18n::tr("请检查网络或代理设置后重试", "Check network or proxy and retry").to_string(),
                crate::i18n::tr("点击重试", "Retry").to_string(),
                false,
            ),
        };

        let btn_w = 112.0 * s;
        let btn_h = 30.0 * s;
        let btn_r = Rect::new(body_x + body_w - btn_w - 12.0 * s, y + (upd_h - btn_h) * 0.5, btn_w, btn_h);
        let max_upd_lbl_w = (body_w - btn_w - 38.0 * s).max(120.0 * s);
        labels.push(TextLabel {
            layer: UiLayer::Overlay,
            text: upd_title,
            x: body_x + 14.0 * s,
            y: y + 9.0 * s,
            max_w: max_upd_lbl_w,
            max_h: 18.0 * s,
            font_size: 13.0 * s,
            line_height: 17.0 * s,
            color: [tp[0], tp[1], tp[2], (255.0 * alpha) as u8],
            bold: true,
            centered: false,
            clip_bounds: body_clip,
        });
        labels.push(TextLabel {
            layer: UiLayer::Overlay,
            text: super::hit_test::truncate_middle_for_width(&upd_desc, max_upd_lbl_w, 10.5 * s),
            x: body_x + 14.0 * s,
            y: y + 29.0 * s,
            max_w: max_upd_lbl_w,
            max_h: 16.0 * s,
            font_size: 10.5 * s,
            line_height: 14.0 * s,
            color: [ts[0], ts[1], ts[2], (225.0 * alpha) as u8],
            bold: false,
            centered: false,
            clip_bounds: body_clip,
        });

        let uhv = anim.hover_val(WidgetId::SettingsUpdateAction);
        let upv = anim.press_val(WidgetId::SettingsUpdateAction);
        let mut u_btn = GlassPanel::capsule(btn_r, btn_h * 0.5);
        u_btn.layer = UiLayer::Overlay;
        u_btn.z_order = 6;
        u_btn.opacity = alpha;
        u_btn.hover = uhv;
        u_btn.press = upv;
        u_btn.shadow = 0.25;
        u_btn.glow = if is_avail { pal.accent_glow + 0.30 } else { 0.0 };
        u_btn.tint_rgba = if is_avail {
            [0.18, 0.56, 0.98, 0.72]
        } else {
            pal.button
        };
        panels.push(u_btn);
        labels.push(TextLabel {
            layer: UiLayer::Overlay,
            text: btn_txt,
            x: btn_r.x,
            y: btn_r.y + 7.0 * s,
            max_w: btn_r.w,
            max_h: btn_r.h,
            font_size: 11.5 * s,
            line_height: 15.0 * s,
            color: if is_avail {
                [255, 255, 255, (255.0 * alpha) as u8]
            } else {
                [tp[0], tp[1], tp[2], (250.0 * alpha) as u8]
            },
            bold: true,
            centered: true,
            clip_bounds: body_clip,
        });
        hits.push(HitRegion {
            id: WidgetId::SettingsUpdateAction,
            rect: btn_r,
        });

        y += upd_h + 16.0 * s;
        labels.push(TextLabel {
            layer: UiLayer::Overlay,
            text: crate::i18n::tr("致谢开源项目", "Open-Source Credits").to_string(),
            x: body_x + 4.0 * s,
            y,
            max_w: body_w - 8.0 * s,
            max_h: 20.0 * s,
            font_size: 12.5 * s,
            line_height: 17.0 * s,
            color: [ts[0], ts[1], ts[2], (240.0 * alpha) as u8],
            bold: true,
            centered: false,
            clip_bounds: body_clip,
        });
        y += 26.0 * s;

        let credits = [
            ("mpv / libmpv & FFmpeg", "LGPL-2.1 / GPL"),
            ("bilalgursen / liquid-glass", "MIT"),
            ("Jakub Antalik (Distortion Waves) & Noman Ijaz (glimm)", "MIT"),
            ("wgpu / winit / glyphon", "MIT / Apache-2.0"),
        ];

        let item_h = 48.0 * s;
        for (name, lic) in credits {
            if y + item_h > body_bottom {
                break;
            }
            let mut cp = GlassPanel::capsule(Rect::new(body_x, y, body_w, item_h), 16.0 * s);
            cp.layer = UiLayer::Overlay;
            cp.z_order = 5;
            cp.opacity = alpha * 0.92;
            cp.blur_mix = 0.48;
            cp.shadow = 0.15;
            cp.tint_rgba = pal.button;
            panels.push(cp);

            labels.push(TextLabel {
                layer: UiLayer::Overlay,
                text: name.to_string(),
                x: body_x + 14.0 * s,
                y: y + 8.0 * s,
                max_w: body_w - 28.0 * s,
                max_h: 18.0 * s,
                font_size: 12.5 * s,
                line_height: 17.0 * s,
                color: [tp[0], tp[1], tp[2], (255.0 * alpha) as u8],
                bold: true,
                centered: false,
                clip_bounds: body_clip,
            });
            labels.push(TextLabel {
                layer: UiLayer::Overlay,
                text: lic.to_string(),
                x: body_x + 14.0 * s,
                y: y + 27.0 * s,
                max_w: body_w - 28.0 * s,
                max_h: 16.0 * s,
                font_size: 10.5 * s,
                line_height: 14.0 * s,
                color: [ts[0], ts[1], ts[2], (220.0 * alpha) as u8],
                bold: false,
                centered: false,
                clip_bounds: body_clip,
            });
            y += item_h + 8.0 * s;
        }
    }
}

