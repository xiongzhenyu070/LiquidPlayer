use super::{LiquidPlayerApp, ThemeSweepAnim};
use crate::library::{
    is_media_file, is_subtitle_file, MediaKind, AUDIO_EXTENSIONS, SUBTITLE_EXTENSIONS,
    VIDEO_EXTENSIONS,
};
use crate::ui::{fmt_time, AppPage, WidgetId};
use crate::UserEvent;
use liquid_glass::{ColorScheme, GlassTheme, SweepKind};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Instant;
use winit::window::Fullscreen;

impl LiquidPlayerApp {
    pub(super) fn begin_preview_fade_out(&mut self, now: Instant) {
        if self.preview.active_idx.is_some() && !self.preview.fading_out {
            self.preview.fading_out = true;
            self.preview.fade_out_started = Some(now);
            let cur = if self.preview.last_applied_vol >= 0.0 {
                self.preview.last_applied_vol
            } else {
                self.preview
                    .saved_user_volume
                    .unwrap_or(self.config.saved_volume)
            };
            self.preview.fade_out_from_vol = cur.clamp(0.0, 100.0);
        }
    }

    pub(super) fn stop_preview(&mut self) {
        let restore_vol = self.preview.saved_user_volume.take();
        self.preview.fading_out = false;
        self.preview.fade_out_started = None;
        self.preview.fade_out_from_vol = 0.0;
        self.preview.last_applied_vol = -1.0;
        if self.preview.active_idx.take().is_some() {
            self.preview.started_at = None;
            self.preview.has_video_frame = false;
            self.anim.vinyl_spin_vel.set_target(0.0);
            if self.anim.page == AppPage::Home {
                if let Some(ref mpv) = self.mpv {
                    mpv.stop_to_home();
                }
                if let Some(ref mut renderer) = self.renderer {
                    renderer.clear_zero_copy_ring();
                }
                self.zero_copy_dims = (0, 0);
                self.reset_video_ring_state();
            }
        }
        if let (Some(vol), Some(ref mpv)) = (restore_vol, &self.mpv) {
            mpv.set_volume(vol.clamp(0.0, 100.0));
        }
        if false {
            if false {
            }
        }
    }


    pub(super) fn play_library_index(&mut self, idx: usize) {
        if idx >= self.library.items.len() {
            return;
        }
        self.stop_preview();
        self.reset_video_ring_state();
        self.preview.candidate_idx = None;
        self.preview.finished_idx = None;
        self.demo_preview_pin = None;
        let item = self.library.items[idx].clone();
        self.active_play_idx = Some(idx);
        self.eof_handled = false;
        self.anim.select_carousel(idx, self.library.items.len());
        self.anim.page = AppPage::Playing;
        // LP_HIDE_CHROME=1: diagnostics switch to benchmark pure-video (no glass overlay) throughput.
        let hide_chrome = std::env::var_os("LP_HIDE_CHROME").is_some();
        self.anim
            .chrome_reveal
            .set_target(if hide_chrome { 0.0 } else { 1.0 });
        self.last_input_instant = Instant::now();
        self.live_video_colors = Some((item.primary_rgb, item.secondary_rgb));
        self.anim.audio_cover_morph.value = 0.0;
        self.anim.audio_cover_morph.set_target(1.0);
        if item.kind == MediaKind::Audio {
            if let Some(ref mut renderer) = self.renderer {
                renderer.clear_zero_copy_ring();
            }
            self.zero_copy_dims = (0, 0);
            self.anim.vinyl_spin_vel.set_target(0.85);
        } else {
            self.anim.vinyl_spin_vel.set_target(0.0);
        }

        if let Some(ref mpv) = self.mpv {
            let resume = if self.config.resume_playback && item.resume_sec > 2.0 {
                Some(item.resume_sec)
            } else {
                None
            };
            if let Err(e) = mpv.load_file(&item.path, resume) {
                log::error!("Failed to play {}: {e}", item.path.display());
                self.anim.show_toast(crate::i18n::tr("无法打开该媒体文件", "Failed to open media file"));
            } else if let Some(sec) = resume {
                self.anim.show_toast(if crate::i18n::is_en() {
                    format!("Resumed from {}", fmt_time(sec))
                } else {
                    format!("已从 {} 续播", fmt_time(sec))
                });
            }
        }
        if let Some(ref w) = self.window {
            w.set_title(&format!("{} — LiquidPlayer", item.title));
            crate::window_fx::apply_window_rounding(w, 16.0);
            w.request_redraw();
        }
    }

    pub(super) fn open_files_and_play(&mut self, files: &[PathBuf]) {
        crate::boot::mark("playback.open_files_enter");
        let _bt=std::time::Instant::now();
        self.stop_preview();
        let mut first_media_idx: Option<usize> = None;
        let mut pending_subs: Vec<PathBuf> = Vec::new();
        for path in files {
            if !path.exists() {
                continue;
            }
            if is_subtitle_file(path) {
                pending_subs.push(path.clone());
            } else if is_media_file(path) {
                let idx = self.library.add_or_touch_path(path);
                if first_media_idx.is_none() {
                    first_media_idx = Some(idx);
                }
            }
        }
        crate::boot::span("playback.library_add_or_touch",_bt); let _bt=std::time::Instant::now();
        if let Some(idx) = first_media_idx {
            self.play_library_index(idx);
        }
        crate::boot::span("playback.play_library_index_call",_bt);
        if !pending_subs.is_empty() {
            if let Some(ref mpv) = self.mpv {
                for sub in &pending_subs {
                    let _ = mpv.add_external_subtitle(sub);
                }
                self.anim.show_toast(crate::i18n::tr("已挂载外挂字幕", "Subtitle loaded"));
            }
        }
    }

    pub(super) fn open_file_and_play(&mut self, path: &Path) {
        self.open_files_and_play(&[path.to_path_buf()]);
    }

    pub(super) fn trigger_open_file_dialog(&mut self) {
        if self
            .dialog_open
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return;
        }
        let proxy = self.event_proxy.clone();
        let flag = Arc::clone(&self.dialog_open);
        let _ = std::thread::Builder::new()
            .name("file-dialog".into())
            .spawn(move || {
                let mut all_media: Vec<&str> = Vec::with_capacity(
                    VIDEO_EXTENSIONS.len() + AUDIO_EXTENSIONS.len(),
                );
                all_media.extend_from_slice(VIDEO_EXTENSIONS);
                all_media.extend_from_slice(AUDIO_EXTENSIONS);
                let picked = rfd::FileDialog::new()
                    .set_title(crate::i18n::tr("选择媒体或字幕文件", "Open Media or Subtitle"))
                    .add_filter(crate::i18n::tr("所有支持媒体", "All Media"), &all_media)
                    .add_filter(crate::i18n::tr("视频文件", "Video Files"), VIDEO_EXTENSIONS)
                    .add_filter(crate::i18n::tr("音频文件", "Audio Files"), AUDIO_EXTENSIONS)
                    .add_filter(crate::i18n::tr("外挂字幕", "Subtitles"), SUBTITLE_EXTENSIONS)
                    .pick_files();
                flag.store(false, Ordering::SeqCst);
                if let Some(files) = picked {
                    if !files.is_empty() {
                        let _ = proxy.send_event(UserEvent::FilesPicked(files));
                    }
                }
            });
    }

    pub(super) fn trigger_open_folder_dialog(&mut self) {
        if self
            .dialog_open
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return;
        }
        let proxy = self.event_proxy.clone();
        let flag = Arc::clone(&self.dialog_open);
        let _ = std::thread::Builder::new()
            .name("folder-dialog".into())
            .spawn(move || {
                let picked = rfd::FileDialog::new()
                    .set_title(crate::i18n::tr("导入视频文件夹", "Import Media Folder"))
                    .pick_folder();
                flag.store(false, Ordering::SeqCst);
                if let Some(folder) = picked {
                    let _ = proxy.send_event(UserEvent::FolderPicked(folder));
                }
            });
    }

    pub(super) fn toggle_fullscreen(&mut self) {
        let Some(ref win) = self.window else {
            return;
        };
        if win.fullscreen().is_some() {
            win.set_fullscreen(None);
            self.anim.chrome_reveal.set_target(1.0);
            win.set_cursor_visible(true);
        } else {
            win.set_fullscreen(Some(Fullscreen::Borderless(None)));
        }
        crate::window_fx::apply_window_rounding(win, 16.0);
        self.last_input_instant = Instant::now();
    }

    pub(super) fn widget_origin(&self, id: WidgetId) -> [f32; 2] {
        if let Some(ref ui) = self.last_ui {
            if let Some(hit) = ui.hits.iter().find(|h| h.id == id) {
                return [hit.rect.x + hit.rect.w * 0.5, hit.rect.y + hit.rect.h * 0.5];
            }
        }
        if let Some(ref w) = self.window {
            let sz = w.inner_size();
            return [(sz.width as f32) * 0.78, 38.0];
        }
        [920.0, 38.0]
    }

    pub(super) fn start_theme_sweep(&mut self, kind: SweepKind, wid: WidgetId) {
        let origin = self.widget_origin(wid);
        let (target_scheme, target_theme) = match kind {
            SweepKind::ColorScheme => {
                let next = match self.anim.color_scheme {
                    ColorScheme::Dark => ColorScheme::Light,
                    ColorScheme::Light => ColorScheme::Dark,
                };
                (Some(next), None)
            }
            SweepKind::GlassTheme => {
                let next = match self.anim.theme {
                    GlassTheme::LiquidNative => GlassTheme::Candy,
                    GlassTheme::Candy => GlassTheme::LiquidNative,
                };
                (None, Some(next))
            }
        };
        self.sweep_anim = Some(ThemeSweepAnim {
            start: Instant::now(),
            origin,
            kind,
            target_scheme,
            target_theme,
            captured_old: false,
            swapped: false,
        });
        if let Some(ref w) = self.window {
            w.request_redraw();
        }
    }

    pub(super) fn apply_scheme_toggle(&mut self, origin_wid: WidgetId) {
        if self.config.wave_transition {
            self.start_theme_sweep(SweepKind::ColorScheme, origin_wid);
        } else {
            let next = self.anim.toggle_color_scheme();
            self.config.set_scheme(next);
            self.config.save();
            if let Some(ref win) = self.window {
                crate::window_fx::apply_window_theme(win, next == ColorScheme::Dark);
            }
            self.anim.show_toast(match next {
                ColorScheme::Dark => crate::i18n::tr("已切换：黑夜模式", "Dark mode"),
                ColorScheme::Light => crate::i18n::tr("已切换：白天模式", "Light mode"),
            });
        }
    }

    pub(super) fn apply_theme_toggle(&mut self, origin_wid: WidgetId) {
        if self.config.wave_transition {
            self.start_theme_sweep(SweepKind::GlassTheme, origin_wid);
        } else {
            let next = self.anim.toggle_theme();
            self.config.set_glass_theme(next);
            self.config.save();
            self.anim.show_toast(match next {
                GlassTheme::LiquidNative => crate::i18n::tr("已切换：原生液态玻璃", "Theme: Native Glass"),
                GlassTheme::Candy => crate::i18n::tr("已切换：糖果液态主题", "Theme: Candy Glass"),
            });
        }
    }

    pub(super) fn persist_volume_if_needed(&mut self) {
        if self.config.remember_volume {
            if let Some(ref mpv) = self.mpv {
                self.config.saved_volume = mpv.state_snapshot().volume;
                self.config.save();
            }
        }
    }


    pub(super) fn play_adjacent(&mut self, delta: isize) {
        let count = self.library.items.len();
        if count == 0 {
            return;
        }
        let cur = self.active_play_idx.unwrap_or(self.anim.selected_idx) as isize;
        let next = cur + delta;
        if next >= 0 && (next as usize) < count {
            self.save_current_progress();
            self.play_library_index(next as usize);
        } else {
            self.anim.show_toast(if delta < 0 {
                crate::i18n::tr("已是第一部", "First item")
            } else {
                crate::i18n::tr("已是最后一部", "Last item")
            });
        }
    }


    pub(super) fn save_current_progress(&mut self) {
        if let (Some(idx), Some(ref mpv)) = (self.active_play_idx, &self.mpv) {
            if let Some(item) = self.library.items.get(idx) {
                let st = mpv.state_snapshot();
                let path = item.path.clone();
                if st.duration > 0.5 {
                    self.library.update_progress(&path, st.time_pos, st.duration);
                }
            }
        }
    }

    pub(super) fn wake_chrome_on_activity(&mut self) {
        self.last_input_instant = Instant::now();
        if self.anim.chrome_reveal.target < 0.99 {
            self.anim.chrome_reveal.set_target(1.0);
            self.anim.chrome_reveal.impulse(1.6);
        }
        if let Some(ref w) = self.window {
            w.set_cursor_visible(true);
        }
    }

}
