use super::{LiquidPlayerApp, MpvState, ThemeSweepAnim};
use crate::library::{
    is_media_file, is_subtitle_file, MediaKind, AUDIO_EXTENSIONS, SUBTITLE_EXTENSIONS,
    VIDEO_EXTENSIONS,
};
use crate::ui::{fmt_time, AppPage, WidgetId};
use crate::UserEvent;
use liquid_glass::{ColorScheme, GlassTheme, SweepKind};
use mpv_bridge::{MpvAvOptions, MpvEngine};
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
                self.has_live_video = false;
                if let (Some(ref gpu), Some(ref mut renderer)) =
                    (&self.gpu, &mut self.renderer)
                {
                    renderer.clear_live_video(gpu);
                }
                self.zero_copy_dims = (0, 0);
                self.reset_video_ring_state();
            }
        }
        if let (Some(vol), Some(ref mpv)) = (restore_vol, &self.mpv) {
            mpv.set_volume(vol.clamp(0.0, 100.0));
        }
    }


    /// Single return-Home path (TopBackHome button, Tab, Escape):
    /// clears every piece of playback state that could leave an
    /// acrylic ghost — active index, live-video flag/textures,
    /// preview candidate — and pins the title back to LiquidPlayer.
    /// The just-played item is marked preview-finished so Home does
    /// not instantly re-preview (and re-show) the same video.
    pub(super) fn go_home(&mut self) {
        self.cancel_pending_play();
        self.save_current_progress();
        let was_playing = self.active_play_idx.take();
        self.stop_preview();
        if let Some(ref mpv) = self.mpv {
            mpv.stop_to_home();
        }
        self.has_live_video = false;
        self.live_video_colors = None;
        self.preview.candidate_idx = None;
        self.preview.candidate_since = Instant::now();
        if was_playing.is_some() {
            self.preview.finished_idx = was_playing;
        }
        self.demo_preview_pin = None;
        if let (Some(ref gpu), Some(ref mut renderer)) = (&self.gpu, &mut self.renderer) {
            renderer.clear_live_video(gpu);
        }
        self.zero_copy_dims = (0, 0);
        self.reset_video_ring_state();
        self.anim.page = AppPage::Home;
        self.anim.chrome_reveal.set_target(1.0);
        if let Some(ref w) = self.window {
            if w.fullscreen().is_some() {
                w.set_fullscreen(None);
            }
            w.set_cursor_visible(true);
            w.set_title("LiquidPlayer");
            w.request_redraw();
        }
        log::info!(
            "go_home: active_play_idx=None has_live_video=false title=LiquidPlayer"
        );
    }

    pub(super) fn play_library_index(&mut self, idx: usize) {
        if idx >= self.library.items.len() {
            return;
        }
        self.stop_preview();
        self.has_live_video = false;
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

        if self.mpv.is_some() {
            self.load_item_now(&item);
        } else if self.mpv_state == MpvState::Failed {
            self.anim
                .show_toast(crate::i18n::tr("未找到 libmpv-2.dll", "libmpv-2.dll not found"));
        } else {
            // Engine still initializing: queue the play request. The page
            // already switched to Playing, so the first frame shows the real
            // glass UI plus the loading spinner; `on_mpv_ready` performs the
            // actual loadfile and playback starts seamlessly.
            self.pending_ops.play_idx = Some(idx);
            self.pending_ops.seek_ratio = None;
            self.pending_ops.seek_rel_sec = 0.0;
            self.pending_ops.audio_cycles = 0;
            self.pending_ops.sub_cycles = 0;
            crate::boot::mark("playback.play_queued_mpv_loading");
        }
        if let Some(ref w) = self.window {
            w.set_title(&format!("{} — LiquidPlayer", item.title));
            let _ = crate::window_fx::apply_window_rounding(w, 16.0);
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
            } else if self.mpv_state != MpvState::Failed {
                self.pending_ops.subtitles.extend(pending_subs);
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
        let _ = crate::window_fx::apply_window_rounding(win, 16.0);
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
            } else if let Some(vol) = self.pending_ops.volume {
                self.config.saved_volume = vol;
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


    // ---- Boot step 3: asynchronous libmpv initialization ----

    pub(super) fn mpv_loading(&self) -> bool {
        matches!(self.mpv_state, MpvState::NotStarted | MpvState::Loading)
    }

    /// Start libmpv initialization on a background thread. Called after the
    /// first frame is presented (or from the `about_to_wait` fallback).
    /// Idempotent; safe to call when the window is already closing.
    pub(super) fn spawn_mpv_init(&mut self) {
        if self.mpv_state != MpvState::NotStarted {
            return;
        }
        let Some(params) = self.mpv_spawn_params.take() else {
            return;
        };
        self.mpv_spawn_fallback_at = None;
        self.mpv_state = MpvState::Loading;
        crate::boot::mark("mpv_async.spawn");
        let proxy = self.event_proxy.clone();
        let wake_proxy = self.event_proxy.clone();
        let wake_cb: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            let _ = wake_proxy.send_event(UserEvent::VideoFrameReady);
        });
        let spawned = std::thread::Builder::new()
            .name("mpv-init".into())
            .spawn(move || {
                let result = MpvEngine::new_with_gpu(
                    params.vendor_id,
                    params.device_id,
                    params.zero_copy_capable,
                    params.av_opts,
                    Some(wake_cb),
                );
                // If the app closed while initializing, the event loop is
                // gone, `send_event` fails, and the engine is dropped here
                // on this thread (joining its workers) instead of leaking.
                match result {
                    Ok(engine) => {
                        if proxy.send_event(UserEvent::MpvReady(Box::new(engine))).is_err() {
                            log::info!("mpv-init: app closed during init, engine dropped");
                        }
                    }
                    Err(err) => {
                        let _ = proxy.send_event(UserEvent::MpvFailed(err));
                    }
                }
            });
        if let Err(e) = spawned {
            log::error!("mpv-init: failed to spawn thread: {e}");
            self.on_mpv_failed(format!("spawn mpv-init thread: {e}"));
        }
    }

    pub(super) fn on_mpv_ready(&mut self, engine: Box<MpvEngine>) {
        if self.closing {
            log::info!("mpv-init: ready after close requested, dropping engine");
            drop(engine);
            return;
        }
        crate::boot::mark("mpv_async.ready_mounted");
        let zero_copy = engine.is_zero_copy();
        self.mpv = Some(*engine);
        self.mpv_state = MpvState::Ready;
        let ops = std::mem::take(&mut self.pending_ops);

        if let Some(ref mpv) = self.mpv {
            // Volume: explicit user adjustment while loading wins, then the
            // remembered volume from the previous session.
            if let Some(vol) = ops.volume {
                mpv.set_volume(vol);
            } else if self.config.remember_volume {
                mpv.set_volume(self.config.saved_volume);
            }
            if ops.muted == Some(true) {
                mpv.toggle_mute();
            }
            if let Some(speed) = ops.speed {
                mpv.set_speed(speed);
            }
            if ops.av_dirty {
                mpv.apply_av_options(MpvAvOptions {
                    audio_passthrough: self.config.audio_passthrough,
                    audio_exclusive: self.config.audio_exclusive,
                    hdr_compute_peak: self.config.hdr_compute_peak,
                    hdr_output: self.gpu.as_ref().map(|g| g.hdr_active).unwrap_or(false),
                });
            }
        }

        // Queued playback: only load if the user is still on the Playing
        // page for that exact item (they may have gone back Home meanwhile).
        let mut loaded = false;
        if let Some(idx) = ops.play_idx {
            if self.anim.page == AppPage::Playing && self.active_play_idx == Some(idx) {
                if let Some(item) = self.library.items.get(idx).cloned() {
                    self.load_item_now(&item);
                    loaded = true;
                }
            } else {
                log::info!("mpv-init: queued play for idx {idx} superseded, skipping load");
            }
        }
        if loaded {
            if let Some(ref mpv) = self.mpv {
                for sub in &ops.subtitles {
                    let _ = mpv.add_external_subtitle(sub);
                }
                if ops.paused == Some(true) {
                    mpv.toggle_pause();
                }
                if ops.seek_rel_sec.abs() > 0.01 {
                    mpv.seek_relative(ops.seek_rel_sec);
                }
                for _ in 0..ops.audio_cycles {
                    mpv.cycle_audio_track();
                }
                for _ in 0..ops.sub_cycles {
                    mpv.cycle_subtitle_track();
                }
            }
            // Seek-by-ratio needs the duration; keep it queued for the
            // render loop to apply as soon as mpv reports one.
            self.pending_ops.seek_ratio = ops.seek_ratio;
        } else if !ops.subtitles.is_empty() && self.anim.page == AppPage::Playing {
            if let Some(ref mpv) = self.mpv {
                for sub in &ops.subtitles {
                    let _ = mpv.add_external_subtitle(sub);
                }
            }
        }

        if !loaded && !self.anim.settings_open && !self.anim.info_modal_open {
            self.anim.show_toast(if zero_copy {
                crate::i18n::tr("硬件解码已就绪", "Hardware decoding ready").to_string()
            } else {
                crate::i18n::tr("液态玻璃播放器已就绪", "LiquidPlayer ready").to_string()
            });
        }
        if let Some(ref w) = self.window {
            w.request_redraw();
        }
    }

    pub(super) fn on_mpv_failed(&mut self, err: String) {
        crate::boot::mark("mpv_async.failed");
        log::error!("libmpv initialization error: {err}");
        self.mpv_state = MpvState::Failed;
        self.pending_ops = Default::default();
        if !self.closing {
            self.anim
                .show_toast(crate::i18n::tr("未找到 libmpv-2.dll", "libmpv-2.dll not found"));
        }
        if let Some(ref w) = self.window {
            w.request_redraw();
        }
    }

    fn load_item_now(&mut self, item: &crate::library::MediaItem) {
        let Some(ref mpv) = self.mpv else {
            return;
        };
        let resume = if self.config.resume_playback && item.resume_sec > 2.0 {
            Some(item.resume_sec)
        } else {
            None
        };
        if let Err(e) = mpv.load_file(&item.path, resume) {
            log::error!("Failed to play {}: {e}", item.path.display());
            self.anim
                .show_toast(crate::i18n::tr("无法打开该媒体文件", "Failed to open media file"));
        } else if let Some(sec) = resume {
            self.anim.show_toast(if crate::i18n::is_en() {
                format!("Resumed from {}", fmt_time(sec))
            } else {
                format!("已从 {} 续播", fmt_time(sec))
            });
        }
    }

    /// Cancel queued playback intent (user went back Home before the engine
    /// was ready). Volume/mute/speed preferences are kept.
    pub(super) fn cancel_pending_play(&mut self) {
        self.pending_ops.play_idx = None;
        self.pending_ops.subtitles.clear();
        self.pending_ops.paused = None;
        self.pending_ops.seek_ratio = None;
        self.pending_ops.seek_rel_sec = 0.0;
        self.pending_ops.audio_cycles = 0;
        self.pending_ops.sub_cycles = 0;
    }

    pub(super) fn toggle_pause_ui(&mut self) {
        if let Some(ref mpv) = self.mpv {
            mpv.toggle_pause();
        } else if self.mpv_loading() {
            let next = !self.pending_ops.paused.unwrap_or(false);
            self.pending_ops.paused = Some(next);
            self.anim.show_toast(if next {
                crate::i18n::tr("已暂停（引擎加载中）", "Paused (engine loading)")
            } else {
                crate::i18n::tr("继续播放（引擎加载中）", "Resuming (engine loading)")
            });
        }
    }

    pub(super) fn seek_relative_ui(&mut self, delta_sec: f64) {
        if let Some(ref mpv) = self.mpv {
            mpv.seek_relative(delta_sec);
        } else if self.mpv_loading() {
            self.pending_ops.seek_rel_sec += delta_sec;
        } else {
            return;
        }
        self.anim.show_toast(if delta_sec < 0.0 {
            crate::i18n::tr("快退 5 秒", "Back 5s")
        } else {
            crate::i18n::tr("快进 5 秒", "Forward 5s")
        });
    }

    fn current_volume_ui(&self) -> f64 {
        if let Some(ref mpv) = self.mpv {
            mpv.state_snapshot().volume
        } else if let Some(vol) = self.pending_ops.volume {
            vol
        } else if self.config.remember_volume {
            self.config.saved_volume
        } else {
            100.0
        }
    }

    pub(super) fn set_volume_ui(&mut self, vol: f64) {
        let vol = vol.clamp(0.0, 130.0);
        if let Some(ref mpv) = self.mpv {
            mpv.set_volume(vol);
        } else if self.mpv_loading() {
            self.pending_ops.volume = Some(vol);
        } else {
            return;
        }
        if self.config.remember_volume {
            self.config.saved_volume = vol;
        }
    }

    pub(super) fn adjust_volume_ui(&mut self, delta: f64) {
        let next = (self.current_volume_ui() + delta).clamp(0.0, 130.0);
        self.set_volume_ui(next);
        self.anim.show_toast(if crate::i18n::is_en() {
            format!("Volume {next:.0}%")
        } else {
            format!("音量 {next:.0}%")
        });
    }

    pub(super) fn apply_av_options_or_queue(&mut self) {
        // Unified HDR truth: the live swapchain state (`gpu.hdr_active`),
        // not the restart-required config toggle. Before the GPU exists
        // (pre-resumed) fall back to config; the queued av_dirty replay
        // in on_mpv_ready re-applies with the real gpu value.
        let hdr_output = self
            .gpu
            .as_ref()
            .map(|g| g.hdr_active)
            .unwrap_or(self.config.hdr_output);
        if let Some(ref mpv) = self.mpv {
            mpv.apply_av_options(MpvAvOptions {
                audio_passthrough: self.config.audio_passthrough,
                audio_exclusive: self.config.audio_exclusive,
                hdr_compute_peak: self.config.hdr_compute_peak,
                hdr_output,
            });
        } else if self.mpv_loading() {
            self.pending_ops.av_dirty = true;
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
