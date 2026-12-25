use super::hit_test::{fmt_time, truncate_middle_for_width, HitRegion, WidgetId};
use super::palette::theme_palette;
use super::{LumaElem, UiAnimator};
use crate::library::MediaItem;
use liquid_glass::{GlassPanel, IconId, Rect, TextLabel, UiLayer};
use mpv_bridge::PlaybackState;

#[allow(clippy::too_many_arguments)]
pub(super) fn build_playback_controls(
    win_w: f32,
    win_h: f32,
    s: f32,
    chrome_t: f32,
    alpha: f32,
    is_audio_only: bool,
    anim: &mut UiAnimator,
    playback: &PlaybackState,
    panels: &mut Vec<GlassPanel>,
    labels: &mut Vec<TextLabel>,
    hits: &mut Vec<HitRegion>,
) {
    let base_bar_w = (win_w - 48.0 * s).clamp(380.0 * s, 840.0 * s);
    let base_bar_h = 88.0 * s;
    let bar_scale = 0.94 + 0.06 * chrome_t;
    let bar_w = base_bar_w * bar_scale;
    let bar_h = base_bar_h * bar_scale;
    let y_slide = (1.0 - chrome_t) * (110.0 * s);
    let bar_rect = Rect::new(
        (win_w - bar_w) * 0.5,
        win_h - bar_h - 20.0 * s + y_slide + (base_bar_h - bar_h) * 0.5,
        bar_w,
        bar_h,
    );

    let pal = theme_palette(anim.theme, anim.color_scheme);
    let is_video_playing = !is_audio_only;

    let mut dock = GlassPanel::capsule(bar_rect, bar_h * 0.5);
    dock.layer = UiLayer::Overlay;
    dock.z_order = 2;
    dock.opacity = alpha;
    dock.ior_strength = if pal.is_native { 1.25 } else { 1.18 };
    dock.blur_mix = 0.52;
    dock.tint_rgba = pal.surface;
    panels.push(dock);

    // Row 1: Time labels + Liquid Seek Slider
    let dur = playback.duration.max(0.0);
    let live_ratio = if anim.dragging_seek {
        anim.seek_preview_ratio
    } else if dur > 0.1 {
        (playback.time_pos / dur).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    let display_pos = if anim.dragging_seek {
        (anim.seek_preview_ratio as f64) * dur
    } else {
        playback.time_pos
    };

    let row1_y = bar_rect.y + 14.0 * s;
    let left_time_r = Rect::new(bar_rect.x + 20.0 * s, row1_y - 2.0 * s, 68.0 * s, 20.0 * s);
    let right_time_r = Rect::new(bar_rect.x + bar_w - 84.0 * s, row1_y - 2.0 * s, 64.0 * s, 20.0 * s);
    let tp_left = anim.elem_text_rgb(LumaElem::SeekTimeLeft, left_time_r, pal.text_primary, false, is_video_playing);
    let ts_right = anim.elem_text_rgb(LumaElem::SeekTimeRight, right_time_r, pal.text_secondary, true, is_video_playing);
    labels.push(TextLabel {
        layer: UiLayer::Overlay,
        text: fmt_time(display_pos),
        x: left_time_r.x,
        y: left_time_r.y,
        max_w: left_time_r.w,
        max_h: left_time_r.h,
        font_size: 12.0 * s,
        line_height: 16.0 * s,
        color: [tp_left[0], tp_left[1], tp_left[2], (240.0 * alpha) as u8],
        bold: true,
        centered: false,
        clip_bounds: None,
    });
    labels.push(TextLabel {
        layer: UiLayer::Overlay,
        text: fmt_time(dur),
        x: right_time_r.x,
        y: right_time_r.y,
        max_w: right_time_r.w,
        max_h: right_time_r.h,
        font_size: 12.0 * s,
        line_height: 16.0 * s,
        color: [ts_right[0], ts_right[1], ts_right[2], (225.0 * alpha) as u8],
        bold: false,
        centered: true,
        clip_bounds: None,
    });

    let seek_hv = anim.hover_val(WidgetId::SeekBar);
    let track_h = (8.0 + seek_hv * 4.0) * s;
    let seek_rect = Rect::new(
        bar_rect.x + 86.0 * s,
        row1_y + (12.0 * s - track_h) * 0.5,
        (bar_w - 172.0 * s).max(80.0),
        track_h,
    );
    let mut seek_panel = GlassPanel::capsule(seek_rect, track_h * 0.5);
    seek_panel.layer = UiLayer::Overlay;
    seek_panel.z_order = 3;
    seek_panel.opacity = alpha;
    seek_panel.shadow = 0.15;
    seek_panel.hover = seek_hv;
    seek_panel.tint_rgba = pal.slider_track;
    seek_panel.progress_fill = Some(live_ratio);
    seek_panel.liquid_knob = true;
    seek_panel.vel_x = anim.seek_vel_x;
    panels.push(seek_panel);

    hits.push(HitRegion {
        id: WidgetId::SeekBar,
        rect: Rect::new(seek_rect.x, row1_y - 6.0 * s, seek_rect.w, 24.0 * s),
    });

    // Row 2: Transport & Track Buttons
    let row2_y = bar_rect.y + 40.0 * s;
    let btn_h = 36.0 * s;

    // Play / Pause circle button
    let play_r = Rect::new(bar_rect.x + 20.0 * s + 44.0 * s, row2_y, 44.0 * s, btn_h);
    let play_jv = anim.jelly_vel(WidgetId::PlayToggle);
    let play_fv = anim.flash_val(WidgetId::PlayToggle);
    let mut play_p = GlassPanel::capsule(anim.magnet_rect(WidgetId::PlayToggle, play_r), btn_h * 0.5);
    play_p.layer = UiLayer::Overlay;
    play_p.z_order = 3;
    play_p.opacity = alpha;
    play_p.hover = anim.hover_val(WidgetId::PlayToggle);
    play_p.press = anim.press_val(WidgetId::PlayToggle);
    play_p.glow = pal.accent_glow + play_fv * 0.90;
    play_p.vel_x = play_jv[0];
    play_p.vel_y = play_jv[1];
    play_p.shadow = 0.35;
    play_p.tint_rgba = pal.accent_pill;
    play_p.icon = if playback.paused {
        IconId::Play
    } else {
        IconId::Pause
    };
    play_p.icon_scale = 0.42;
    panels.push(play_p);
    hits.push(HitRegion {
        id: WidgetId::PlayToggle,
        rect: play_r,
    });

    // Prev / Next item pure vector icon pills
    let prev_r = Rect::new(bar_rect.x + 20.0 * s, row2_y, 38.0 * s, btn_h);
    let next_r = Rect::new(play_r.x + play_r.w + 6.0 * s, row2_y, 38.0 * s, btn_h);
    for (wid, icon, r) in [
        (WidgetId::PrevTrack, IconId::PrevTrack, prev_r),
        (WidgetId::NextTrack, IconId::NextTrack, next_r),
    ] {
        let jv = anim.jelly_vel(wid);
        let fv = anim.flash_val(wid);
        let mut p = GlassPanel::capsule(anim.magnet_rect(wid, r), btn_h * 0.5);
        p.layer = UiLayer::Overlay;
        p.z_order = 3;
        p.opacity = alpha;
        p.hover = anim.hover_val(wid);
        p.press = anim.press_val(wid);
        p.glow = fv * 0.85;
        p.vel_x = jv[0];
        p.vel_y = jv[1];
        p.shadow = 0.25;
        p.tint_rgba = pal.button;
        p.icon = icon;
        p.icon_scale = 0.42;
        panels.push(p);
        hits.push(HitRegion { id: wid, rect: r });
    }

    // Volume mute button + Liquid volume slider
    let mute_r = Rect::new(next_r.x + next_r.w + 10.0 * s, row2_y, 36.0 * s, btn_h);
    let mute_jv = anim.jelly_vel(WidgetId::MuteToggle);
    let mute_fv = anim.flash_val(WidgetId::MuteToggle);
    let mut mute_p = GlassPanel::capsule(anim.magnet_rect(WidgetId::MuteToggle, mute_r), btn_h * 0.5);
    mute_p.layer = UiLayer::Overlay;
    mute_p.z_order = 3;
    mute_p.opacity = alpha;
    mute_p.hover = anim.hover_val(WidgetId::MuteToggle);
    mute_p.press = anim.press_val(WidgetId::MuteToggle);
    mute_p.glow = mute_fv * 0.85;
    mute_p.vel_x = mute_jv[0];
    mute_p.vel_y = mute_jv[1];
    mute_p.shadow = 0.25;
    mute_p.tint_rgba = pal.button;
    mute_p.icon = if playback.muted || playback.volume <= 0.5 {
        IconId::Mute
    } else {
        IconId::Volume
    };
    panels.push(mute_p);
    hits.push(HitRegion {
        id: WidgetId::MuteToggle,
        rect: mute_r,
    });

    let vol_hv = anim.hover_val(WidgetId::VolumeBar);
    let vol_h = (7.0 + vol_hv * 3.0) * s;
    let vol_rect = Rect::new(
        mute_r.x + mute_r.w + 8.0 * s,
        row2_y + (btn_h - vol_h) * 0.5,
        88.0 * s,
        vol_h,
    );
    let mut vol_p = GlassPanel::capsule(vol_rect, vol_h * 0.5);
    vol_p.layer = UiLayer::Overlay;
    vol_p.z_order = 3;
    vol_p.opacity = alpha;
    vol_p.shadow = 0.1;
    vol_p.tint_rgba = pal.slider_track;
    let vol_fill = if playback.muted {
        0.0
    } else {
        (playback.volume / 100.0).clamp(0.0, 1.0) as f32
    };
    vol_p.progress_fill = Some(vol_fill);
    vol_p.liquid_knob = true;
    vol_p.vel_x = anim.vol_vel_x;
    panels.push(vol_p);
    hits.push(HitRegion {
        id: WidgetId::VolumeBar,
        rect: Rect::new(vol_rect.x, row2_y, vol_rect.w, btn_h),
    });

    // Right-aligned pills: Fullscreen, Subtitle, Audio Track, Speed
    let mut rx = bar_rect.x + bar_w - 20.0 * s;

    // Fullscreen icon button
    rx -= 38.0 * s;
    let fs_r = Rect::new(rx, row2_y, 38.0 * s, btn_h);
    let fs_jv = anim.jelly_vel(WidgetId::FullscreenToggle);
    let fs_fv = anim.flash_val(WidgetId::FullscreenToggle);
    let mut fs_p = GlassPanel::capsule(anim.magnet_rect(WidgetId::FullscreenToggle, fs_r), btn_h * 0.5);
    fs_p.layer = UiLayer::Overlay;
    fs_p.z_order = 3;
    fs_p.opacity = alpha;
    fs_p.hover = anim.hover_val(WidgetId::FullscreenToggle);
    fs_p.press = anim.press_val(WidgetId::FullscreenToggle);
    fs_p.glow = fs_fv * 0.85;
    fs_p.vel_x = fs_jv[0];
    fs_p.vel_y = fs_jv[1];
    fs_p.shadow = 0.25;
    fs_p.tint_rgba = pal.button;
    fs_p.icon = IconId::Fullscreen;
    panels.push(fs_p);
    hits.push(HitRegion {
        id: WidgetId::FullscreenToggle,
        rect: fs_r,
    });

    // Pure vector SDF icon buttons: Subtitle | Audio Track (pure audio hides them)
    if !is_audio_only {
        for (wid, icon) in [
            (WidgetId::SubTrackCycle, IconId::Subtitle),
            (WidgetId::AudioTrackCycle, IconId::AudioTrack),
        ] {
            let pw = 38.0 * s;
            rx -= pw + 8.0 * s;
            if rx < vol_rect.x + vol_rect.w + 10.0 * s {
                break;
            }
            let pr = Rect::new(rx, row2_y, pw, btn_h);
            let jv = anim.jelly_vel(wid);
            let fv = anim.flash_val(wid);
            let mut p = GlassPanel::capsule(anim.magnet_rect(wid, pr), btn_h * 0.5);
            p.layer = UiLayer::Overlay;
            p.z_order = 3;
            p.opacity = alpha;
            p.hover = anim.hover_val(wid);
            p.press = anim.press_val(wid);
            p.glow = fv * 0.85;
            p.vel_x = jv[0];
            p.vel_y = jv[1];
            p.shadow = 0.25;
            p.tint_rgba = pal.button;
            p.icon = icon;
            p.icon_scale = 0.44;
            panels.push(p);
            hits.push(HitRegion { id: wid, rect: pr });
        }
    }

    // Speed pill
    let speed_w = 56.0 * s;
    rx -= speed_w + 8.0 * s;
    if rx >= vol_rect.x + vol_rect.w + 10.0 * s {
        let pr = Rect::new(rx, row2_y, speed_w, btn_h);
        let m_pr = anim.magnet_rect(WidgetId::SpeedCycle, pr);
        let jv = anim.jelly_vel(WidgetId::SpeedCycle);
        let fv = anim.flash_val(WidgetId::SpeedCycle);
        let mut p = GlassPanel::capsule(m_pr, btn_h * 0.5);
        p.layer = UiLayer::Overlay;
        p.z_order = 3;
        p.opacity = alpha;
        p.hover = anim.hover_val(WidgetId::SpeedCycle);
        p.press = anim.press_val(WidgetId::SpeedCycle);
        p.glow = fv * 0.85;
        p.vel_x = jv[0];
        p.vel_y = jv[1];
        p.shadow = 0.25;
        p.tint_rgba = pal.button;
        panels.push(p);

        let speed_lbl = format!("{:.2}x", playback.speed)
            .replace(".00x", ".0x")
            .replace(".50x", ".5x");
        let tp_speed = anim.elem_text_rgb(LumaElem::SpeedPill, m_pr, pal.text_primary, false, is_video_playing);
        labels.push(TextLabel {
            layer: UiLayer::Overlay,
            text: speed_lbl,
            x: m_pr.x,
            y: m_pr.y + 8.0 * s,
            max_w: m_pr.w,
            max_h: m_pr.h,
            font_size: 12.5 * s,
            line_height: 18.0 * s,
            color: [tp_speed[0], tp_speed[1], tp_speed[2], (250.0 * alpha) as u8],
            bold: true,
            centered: true,
            clip_bounds: None,
        });
        hits.push(HitRegion {
            id: WidgetId::SpeedCycle,
            rect: pr,
        });
    }
}

pub(super) fn build_drawer_backdrop(
    win_w: f32,
    win_h: f32,
    drawer_t: f32,
    anim: &UiAnimator,
    panels: &mut Vec<GlassPanel>,
    hits: &mut Vec<HitRegion>,
) {
    let alpha = drawer_t.clamp(0.0, 1.0);
    let pal = theme_palette(anim.theme, anim.color_scheme);
    let full_rect = Rect::new(0.0, 0.0, win_w, win_h);
    let mut backdrop = GlassPanel::capsule(full_rect, 0.0);
    backdrop.layer = UiLayer::Overlay;
    backdrop.opacity = alpha * 0.94;
    backdrop.ior_strength = 0.0;
    backdrop.blur_mix = 0.94;
    backdrop.shadow = 0.0;
    backdrop.tint_rgba = if pal.is_light {
        [0.92, 0.94, 0.98, 0.36]
    } else {
        [0.02, 0.03, 0.06, 0.52]
    };
    panels.push(backdrop);
    hits.push(HitRegion {
        id: WidgetId::DrawerBackdrop,
        rect: full_rect,
    });
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build_playlist_drawer(
    win_w: f32,
    win_h: f32,
    s: f32,
    drawer_t: f32,
    anim: &mut UiAnimator,
    items: &[MediaItem],
    active_play_idx: Option<usize>,
    panels: &mut Vec<GlassPanel>,
    labels: &mut Vec<TextLabel>,
    hits: &mut Vec<HitRegion>,
) {
    let dw = (300.0 * s).min(win_w * 0.45);
    let dh = (win_h - 196.0 * s).max(180.0 * s);
    let dx = win_w - (dw + 18.0 * s) * drawer_t + 16.0 * s * (1.0 - drawer_t.min(1.0));
    let dy = 76.0 * s;
    let drect = Rect::new(dx, dy, dw, dh);
    let alpha = drawer_t.clamp(0.0, 1.0);

    let pal = theme_palette(anim.theme, anim.color_scheme);
    let mut dp = GlassPanel::capsule(drect, 28.0 * s);
    dp.layer = UiLayer::Overlay;
    dp.z_order = 4;
    dp.opacity = alpha;
    dp.blur_mix = 0.78;
    dp.ior_strength = 1.12;
    dp.tint_rgba = pal.surface;
    panels.push(dp);

    labels.push(TextLabel {
        layer: UiLayer::Overlay,
        text: if crate::i18n::is_en() {
            format!("Playlist ({})", items.len())
        } else {
            format!("播放队列 ({})", items.len())
        },
        x: drect.x + 20.0 * s,
        y: drect.y + 16.0 * s,
        max_w: dw - 40.0 * s,
        max_h: 24.0 * s,
        font_size: 14.5 * s,
        line_height: 20.0 * s,
        color: [pal.text_primary[0], pal.text_primary[1], pal.text_primary[2], (255.0 * alpha) as u8],
        bold: true,
        centered: false,
        clip_bounds: None,
    });

    let item_h = 44.0 * s;
    let gap = 6.0 * s;
    let list_top = drect.y + 48.0 * s;
    let list_bottom = drect.y + dh - 12.0 * s;
    let visible_h = (list_bottom - list_top).max(item_h);
    let total_h = if items.is_empty() {
        0.0
    } else {
        (items.len() as f32) * (item_h + gap) - gap
    };
    anim.drawer_max_scroll = (total_h - visible_h).max(0.0);
    let scroll_y = anim.drawer_scroll.value.clamp(0.0, anim.drawer_max_scroll);

    for (idx, item) in items.iter().enumerate() {
        let iy = list_top - scroll_y + (idx as f32) * (item_h + gap);
        if iy + item_h < list_top || iy > list_bottom {
            continue;
        }
        let edge_fade = ((iy + item_h - list_top) / (18.0 * s))
            .min((list_bottom - iy) / (18.0 * s))
            .clamp(0.0, 1.0);
        let row_a = alpha * edge_fade;
        if row_a <= 0.02 {
            continue;
        }
        let ir = Rect::new(drect.x + 12.0 * s, iy, dw - 24.0 * s, item_h);
        let wid = WidgetId::DrawerItem(idx);
        let is_playing = active_play_idx == Some(idx);

        let mut ip = GlassPanel::capsule(ir, item_h * 0.5);
        ip.layer = UiLayer::Overlay;
        ip.z_order = 5;
        ip.opacity = row_a;
        ip.hover = anim.hover_val(wid);
        ip.press = anim.press_val(wid);
        ip.shadow = 0.15;
        ip.glow = if is_playing { pal.accent_glow } else { 0.0 };
        ip.tint_rgba = if is_playing {
            pal.accent_pill
        } else {
            pal.button
        };
        panels.push(ip);

        // Active playing badge icon on left of playing row
        let text_pad_left = if is_playing {
            let dot_sz = 20.0 * s;
            let mut play_badge = GlassPanel::capsule(
                Rect::new(ir.x + 10.0 * s, ir.y + (item_h - dot_sz) * 0.5, dot_sz, dot_sz),
                dot_sz * 0.5,
            );
            play_badge.layer = UiLayer::Overlay;
            play_badge.z_order = 6;
            play_badge.opacity = row_a;
            play_badge.shadow = 0.0;
            play_badge.tint_rgba = pal.accent_pill;
            play_badge.icon = IconId::Play;
            play_badge.icon_scale = 0.44;
            panels.push(play_badge);
            36.0 * s
        } else {
            14.0 * s
        };

        let clip = Some([
            (ir.x + 8.0 * s) as i32,
            list_top as i32,
            (ir.x + ir.w - 8.0 * s) as i32,
            list_bottom as i32,
        ]);
        labels.push(TextLabel {
            layer: UiLayer::Overlay,
            text: truncate_middle_for_width(&item.title, ir.w - text_pad_left - 14.0 * s, 12.5 * s),
            x: ir.x + text_pad_left,
            y: ir.y + 12.0 * s,
            max_w: ir.w - text_pad_left - 14.0 * s,
            max_h: 22.0 * s,
            font_size: 12.5 * s,
            line_height: 18.0 * s,
            color: [pal.text_primary[0], pal.text_primary[1], pal.text_primary[2], (250.0 * row_a) as u8],
            bold: is_playing,
            centered: false,
            clip_bounds: clip,
        });

        let hit_top = ir.y.max(list_top);
        let hit_bot = (ir.y + ir.h).min(list_bottom);
        if hit_bot > hit_top + 2.0 {
            hits.push(HitRegion {
                id: wid,
                rect: Rect::new(ir.x, hit_top, ir.w, hit_bot - hit_top),
            });
        }
    }
}

