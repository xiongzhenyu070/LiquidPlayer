use super::hit_test::{fmt_time, truncate_middle_for_width, HitRegion, WidgetId};
use super::palette::theme_palette;
use super::UiAnimator;
use crate::library::{MediaItem, MediaKind};
use liquid_glass::{GlassPanel, IconId, Rect, TextLabel, UiLayer};
use std::process::Command;

#[derive(Debug, Clone)]
pub struct MediaFileDetails {
    pub title: String,
    pub full_path: String,
    pub kind_label: String,
    pub file_size_str: String,
    pub duration_str: String,
    pub resolution_str: String,
    pub video_codec_str: String,
    pub fps_str: String,
    pub audio_str: String,
    pub bitrate_str: String,
}

fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.2} MB", b / MB)
    } else if b >= KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

fn parse_fps(raw: &str) -> Option<f64> {
    if let Some((num, den)) = raw.split_once('/') {
        let n = num.trim().parse::<f64>().ok()?;
        let d = den.trim().parse::<f64>().ok()?;
        if d > 0.0 && n > 0.0 {
            return Some(n / d);
        }
        None
    } else {
        raw.trim().parse::<f64>().ok().filter(|&v| v > 0.0)
    }
}

/// Queries file metadata + optional `ffprobe` stream details without flashing a console window.
pub fn probe_media_details(item: &MediaItem) -> MediaFileDetails {
    let file_size_str = std::fs::metadata(&item.path)
        .map(|m| format_bytes(m.len()))
        .unwrap_or_else(|_| crate::i18n::tr("未知", "Unknown").to_string());

    let mut details = MediaFileDetails {
        title: item.title.clone(),
        full_path: item.path.display().to_string(),
        kind_label: match item.kind {
            MediaKind::Audio => crate::i18n::tr("音频文件", "Audio File").to_string(),
            MediaKind::Video => crate::i18n::tr("视频文件", "Video File").to_string(),
        },
        file_size_str,
        duration_str: if item.duration_sec > 0.5 {
            fmt_time(item.duration_sec)
        } else {
            crate::i18n::tr("未知", "Unknown").to_string()
        },
        resolution_str: if item.kind == MediaKind::Audio {
            crate::i18n::tr("纯音频", "Audio Only").to_string()
        } else {
            crate::i18n::tr("未知", "Unknown").to_string()
        },
        video_codec_str: item
            .path
            .extension()
            .map(|e| e.to_string_lossy().to_uppercase())
            .unwrap_or_else(|| crate::i18n::tr("未知", "Unknown").to_string()),
        fps_str: "-".to_string(),
        audio_str: "-".to_string(),
        bitrate_str: "-".to_string(),
    };

    let mut cmd = Command::new("ffprobe");
    cmd.args([
        "-v",
        "quiet",
        "-print_format",
        "json",
        "-show_format",
        "-show_streams",
    ])
    .arg(&item.path);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }

    if let Ok(output) = cmd.output() {
        if output.status.success() {
            if let Ok(json) = serde_json::from_slice::<serde_json::Value>(&output.stdout) {
                if let Some(fmt) = json.get("format") {
                    if let Some(dur) = fmt
                        .get("duration")
                        .and_then(|v| v.as_str())
                        .and_then(|s| s.parse::<f64>().ok())
                    {
                        if dur > 0.1 {
                            details.duration_str = fmt_time(dur);
                        }
                    }
                    if let Some(br) = fmt
                        .get("bit_rate")
                        .and_then(|v| v.as_str())
                        .and_then(|s| s.parse::<u64>().ok())
                    {
                        details.bitrate_str = if br >= 1_000_000 {
                            format!("{:.2} Mbps", br as f64 / 1_000_000.0)
                        } else {
                            format!("{} kbps", br / 1000)
                        };
                    }
                }

                if let Some(streams) = json.get("streams").and_then(|s| s.as_array()) {
                    let mut got_video = false;
                    let mut got_audio = false;
                    for st in streams {
                        let codec_type = st.get("codec_type").and_then(|v| v.as_str()).unwrap_or("");
                        if codec_type == "video" && !got_video {
                            got_video = true;
                            let w = st.get("width").and_then(|v| v.as_u64()).unwrap_or(0);
                            let h = st.get("height").and_then(|v| v.as_u64()).unwrap_or(0);
                            if w > 0 && h > 0 {
                                details.resolution_str = format!("{w} × {h}");
                            }
                            if let Some(codec) = st.get("codec_name").and_then(|v| v.as_str()) {
                                let pix = st.get("pix_fmt").and_then(|v| v.as_str()).unwrap_or("");
                                details.video_codec_str = if pix.is_empty() {
                                    codec.to_uppercase()
                                } else {
                                    format!("{} ({pix})", codec.to_uppercase())
                                };
                            }
                            if let Some(fps_raw) = st
                                .get("avg_frame_rate")
                                .or_else(|| st.get("r_frame_rate"))
                                .and_then(|v| v.as_str())
                            {
                                if let Some(fps) = parse_fps(fps_raw) {
                                    details.fps_str = format!("{fps:.2} fps")
                                        .replace(".00 fps", " fps");
                                }
                            }
                        } else if codec_type == "audio" && !got_audio {
                            got_audio = true;
                            let codec = st
                                .get("codec_name")
                                .and_then(|v| v.as_str())
                                .unwrap_or("unknown")
                                .to_uppercase();
                            let ch = st.get("channels").and_then(|v| v.as_u64()).unwrap_or(0);
                            let sr = st
                                .get("sample_rate")
                                .and_then(|v| v.as_str())
                                .and_then(|s| s.parse::<u32>().ok())
                                .unwrap_or(0);
                            let mut parts = vec![codec];
                            if ch > 0 {
                                parts.push(format!("{ch}ch"));
                            }
                            if sr > 0 {
                                parts.push(format!("{:.1} kHz", sr as f32 / 1000.0).replace(".0 kHz", " kHz"));
                            }
                            details.audio_str = parts.join(" · ");
                        }
                    }
                }
            }
        }
    }

    details
}

pub(super) fn build_context_menu(
    win_w: f32,
    win_h: f32,
    s: f32,
    menu_t: f32,
    anim: &UiAnimator,
    item_is_audio: bool,
    panels: &mut Vec<GlassPanel>,
    labels: &mut Vec<TextLabel>,
    hits: &mut Vec<HitRegion>,
) {
    let alpha = menu_t.clamp(0.0, 1.0);
    let pal = theme_palette(anim.theme, anim.color_scheme);
    let tp = pal.text_primary;

    // Invisible fullscreen dismiss layer
    hits.push(HitRegion {
        id: WidgetId::ContextMenuBackdrop,
        rect: Rect::new(0.0, 0.0, win_w, win_h),
    });

    let base_w = 212.0 * s;
    let base_h = 92.0 * s;
    let scale = 0.90 + 0.10 * menu_t;
    let w = base_w * scale;
    let h = base_h * scale;
    let pad = 12.0 * s;
    let x = anim.ctx_menu_pos[0].clamp(pad, (win_w - w - pad).max(pad));
    let y = anim.ctx_menu_pos[1].clamp(pad, (win_h - h - pad).max(pad));
    let menu_r = Rect::new(x, y, w, h);

    let mut card = GlassPanel::capsule(menu_r, 20.0 * s);
    card.layer = UiLayer::Overlay;
    card.z_order = 4;
    card.opacity = alpha;
    card.blur_mix = 0.72;
    card.ior_strength = 1.18;
    card.shadow = 0.90;
    card.tint_rgba = if pal.is_light {
        [0.96, 0.98, 1.0, 0.62]
    } else {
        [0.08, 0.10, 0.16, 0.56]
    };
    panels.push(card);

    let row_h = 36.0 * s;
    let row_gap = 4.0 * s;
    let row_x = menu_r.x + 8.0 * s;
    let row_w = (menu_r.w - 16.0 * s).max(40.0 * s);
    let start_y = menu_r.y + 8.0 * s;

    let details_lbl = if item_is_audio {
        crate::i18n::tr("查看音频详细信息", "Audio Details")
    } else {
        crate::i18n::tr("查看视频详细信息", "Video Details")
    };

    for (i, (wid, text)) in [
        (WidgetId::ContextMenuRevealExplorer, crate::i18n::tr("在文件资源管理器中打开", "Reveal in Explorer")),
        (WidgetId::ContextMenuShowDetails, details_lbl),
    ]
    .into_iter()
    .enumerate()
    {
        let ry = start_y + (i as f32) * (row_h + row_gap);
        let r = Rect::new(row_x, ry, row_w, row_h);
        let hv = anim.hover_val(wid);
        let pv = anim.press_val(wid);
        let jv = anim.jelly_vel(wid);
        let fv = anim.flash_val(wid);
        let mr = anim.magnet_rect(wid, r);

        let mut btn = GlassPanel::capsule(mr, row_h * 0.5);
        btn.layer = UiLayer::Overlay;
        btn.z_order = 5;
        btn.opacity = alpha;
        btn.hover = hv;
        btn.press = pv;
        btn.glow = fv * 0.85;
        btn.vel_x = jv[0];
        btn.vel_y = jv[1];
        btn.shadow = 0.18 * hv;
        btn.tint_rgba = if hv > 0.05 {
            pal.accent_pill
        } else {
            pal.button
        };
        panels.push(btn);

        labels.push(TextLabel {
            layer: UiLayer::Overlay,
            text: text.to_string(),
            x: mr.x + 12.0 * s,
            y: mr.y + 9.0 * s,
            max_w: mr.w - 24.0 * s,
            max_h: 20.0 * s,
            font_size: 12.5 * s,
            line_height: 18.0 * s,
            color: if hv > 0.45 {
                [pal.text_on_accent[0], pal.text_on_accent[1], pal.text_on_accent[2], (255.0 * alpha) as u8]
            } else {
                [tp[0], tp[1], tp[2], (250.0 * alpha) as u8]
            },
            bold: hv > 0.45,
            centered: false,
            clip_bounds: None,
        });
        hits.push(HitRegion { id: wid, rect: r });
    }
}

pub(super) fn build_media_info_backdrop(
    win_w: f32,
    win_h: f32,
    t: f32,
    anim: &UiAnimator,
    panels: &mut Vec<GlassPanel>,
    hits: &mut Vec<HitRegion>,
) {
    let alpha = t.clamp(0.0, 1.0);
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
        id: WidgetId::MediaInfoBackdrop,
        rect: full_rect,
    });
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build_media_info_modal(
    win_w: f32,
    win_h: f32,
    s: f32,
    t: f32,
    anim: &UiAnimator,
    details: &MediaFileDetails,
    panels: &mut Vec<GlassPanel>,
    labels: &mut Vec<TextLabel>,
    hits: &mut Vec<HitRegion>,
) {
    let alpha = t.clamp(0.0, 1.0);
    let pal = theme_palette(anim.theme, anim.color_scheme);
    let tp = pal.text_primary;
    let ts = pal.text_secondary;

    let base_w = (520.0 * s).min(win_w - 44.0 * s);
    let base_h = (420.0 * s).min(win_h - 68.0 * s);
    let scale = 0.94 + 0.06 * t;
    let cw = base_w * scale;
    let ch = base_h * scale;
    let cx = (win_w - cw) * 0.5;
    let cy = (win_h - ch) * 0.5 + (1.0 - t) * 24.0 * s;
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
    hits.push(HitRegion {
        id: WidgetId::MediaInfoCardBody,
        rect: card_r,
    });

    let head_y = card_r.y + 18.0 * s;
    labels.push(TextLabel {
        layer: UiLayer::Overlay,
        text: crate::i18n::tr("媒体详细信息", "Media Details").to_string(),
        x: card_r.x + 24.0 * s,
        y: head_y + 4.0 * s,
        max_w: 200.0 * s,
        max_h: 26.0 * s,
        font_size: 16.5 * s,
        line_height: 22.0 * s,
        color: [tp[0], tp[1], tp[2], (255.0 * alpha) as u8],
        bold: true,
        centered: false,
        clip_bounds: None,
    });

    let close_sz = 30.0 * s;
    let close_r = Rect::new(card_r.x + cw - close_sz - 20.0 * s, head_y + 1.0 * s, close_sz, close_sz);
    let mut close_btn = GlassPanel::capsule(close_r, close_sz * 0.5);
    close_btn.layer = UiLayer::Overlay;
    close_btn.z_order = 5;
    close_btn.opacity = alpha;
    close_btn.hover = anim.hover_val(WidgetId::MediaInfoClose);
    close_btn.press = anim.press_val(WidgetId::MediaInfoClose);
    close_btn.shadow = 0.25;
    close_btn.icon = IconId::Close;
    close_btn.icon_scale = 0.38;
    close_btn.tint_rgba = pal.button;
    panels.push(close_btn);
    hits.push(HitRegion {
        id: WidgetId::MediaInfoClose,
        rect: close_r,
    });

    let rows: [(&str, &str); 9] = [
        (crate::i18n::tr("名称", "Name"), details.title.as_str()),
        (crate::i18n::tr("类型", "Type"), details.kind_label.as_str()),
        (crate::i18n::tr("大小", "Size"), details.file_size_str.as_str()),
        (crate::i18n::tr("时长", "Duration"), details.duration_str.as_str()),
        (crate::i18n::tr("分辨率", "Resolution"), details.resolution_str.as_str()),
        (crate::i18n::tr("视频编码", "Codec"), details.video_codec_str.as_str()),
        (crate::i18n::tr("帧率", "Frame Rate"), details.fps_str.as_str()),
        (crate::i18n::tr("音频", "Audio"), details.audio_str.as_str()),
        (crate::i18n::tr("路径", "Path"), details.full_path.as_str()),
    ];

    let body_x = card_r.x + 22.0 * s;
    let body_w = cw - 44.0 * s;
    let key_w = 82.0 * s;
    let val_w = (body_w - key_w - 28.0 * s).max(100.0 * s);
    let row_h = 31.0 * s;
    let row_gap = 6.0 * s;
    let mut y = head_y + 48.0 * s;
    let bottom = card_r.y + ch - 16.0 * s;

    for (k, v) in rows {
        if y + row_h > bottom {
            break;
        }
        let mut rp = GlassPanel::capsule(Rect::new(body_x, y, body_w, row_h), 12.0 * s);
        rp.layer = UiLayer::Overlay;
        rp.z_order = 5;
        rp.opacity = alpha * 0.92;
        rp.blur_mix = 0.45;
        rp.shadow = 0.12;
        rp.tint_rgba = if pal.is_light {
            [0.98, 0.99, 1.0, 0.48]
        } else {
            [0.11, 0.14, 0.21, 0.34]
        };
        panels.push(rp);

        labels.push(TextLabel {
            layer: UiLayer::Overlay,
            text: k.to_string(),
            x: body_x + 14.0 * s,
            y: y + 7.0 * s,
            max_w: key_w,
            max_h: 18.0 * s,
            font_size: 12.0 * s,
            line_height: 17.0 * s,
            color: [ts[0], ts[1], ts[2], (235.0 * alpha) as u8],
            bold: true,
            centered: false,
            clip_bounds: None,
        });
        let display_val = truncate_middle_for_width(v, val_w, 12.0 * s);
        labels.push(TextLabel {
            layer: UiLayer::Overlay,
            text: display_val,
            x: body_x + 14.0 * s + key_w,
            y: y + 7.0 * s,
            max_w: val_w,
            max_h: 18.0 * s,
            font_size: 12.0 * s,
            line_height: 17.0 * s,
            color: [tp[0], tp[1], tp[2], (250.0 * alpha) as u8],
            bold: false,
            centered: false,
            clip_bounds: None,
        });
        y += row_h + row_gap;
    }

    // Show bitrate footnote if known
    if details.bitrate_str != "-" && y + 18.0 * s <= bottom + 4.0 * s {
        labels.push(TextLabel {
            layer: UiLayer::Overlay,
            text: if crate::i18n::is_en() {
                format!("Bitrate: {}", details.bitrate_str)
            } else {
                format!("总码率：{}", details.bitrate_str)
            },
            x: body_x + 8.0 * s,
            y: y + 2.0 * s,
            max_w: body_w - 16.0 * s,
            max_h: 16.0 * s,
            font_size: 10.5 * s,
            line_height: 15.0 * s,
            color: [ts[0], ts[1], ts[2], (210.0 * alpha) as u8],
            bold: false,
            centered: false,
            clip_bounds: None,
        });
    }
}
