use super::{LiquidPlayerApp, MpvState};
use super::ThemeSweepAnim;
use crate::library::MediaKind;
use crate::ui::{build_ui_frame, AppPage, HomeStyle, WidgetId};
use liquid_glass::{
    ColorScheme, FrameScene, GlassPanel, GlassTheme, Rect, SweepKind, TextLabel, UiLayer,
};
use mpv_bridge::align_up;
use mpv_bridge::d3d11_interop::SharedPixelFormat;
use std::time::{Duration, Instant};
use wgpu::TextureFormat;

pub(super) fn compute_zero_copy_dims(
    win_w: u32,
    win_h: u32,
    vid_w: u32,
    vid_h: u32,
    is_preview: bool,
) -> (u32, u32) {
    let (max_w, max_h) = if is_preview {
        (win_w.min(640).max(128), win_h.min(360).max(128))
    } else {
        (win_w.max(128), win_h.max(128))
    };
    let (fit_w, fit_h) = if vid_w >= 16 && vid_h >= 16 {
        let scale = (max_w as f32 / vid_w as f32)
            .min(max_h as f32 / vid_h as f32)
            .min(1.0);
        (
            (vid_w as f32 * scale).round() as u32,
            (vid_h as f32 * scale).round() as u32,
        )
    } else {
        (max_w, max_h)
    };
    (
        align_up(fit_w.clamp(128, 7680) as usize, 2) as u32,
        align_up(fit_h.clamp(128, 4320) as usize, 2) as u32,
    )
}


impl LiquidPlayerApp {
    pub(super) fn reset_video_ring_state(&mut self) {
        self.pending_ring_resize = None;
        self.pending_zero_copy_ring = None;
        self.has_active_zero_copy_frame = false;
        self.last_video_dims = (0, 0);
    }


    pub(super) fn sync_zero_copy_ring(&mut self, width: u32, height: u32) {
        let is_preview = self.anim.page == AppPage::Home && self.preview.active_idx.is_some();
        if self.anim.page != AppPage::Playing && !is_preview {
            return;
        }
        let target_idx = if is_preview {
            self.preview.active_idx
        } else {
            self.active_play_idx
        };
        if target_idx
            .and_then(|i| self.library.items.get(i))
            .map(|it| it.kind == MediaKind::Audio)
            .unwrap_or(false)
        {
            return;
        }
        let (Some(ref mut mpv), Some(ref gpu), Some(ref mut renderer)) =
            (&mut self.mpv, &self.gpu, &mut self.renderer)
        else {
            return;
        };
        if !mpv.is_zero_copy() {
            return;
        }
        let st = mpv.state_snapshot();
        let (target_w, target_h) = compute_zero_copy_dims(
            width,
            height,
            if st.has_video { st.video_w } else { 0 },
            if st.has_video { st.video_h } else { 0 },
            is_preview,
        );
        let pending_same = self
            .pending_zero_copy_ring
            .as_ref()
            .map(|p| p.1 == (target_w, target_h))
            .unwrap_or(false);
        if (self.zero_copy_dims == (target_w, target_h) && self.pending_zero_copy_ring.is_none())
            || pending_same
        {
            return;
        }

        match mpv.resize_zero_copy_target(target_w, target_h) {
            Ok(Some(handles)) => {
                let wgpu_fmt = match handles.format {
                    SharedPixelFormat::Rgba16Float => TextureFormat::Rgba16Float,
                    SharedPixelFormat::Rgb10A2Unorm => TextureFormat::Rgb10a2Unorm,
                    SharedPixelFormat::Rgba8Unorm => TextureFormat::Rgba8Unorm,
                };
                let mut imported = Vec::with_capacity(3);
                for h in handles.nt_handles {
                    match unsafe {
                        gpu.import_d3d11_shared_texture(h, handles.width, handles.height, wgpu_fmt)
                    } {
                        Ok(tex) => imported.push(tex),
                        Err(e) => {
                            log::error!("Zero-copy Vulkan import failed: {e}");
                            renderer.clear_zero_copy_ring();
                            self.reset_video_ring_state();
                            self.zero_copy_dims = (0, 0);
                            return;
                        }
                    }
                }
                if let Ok(arr) = <[wgpu::Texture; 3]>::try_from(imported) {
                    if self.has_active_zero_copy_frame {
                        // Keep the populated previous ring visible until mpv finishes frame 0 on the new ring.
                        self.pending_zero_copy_ring = Some((arr, (target_w, target_h)));
                    } else {
                        renderer.set_zero_copy_video_ring(gpu, arr);
                        self.zero_copy_dims = (target_w, target_h);
                    }
                    log::info!(
                        "Zero-copy D3D11->Vulkan ring target: {}x{} ({})",
                        handles.width,
                        handles.height,
                        handles.format.label()
                    );
                }
            }
            Ok(None) => {}
            Err(e) => {
                log::warn!("resize_zero_copy_target failed: {e}");
            }
        }
    }


    pub(super) fn render_redraw_frame(&mut self) {
                let now = Instant::now();
                let dt = now.duration_since(self.last_tick).as_secs_f32().min(0.05);
                self.last_tick = now;
                let elapsed = now.duration_since(self.boot_instant).as_secs_f32();

                // Check EOF auto-advance & sync zero-copy ring before borrowing gpu/renderer
                {
                    let snap = self
                        .mpv
                        .as_ref()
                        .map(|m| m.state_snapshot())
                        .unwrap_or_default();
                    if self.anim.page == AppPage::Playing && snap.eof_reached && !self.eof_handled {
                        self.eof_handled = true;
                        if let Some(idx) = self.active_play_idx {
                            if idx + 1 < self.library.items.len() {
                                self.save_current_progress();
                                self.play_library_index(idx + 1);
                                self.anim.show_toast(crate::i18n::tr("自动连播下一部", "Playing next"));
                            }
                        }
                    } else if self.anim.page == AppPage::Playing {
                        if let Some(ratio) = self.pending_ops.seek_ratio {
                            if snap.duration > 0.1 {
                                if let Some(ref mpv) = self.mpv {
                                    mpv.seek_absolute(ratio * snap.duration);
                                }
                                self.pending_ops.seek_ratio = None;
                            }
                        }
                        if let Some(cur_sz) = self.window.as_ref().map(|w| w.inner_size()) {
                            self.sync_zero_copy_ring(cur_sz.width, cur_sz.height);
                        }
                    }
                    if self.rendered_frames == 6 {
                        if let Some(idx) = self.demo_preview.take() {
                            if idx < self.library.items.len() {
                                self.demo_preview_pin = Some(idx);
                            }
                        }
                        if let Some(mode) = self.demo_sweep.take() {
                            match mode.as_str() {
                                "scheme" => {
                                    self.start_theme_sweep(
                                        SweepKind::ColorScheme,
                                        WidgetId::TopSchemeToggle,
                                    );
                                }
                                "theme" => {
                                    self.start_theme_sweep(
                                        SweepKind::GlassTheme,
                                        WidgetId::TopThemeToggle,
                                    );
                                }
                                _ => {}
                            }
                        }
                    }

                    let is_scrolling = !self.anim.grid_scroll.is_settled(0.5)
                        || !self.anim.settings_scroll.is_settled(0.5)
                        || !self.anim.drawer_scroll.is_settled(0.5)
                        || self
                            .last_wheel_instant
                            .map(|t| now.duration_since(t) < Duration::from_millis(420))
                            .unwrap_or(false);

                    // Stage D: Home preselect 300ms debounce + N-second non-looping auto-preview
                    // Suppressed mid-scroll so libmpv never hitches scrolling cards.
                    if self.anim.page == AppPage::Home {
                        if matches!(self.hovered_widget, Some(WidgetId::GridCard(_))) {
                            self.demo_preview_pin = None;
                        }
                        let candidate = if self.config.preview_enabled
                            && self.pending_ops.play_idx.is_none()
                            && !self.anim.settings_open
                            && !self.anim.drawer_open
                            && !self.anim.dragging_carousel
                            && self.sweep_anim.is_none()
                        {
                            match self.anim.home_style {
                                HomeStyle::Efficiency => {
                                    if is_scrolling {
                                        None
                                    } else {
                                        match self.hovered_widget {
                                            Some(WidgetId::GridCard(i))
                                                if i < self.library.items.len() =>
                                            {
                                                Some(i)
                                            }
                                            _ => self
                                                .demo_preview_pin
                                                .filter(|&i| i < self.library.items.len()),
                                        }
                                    }
                                }
                                HomeStyle::VinylFlow => {
                                    if !self.library.items.is_empty() {
                                        Some(self.anim.selected_idx.min(self.library.items.len() - 1))
                                    } else {
                                        None
                                    }
                                }
                            }
                        } else {
                            None
                        };

                        if candidate != self.preview.candidate_idx {
                            if self.preview.active_idx == candidate && self.preview.fading_out {
                                self.preview.fading_out = false;
                                self.preview.fade_out_started = None;
                            } else if self.preview.active_idx != candidate {
                                self.begin_preview_fade_out(now);
                            }
                            if false {
                                self.stop_preview();
                            }
                            self.preview.candidate_idx = candidate;
                            self.preview.candidate_since = now;
                            self.preview.finished_idx = None;
                        }

                        if let Some(cidx) = self.preview.candidate_idx {
                            if self.preview.active_idx.is_none()
                                && self.preview.finished_idx != Some(cidx)
                                && now.duration_since(self.preview.candidate_since)
                                    >= Duration::from_millis(300)
                            {
                                if let Some(item) = self.library.items.get(cidx).cloned() {
                                    if let Some(ref mpv) = self.mpv {
                                        if self.preview.saved_user_volume.is_none() {
                                            self.preview.saved_user_volume =
                                                Some(mpv.state_snapshot().volume.clamp(0.0, 100.0));
                                        }
                                        mpv.set_volume(0.0);
                                        if mpv.load_file(&item.path, None).is_ok() {
                                            self.preview.fading_out = false;
                                            self.preview.fade_out_started = None;
                                            self.preview.last_applied_vol = 0.0;
                                            self.preview.active_idx = Some(cidx);
                                            self.preview.started_at = Some(now);
                                            self.preview.has_video_frame = false;
                                        } else {
                                            self.preview.finished_idx = Some(cidx);
                                        }
                                    }
                                }
                            }
                        }

                        if self.preview.fading_out {
                            let fade_start = self.preview.fade_out_started.unwrap_or(now);
                            let t = (now.duration_since(fade_start).as_secs_f32() / 0.28).clamp(0.0, 1.0);
                            let ease = 1.0 - (t * t * (3.0 - 2.0 * t));
                            let vol = self.preview.fade_out_from_vol * (ease as f64);
                            if let Some(ref mpv) = self.mpv {
                                if (vol - self.preview.last_applied_vol).abs() > 0.35 || vol <= 0.05 {
                                    mpv.set_volume(vol);
                                    self.preview.last_applied_vol = vol;
                                }
                            }
                            if t >= 1.0 || vol <= 0.05 {
                                self.stop_preview();
                            }
                        } else if let (Some(aidx), Some(started)) =
                            (self.preview.active_idx, self.preview.started_at)
                        {
                            let dur_limit = Duration::from_secs(
                                self.config.preview_duration_secs.max(1) as u64,
                            );
                            let elapsed_prev = now.duration_since(started);
                            // Smooth cubic fade-in (0.45s) & pre-end fade-out (0.35s) for both Efficiency & Vinyl views
                            {
                                let elapsed_s = elapsed_prev.as_secs_f32();
                                let limit_s = self.config.preview_duration_secs.max(1) as f32;
                                let in_t = (elapsed_s / 0.45).clamp(0.0, 1.0);
                                let in_gain = in_t * in_t * (3.0 - 2.0 * in_t);
                                let out_t = ((limit_s - elapsed_s).max(0.0) / 0.35).clamp(0.0, 1.0);
                                let out_gain = out_t * out_t * (3.0 - 2.0 * out_t);
                                let target_vol = self
                                    .preview
                                    .saved_user_volume
                                    .unwrap_or(self.config.saved_volume)
                                    .clamp(0.0, 100.0);
                                let vol = target_vol * (in_gain.min(out_gain) as f64);
                                if let Some(ref mpv) = self.mpv {
                                    if (vol - self.preview.last_applied_vol).abs() > 0.35
                                        || (in_t >= 1.0
                                            && out_t >= 1.0
                                            && (self.preview.last_applied_vol - target_vol).abs() > 0.05)
                                    {
                                        mpv.set_volume(vol);
                                        self.preview.last_applied_vol = vol;
                                    }
                                }
                            }
                            if elapsed_prev >= dur_limit
                                || (elapsed_prev > Duration::from_millis(500) && snap.eof_reached)
                            {
                                self.stop_preview();
                                self.preview.finished_idx = Some(aidx);
                            } else if self
                                .library
                                .items
                                .get(aidx)
                                .map(|it| it.kind == MediaKind::Video)
                                .unwrap_or(false)
                            {
                                if let Some(cur_sz) = self.window.as_ref().map(|w| w.inner_size()) {
                                    self.sync_zero_copy_ring(cur_sz.width, cur_sz.height);
                                }
                            }
                        }
                    }
                }

                let playback = self
                    .mpv
                    .as_ref()
                    .map(|m| m.state_snapshot())
                    .unwrap_or_default();
                let is_audio_only = self.anim.page == AppPage::Playing
                    && (self
                        .active_play_idx
                        .and_then(|i| self.library.items.get(i))
                        .map(|it| it.kind == MediaKind::Audio)
                        .unwrap_or(false)
                        || (!playback.has_video && playback.duration > 0.1));
                let preview_is_video = self.anim.page == AppPage::Home
                    && self
                        .preview
                        .active_idx
                        .and_then(|i| self.library.items.get(i))
                        .map(|it| it.kind == MediaKind::Video)
                        .unwrap_or(false);
                let want_video_upload = (self.anim.page == AppPage::Playing && !is_audio_only)
                    || preview_is_video;

                if self.anim.page == AppPage::Playing && !is_audio_only {
                    if let Some(cur_sz) = self.window.as_ref().map(|w| w.inner_size()) {
                        if playback.has_video
                            && playback.video_w >= 16
                            && playback.video_h >= 16
                            && self.last_video_dims != (playback.video_w, playback.video_h)
                        {
                            self.last_video_dims = (playback.video_w, playback.video_h);
                            self.pending_ring_resize = None;
                            self.sync_zero_copy_ring(cur_sz.width, cur_sz.height);
                        } else if let Some(t0) = self.pending_ring_resize {
                            if now.duration_since(t0) >= Duration::from_millis(180) {
                                self.pending_ring_resize = None;
                                self.sync_zero_copy_ring(cur_sz.width, cur_sz.height);
                            }
                        }
                    }
                }

                let (Some(ref win), Some(ref mut gpu), Some(ref mut renderer)) =
                    (&self.window, &mut self.gpu, &mut self.renderer)
                else {
                    return;
                };
                // Minimized / zero-size: stop rendering entirely (the
                // flow resumes from Occluded/Focused/Resized redraws).
                if self.window_shown {
                    let s = win.inner_size();
                    if s.width == 0 || s.height == 0 || win.is_minimized().unwrap_or(false) {
                        return;
                    }
                }

                // 1. Drain newly extracted cover art thumbnails from background worker
                while let Ok(ready) = self.library.ready_rx.try_recv() {
                    renderer.upload_cover_art(gpu, ready.id, ready.width, ready.height, &ready.rgba);
                    self.library.apply_thumb_ready(&ready);
                }

                // 2. Upload newly decoded video frame from libmpv worker if generation advanced
                let mut zero_copy_mode = false;
                if want_video_upload {
                    if let Some(ref mpv) = self.mpv {
                        let cur_gen = mpv.frame_generation();
                        if mpv.is_zero_copy() {
                            if mpv.zero_copy_has_frame() {
                                if let Some((arr, dims)) = self.pending_zero_copy_ring.take() {
                                    renderer.set_zero_copy_video_ring(gpu, arr);
                                    self.zero_copy_dims = dims;
                                }
                                if !self.boot_first_video_frame_marked {
                                    self.boot_first_video_frame_marked = true;
                                    crate::boot::mark("render.first_video_frame_zero_copy");
                                }
                                self.has_active_zero_copy_frame = true;
                                self.has_live_video = true;
                                zero_copy_mode = true;
                                renderer.select_zero_copy_slot(mpv.zero_copy_ready_slot());
                                if let Some(cols) = renderer.live_video_palette() {
                                    self.live_video_colors = Some(cols);
                                }
                                if preview_is_video {
                                    self.preview.has_video_frame = true;
                                }
                            } else if self.has_active_zero_copy_frame {
                                zero_copy_mode = true;
                            }
                            if cur_gen != self.last_uploaded_gen {
                                self.last_uploaded_gen = cur_gen;
                            }
                        } else if cur_gen != self.last_uploaded_gen {
                            if let Some(vf) = mpv.latest_frame() {
                                renderer.upload_video_frame(
                                    gpu,
                                    vf.width,
                                    vf.height,
                                    vf.padded_bytes_per_row,
                                    &vf.pixels,
                                );
                                self.has_live_video = true;
                                self.live_video_colors = Some((vf.primary_rgb, vf.secondary_rgb));
                                self.last_uploaded_gen = vf.generation;
                                if preview_is_video {
                                    self.preview.has_video_frame = true;
                                }
                            }
                        }
                    }
                }

                // Drive turntable spin velocity via spring on pure-audio play/pause OR Home preview
                let spin_for_preview = self.anim.page == AppPage::Home
                    && self.preview.active_idx.is_some()
                    && (self.anim.home_style == HomeStyle::VinylFlow || !preview_is_video);
                if (self.anim.page == AppPage::Playing && is_audio_only) || spin_for_preview {
                    let target_vel = if !playback.paused && !playback.eof_reached {
                        0.85
                    } else if spin_for_preview {
                        0.85
                    } else {
                        0.0
                    };
                    self.anim.vinyl_spin_vel.set_target(target_vel);
                } else {
                    self.anim.vinyl_spin_vel.set_target(0.0);
                }

                // 3. Auto-hide floating chrome after 2.8s of mouse inactivity during active video playback
                if self.anim.page == AppPage::Playing
                    && !is_audio_only
                    && !playback.paused
                    && !self.anim.drawer_open
                    && !self.anim.settings_open
                    && !self.anim.dragging_seek
                    && !self.anim.dragging_volume
                    && now.duration_since(self.last_input_instant).as_secs_f32() > 4.5
                {
                    if self.anim.chrome_reveal.target > 0.01 {
                        self.anim.chrome_reveal.set_target(0.0);
                        win.set_cursor_visible(false);
                    }
                } else if is_audio_only && self.anim.chrome_reveal.target < 0.99 {
                    self.anim.chrome_reveal.set_target(1.0);
                    win.set_cursor_visible(true);
                }

                // 4. Periodically persist resume progress
                if self.anim.page == AppPage::Playing
                    && now.duration_since(self.last_progress_save).as_secs_f32() > 2.5
                {
                    self.last_progress_save = now;
                    if let Some(idx) = self.active_play_idx {
                        if let Some(item) = self.library.items.get(idx) {
                            let p = item.path.clone();
                            self.library
                                .update_progress(&p, playback.time_pos, playback.duration);
                        }
                    }
                }

                // 5. Advance RK4 physical springs & glass-sweep transition state
                let mut capture_sweep_old = false;
                let mut active_sweep = None;
                let mut sweep_finished = false;
                if let Some(ref mut sw) = self.sweep_anim {
                    if !sw.captured_old {
                        sw.captured_old = true;
                        capture_sweep_old = true;
                    } else if let Some(frame_sw) = sw.sample(now) {
                        if !sw.swapped
                            && now.duration_since(sw.start).as_secs_f32()
                                >= ThemeSweepAnim::GATHER_SEC
                        {
                            sw.swapped = true;
                            if sw.target_scheme.is_some() {
                                let next = self.anim.toggle_color_scheme();
                                self.config.set_scheme(next);
                                self.config.save();
                                crate::window_fx::apply_window_theme(win, next == ColorScheme::Dark);
                                self.anim.show_toast(match next {
                                    ColorScheme::Dark => crate::i18n::tr("已切换：黑夜模式", "Dark mode"),
                                    ColorScheme::Light => crate::i18n::tr("已切换：白天模式", "Light mode"),
                                });
                            }
                            if sw.target_theme.is_some() {
                                let next = self.anim.toggle_theme();
                                self.config.set_glass_theme(next);
                                self.config.save();
                                self.anim.show_toast(match next {
                                    GlassTheme::LiquidNative => crate::i18n::tr("已切换：原生液态玻璃", "Theme: Native Glass"),
                                    GlassTheme::Candy => crate::i18n::tr("已切换：糖果液态主题", "Theme: Candy Glass"),
                                });
                            }
                        }
                        active_sweep = Some(frame_sw);
                    } else {
                        sweep_finished = true;
                    }
                }
                if sweep_finished {
                    self.sweep_anim = None;
                }

                let dpi = win.scale_factor() as f32;
                self.anim.mouse_pos = self.mouse_pos;
                self.anim.dpi_scale = dpi;
                let spring_active = self.anim.step(
                    dt,
                    self.hovered_widget,
                    &self.library.items,
                    self.live_video_colors,
                );

                // 6. Build declarative UI geometry & render 4-pass Vulkan Liquid Glass frame
                let sz = win.inner_size();
                let is_fs = win.fullscreen().is_some() || win.is_maximized();
                let is_video_playing_page = self.anim.page == AppPage::Playing && !is_audio_only;
                self.anim.update_video_elem_lumas(dt, is_video_playing_page, |r| {
                    renderer.sample_video_luma(r, sz.width as f32, sz.height as f32)
                });
                let is_scrolling = !self.anim.grid_scroll.is_settled(0.5)
                    || !self.anim.settings_scroll.is_settled(0.5)
                    || !self.anim.drawer_scroll.is_settled(0.5)
                    || self
                        .last_wheel_instant
                        .map(|t| now.duration_since(t) < Duration::from_millis(420))
                        .unwrap_or(false);

                let preview_video_idx = if self.anim.page == AppPage::Home
                    && preview_is_video
                    && self.preview.has_video_frame
                    && self.has_live_video
                {
                    self.preview.active_idx
                } else {
                    None
                };

                let mut built = build_ui_frame(
                    sz.width as f32,
                    sz.height as f32,
                    dpi,
                    is_fs,
                    &mut self.anim,
                    &self.config,
                    &self.library.items,
                    &playback,
                    self.active_play_idx,
                    preview_video_idx,
                );


                // Boot step 3: while libmpv initializes in the background and
                // a play request is queued, show a liquid-glass loading
                // spinner (orbiting glass dots + label) over the real UI.
                let spinner_active = self.mpv_state == MpvState::Loading
                    && self.anim.page == AppPage::Playing
                    && self.pending_ops.play_idx.is_some();
                if spinner_active {
                    let s = dpi.clamp(1.0, 2.5);
                    let pal = crate::ui::theme_palette(self.anim.theme, self.anim.color_scheme);
                    let panel_w = 252.0 * s;
                    let panel_h = 72.0 * s;
                    let panel_x = (sz.width as f32 - panel_w) * 0.5;
                    let panel_y = (sz.height as f32 - panel_h) * 0.5;
                    let mut panel =
                        GlassPanel::capsule(Rect::new(panel_x, panel_y, panel_w, panel_h), panel_h * 0.5);
                    panel.layer = UiLayer::Overlay;
                    panel.opacity = 0.96;
                    panel.ior_strength = 1.2;
                    panel.glow = pal.hud_glow + 0.10 + 0.05 * (elapsed * 3.2).sin();
                    panel.tint_rgba = pal.hud_toast;
                    panel.shadow = 0.35;
                    built.panels.push(panel);
                    // Eight orbiting glass dots, alpha trailing the rotation.
                    let cx = panel_x + 42.0 * s;
                    let cy = panel_y + panel_h * 0.5;
                    let orbit_r = 15.0 * s;
                    let dot_d = 7.0 * s;
                    for i in 0..8 {
                        let phase = (i as f32) / 8.0;
                        let ang = elapsed * 5.2 + phase * std::f32::consts::TAU;
                        let trail = ((elapsed * 1.6 + phase) % 1.0).powf(1.6);
                        let mut dot = GlassPanel::capsule(
                            Rect::new(
                                cx + ang.cos() * orbit_r - dot_d * 0.5,
                                cy + ang.sin() * orbit_r - dot_d * 0.5,
                                dot_d,
                                dot_d,
                            ),
                            dot_d * 0.5,
                        );
                        dot.layer = UiLayer::Overlay;
                        dot.opacity = 0.18 + 0.82 * trail;
                        dot.glow = pal.accent_glow + 0.35 * trail;
                        dot.tint_rgba = pal.accent_pill;
                        dot.shadow = 0.0;
                        built.panels.push(dot);
                    }
                    let dots = ".".repeat(((elapsed * 2.4) as usize % 3) + 1);
                    built.labels.push(TextLabel {
                        layer: UiLayer::Overlay,
                        text: if crate::i18n::is_en() {
                            format!("Loading playback engine{dots}")
                        } else {
                            format!("正在加载播放引擎{dots}")
                        },
                        x: panel_x + 74.0 * s,
                        y: panel_y + panel_h * 0.5 - 11.0 * s,
                        max_w: panel_w - 86.0 * s,
                        max_h: 24.0 * s,
                        font_size: 14.5 * s,
                        line_height: 20.0 * s,
                        color: [
                            pal.text_primary[0],
                            pal.text_primary[1],
                            pal.text_primary[2],
                            245,
                        ],
                        bold: true,
                        centered: false,
                        clip_bounds: None,
                    });
                }

                self.seek_bar_rect = built
                    .hits
                    .iter()
                    .find(|h| h.id == WidgetId::SeekBar)
                    .map(|h| h.rect);
                self.vol_bar_rect = built
                    .hits
                    .iter()
                    .find(|h| h.id == WidgetId::VolumeBar)
                    .map(|h| h.rect);

                self.glass_opacity_bar_rect = built
                    .hits
                    .iter()
                    .find(|h| h.id == WidgetId::SetGlassOpacityBar)
                    .map(|h| h.rect);

                let scene = FrameScene {
                    time: elapsed,
                    dpi_scale: dpi,
                    mouse_pos: self.mouse_pos,
                    theme: self.anim.theme,
                    color_scheme: self.anim.color_scheme,
                    glass_clarity: self.config.glass_clarity(),
                    glass_opacity: self.config.glass_opacity.clamp(0.0, 1.0),
                    backdrop_blur_strength: {
                        let modal_blur = self
                            .anim
                            .settings_reveal
                            .value
                            .max(self.anim.info_modal_reveal.value);
                        let drawer_blur = if self.anim.page == AppPage::Home {
                            self.anim.drawer_reveal.value * 0.48
                        } else {
                            0.0
                        };
                        modal_blur.max(drawer_blur).clamp(0.0, 1.0)
                    },
                    capture_sweep_old,
                    sweep: active_sweep,
                    content_clip_y: built.content_clip_y,
                    is_video_mode: self.anim.page == AppPage::Playing && !is_audio_only,
                    zero_copy_video: zero_copy_mode
                        && self.has_live_video
                        && ((self.anim.page == AppPage::Playing && !is_audio_only)
                            || (self.anim.page == AppPage::Home && preview_video_idx.is_some())),
                    has_live_video: self.has_live_video
                        && (self.anim.page == AppPage::Playing
                            || preview_video_idx.is_some()),
                    is_home: self.anim.page == AppPage::Home,
                    is_scrolling,
                    video_rect: built.video_rect,
                    video_corner_radius: built.video_corner_radius,
                    primary_color: self.anim.ambient_primary.value(),
                    secondary_color: self.anim.ambient_secondary.value(),
                    // Home ambient is deliberately NOT raised: a
                    // stronger tint only makes any residual alpha
                    // more visible through the acrylic merge.
                    ambient_intensity: if self.anim.page == AppPage::Playing {
                        if is_audio_only { 0.45 } else { 0.30 }
                    } else if preview_video_idx.is_some() {
                        0.48
                    } else {
                        0.42
                    },
                    cards: &built.cards,
                    panels: &built.panels,
                    labels: &built.labels,
                };

                let presented = match renderer.render_frame(gpu, &scene) {
                    Ok(p) => p,
                    Err(e) => {
                        log::warn!("render_frame error: {e}");
                        false
                    }
                };
                if presented && self.rendered_frames == 0 {
                    crate::boot::mark("render.first_frame_presented");
                    crate::boot::mark_once("t_first_glass_present");
                    crate::boot::mark_once("t_ui_ready");
                    // Tier-1 pipelines prewarm off-thread now that the
                    // first glass frame is on screen.
                    renderer.start_deferred_prewarm(gpu);
                }
                if presented
                    && self.anim.page == AppPage::Playing
                    && self.has_live_video
                {
                    crate::boot::mark_once("t_first_video_present");
                    // Deferred full font scan starts only now: after
                    // the first video frame, on a low-priority thread.
                    renderer.start_font_backfill("first_video");
                }
                // White-window C: the first true liquid-glass frame is
                // on the swapchain; only now does the window become
                // visible, so the user never sees a white/ghost window.
                if presented && !self.window_shown {
                    // Inlined (not show_window_once) because win/gpu/
                    // renderer field borrows are still live here.
                    self.window_shown = true;
                    crate::window_fx::apply_window_rounding(win, 16.0);
                    crate::window_fx::apply_window_theme(
                        win,
                        self.anim.color_scheme == ColorScheme::Dark,
                    );
                    win.set_visible(true);
                    // Re-assert DWM backdrop after show (see mod.rs).
                    crate::window_fx::apply_window_rounding(win, 16.0);
                    crate::window_fx::apply_window_theme(
                        win,
                        self.anim.color_scheme == ColorScheme::Dark,
                    );
                    win.focus_window();
                    if self.pending_focus_on_show {
                        self.pending_focus_on_show = false;
                        win.set_minimized(false);
                        win.focus_window();
                    }
                    crate::boot::mark("window.shown_first_present");
                    crate::boot::mark_once("t_window_shown");
                    crate::boot::mark_once("t_ui_ready");
                    log::info!("Window shown (first_present)");
                }
                if self.has_active_zero_copy_frame && self.rendered_frames < 3 { crate::boot::mark("render.zero_copy_frame_seen"); }
                self.rendered_frames += 1;
                self.last_ui = Some(built);
                if !self.anim.grid_scroll.is_settled(0.5) && !self.anim.dragging_carousel {
                    self.hovered_widget = self
                        .last_ui
                        .as_ref()
                        .and_then(|u| {
                            u.hits
                                .iter()
                                .rev()
                                .find(|h| h.rect.contains(self.mouse_pos[0], self.mouse_pos[1]))
                                .map(|h| h.id)
                        });
                }

                // Keep continuous redraws while springs animate or turntable spins;
                // during active video playback, `UserEvent::VideoFrameReady` wakes per frame.
                let preview_fading = self.preview.active_idx.is_some()
                    && (self.preview.fading_out
                        || self
                            .preview
                            .started_at
                            .map(|s| {
                                let el = now.duration_since(s);
                                let lim = Duration::from_secs(
                                    self.config.preview_duration_secs.max(1) as u64,
                                );
                                el < Duration::from_millis(520)
                                    || el + Duration::from_millis(420) >= lim
                            })
                            .unwrap_or(false));
                // Home flow: continuous full-rate redraw on Home so
                // ambient/acrylic light fields move; Playing excluded.
                let win_live = {
                    let s = win.inner_size();
                    s.width > 0 && s.height > 0 && !win.is_minimized().unwrap_or(false)
                };
                let keep_animating = win_live
                    && ((self.anim.page == AppPage::Home
                        && self.window_shown
                        && self.window_focused
                        && !self.window_occluded)
                    || spinner_active
                    || renderer.font_backfill_active()
                    || spring_active
                    || preview_fading
                    || self.anim.dragging_switch.is_some()
                    || self.sweep_anim.is_some()
                    || self.anim.vinyl_spin_vel.value.abs() > 0.01
                    || !self.anim.vinyl_spin_vel.is_settled(1e-3));
                if keep_animating {
                    win.request_redraw();
                }
                // Boot step 3: first true glass frame is on screen; now let
                // libmpv initialize in the background without competing with
                // pipeline compilation / first-frame rendering.
                if self.rendered_frames == 1 {
                    self.spawn_mpv_init();
                }
                self.maybe_demo_home_cycle(now);
    }
    /// Regression harness (LIQUID_DEMO_HOME_CYCLES=N): play -> Home ->
    /// play ... N times, logging title/state at each Home landing so
    /// residual-ghost checks are programmatic, no mouse needed.
    pub(super) fn maybe_demo_home_cycle(&mut self, now: Instant) {
        if self.demo_home_cycles == 0 || self.demo_cycles_done >= self.demo_home_cycles {
            return;
        }
        match self.demo_next_at {
            None => {
                if self.anim.page == AppPage::Playing && self.has_live_video {
                    self.demo_next_at = Some(now + Duration::from_millis(1200));
                }
            }
            Some(at) if now >= at => {
                if self.anim.page == AppPage::Playing {
                    self.go_home();
                    self.demo_cycles_done += 1;
                    let title = self
                        .window
                        .as_ref()
                        .map(|w| w.title())
                        .unwrap_or_default();
                    log::info!(
                        "demo_home_cycle {}/{} title={:?} active_play_idx={:?} has_live_video={}",
                        self.demo_cycles_done,
                        self.demo_home_cycles,
                        title,
                        self.active_play_idx,
                        self.has_live_video
                    );
                    if self.demo_cycles_done >= self.demo_home_cycles {
                        log::info!("demo_home_cycles DONE");
                        self.demo_next_at = None;
                    } else {
                        self.demo_next_at = Some(now + Duration::from_millis(900));
                    }
                } else {
                    let idx = self
                        .anim
                        .selected_idx
                        .min(self.library.items.len().saturating_sub(1));
                    if !self.library.items.is_empty() {
                        self.play_library_index(idx);
                    }
                    self.demo_next_at = Some(now + Duration::from_millis(1600));
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::compute_zero_copy_dims;

    #[test]
    fn zero_copy_dims_preserve_vertical_and_widescreen_aspect() {
        assert_eq!(compute_zero_copy_dims(1280, 800, 1080, 1920, false), (450, 800));
        assert_eq!(compute_zero_copy_dims(1280, 800, 3840, 2160, false), (1280, 720));
        assert_eq!(compute_zero_copy_dims(3840, 2160, 1920, 1080, false), (1920, 1080));
        assert_eq!(compute_zero_copy_dims(1280, 800, 1080, 1920, true), (204, 360));
    }
}
