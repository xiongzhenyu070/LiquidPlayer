//! Main `winit` ApplicationHandler driving the 120Hz Vulkan Liquid Glass compositor,
//! RK4 spring animations, frameless window gestures, CoverFlow 3D vinyl carousel, and `libmpv` playback.

use crate::config::AppConfig;
use crate::library::{
    is_media_file, is_subtitle_file, MediaKind, MediaLibrary, AUDIO_EXTENSIONS,
    SUBTITLE_EXTENSIONS, VIDEO_EXTENSIONS,
};
use crate::ui::{
    build_ui_frame, fmt_time, AppPage, BuiltUi, HomeStyle, UiAnimator, WidgetId,
};
use crate::UserEvent;
use liquid_glass::{
    hit_test_resize_border, ColorScheme, FrameScene, GlassTheme, GpuContext, LiquidRenderer, Rect,
    SweepFrame, SweepKind,
};
use mpv_bridge::d3d11_interop::SharedPixelFormat;
use mpv_bridge::{align_up, MpvEngine};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use wgpu::TextureFormat;
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoopProxy};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{CursorIcon, Fullscreen, ResizeDirection, Window};

const SPEED_PRESETS: &[f64] = &[0.5, 0.75, 1.0, 1.25, 1.5, 2.0];

fn compute_zero_copy_dims(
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

struct ThemeSweepAnim {
    start: Instant,
    origin: [f32; 2],
    kind: SweepKind,
    target_scheme: Option<ColorScheme>,
    target_theme: Option<GlassTheme>,
    captured_old: bool,
    swapped: bool,
}

impl ThemeSweepAnim {
    // Verbatim timing from bilalgursen/liquid-glass/src/site/theme.ts (TURN) & glass-sweep.ts:
    // lean (gather) = 620ms, snap release = 440ms, band sweep = 2700ms along 1 - (1 - k)^2.4
    const GATHER_SEC: f32 = 0.620;
    const SNAP_SEC: f32 = 0.440;
    const BAND_SEC: f32 = 2.700;

    fn sample(&self, now: Instant) -> Option<SweepFrame> {
        let t = now.duration_since(self.start).as_secs_f32();
        let total = Self::GATHER_SEC + Self::BAND_SEC;
        if t >= total {
            return None;
        }

        let (progress, lean, fade, dusk) = if t < Self::GATHER_SEC {
            let u = (t / Self::GATHER_SEC).clamp(0.0, 1.0);
            let lean_eased = u * u * (3.0 - 2.0 * u);
            (0.0, lean_eased, 1.0, 0.09 * lean_eased)
        } else {
            let band_t = t - Self::GATHER_SEC;
            let k = (band_t / Self::BAND_SEC).clamp(0.0, 1.0);
            let progress = 1.0 - (1.0 - k).powf(2.4);
            let fade = (1.0 - k).powf(1.2);
            let snap_u = (band_t / Self::SNAP_SEC).clamp(0.0, 1.0);
            let lean_rel = (1.0 - snap_u) * (1.0 - snap_u);
            (progress, lean_rel, fade, 0.09 * lean_rel)
        };

        // Palette rule:
        // - ColorScheme (Day/Night): template original glimm/bilal cosine palette (use_stops = false)
        // - GlassTheme (Native <-> Candy): Candy blue-pink 4-stop gradient (use_stops = true)
        let (use_stops, pal_a, pal_b, pal_c, pal_d) = match self.kind {
            SweepKind::ColorScheme => {
                if self.target_scheme == Some(ColorScheme::Light) {
                    (
                        false,
                        [0.2145, 0.5587, 0.8347],
                        [0.2580, 0.2285, 0.1730],
                        [0.5, 0.5, 0.5],
                        [0.3511, 0.9302, 0.6401],
                    )
                } else {
                    (
                        false,
                        [0.6845, 0.4668, 0.5485],
                        [0.3523, 0.3275, 0.4449],
                        [0.5, 0.5, 0.5],
                        [0.8777, 0.2144, 0.5250],
                    )
                }
            }
            SweepKind::GlassTheme => (
                true,
                [0.22, 0.48, 0.98],
                [0.46, 0.72, 1.00],
                [0.84, 0.52, 0.96],
                [1.00, 0.64, 0.84],
            ),
        };

        Some(SweepFrame {
            origin: self.origin,
            progress,
            lean,
            fade,
            dusk,
            use_stops,
            pal_a,
            pal_b,
            pal_c,
            pal_d,
        })
    }
}

struct PreviewState {
    candidate_idx: Option<usize>,
    candidate_since: Instant,
    active_idx: Option<usize>,
    started_at: Option<Instant>,
    finished_idx: Option<usize>,
    has_video_frame: bool,
}

impl PreviewState {
    fn new(now: Instant) -> Self {
        Self {
            candidate_idx: None,
            candidate_since: now,
            active_idx: None,
            started_at: None,
            finished_idx: None,
            has_video_frame: false,
        }
    }
}

pub struct LiquidPlayerApp {
    startup_files: Vec<PathBuf>,
    smoke_exit_after_ms: Option<u64>,
    demo_sweep: Option<String>,
    demo_preview: Option<usize>,
    demo_preview_pin: Option<usize>,
    smoke_exited: bool,
    boot_instant: Instant,
    sweep_anim: Option<ThemeSweepAnim>,
    last_tick: Instant,
    last_input_instant: Instant,
    last_click_instant: Option<Instant>,
    last_progress_save: Instant,
    last_fallback_tick: Instant,

    config: AppConfig,
    library: MediaLibrary,
    anim: UiAnimator,
    preview: PreviewState,
    dialog_open: Arc<AtomicBool>,
    active_play_idx: Option<usize>,
    eof_handled: bool,
    last_uploaded_gen: u64,
    zero_copy_dims: (u32, u32),
    pending_ring_resize: Option<Instant>,
    pending_zero_copy_ring: Option<([wgpu::Texture; 3], (u32, u32))>,
    has_active_zero_copy_frame: bool,
    last_video_dims: (u32, u32),
    live_video_colors: Option<([f32; 3], [f32; 3])>,
    rendered_frames: u64,

    mouse_pos: [f32; 2],
    hovered_widget: Option<WidgetId>,
    seek_bar_rect: Option<Rect>,
    vol_bar_rect: Option<Rect>,
    last_ui: Option<BuiltUi>,
    event_proxy: EventLoopProxy<UserEvent>,

    // Note: `mpv` drops before `renderer`/`gpu` and `gpu` drops before `window`!
    mpv: Option<MpvEngine>,
    renderer: Option<LiquidRenderer>,
    gpu: Option<GpuContext>,
    window: Option<Arc<Window>>,
}

impl LiquidPlayerApp {
    pub fn new(
        startup_files: Vec<PathBuf>,
        smoke_exit_after_ms: Option<u64>,
        demo_sweep: Option<String>,
        demo_settings: Option<String>,
        demo_preview: Option<usize>,
        event_proxy: EventLoopProxy<UserEvent>,
    ) -> Self {
        let now = Instant::now();
        let config = AppConfig::load();
        let thumb_proxy = event_proxy.clone();
        let wake_on_thumb: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            let _ = thumb_proxy.send_event(UserEvent::Tick);
        });
        let library = MediaLibrary::load_or_init(Some(wake_on_thumb));
        let mut anim = UiAnimator::new();
        anim.theme = config.glass_theme();
        anim.theme_morph.value = match anim.theme {
            GlassTheme::LiquidNative => 0.0,
            GlassTheme::Candy => 1.0,
        };
        anim.theme_morph.target = anim.theme_morph.value;
        anim.color_scheme = config.scheme();
        anim.scheme_morph.value = match anim.color_scheme {
            ColorScheme::Dark => 0.0,
            ColorScheme::Light => 1.0,
        };
        anim.scheme_morph.target = anim.scheme_morph.value;
        let home_style = if config.default_home_style == "vinyl" {
            HomeStyle::VinylFlow
        } else {
            HomeStyle::Efficiency
        };
        anim.home_style = home_style;
        anim.mode_switch.value = if home_style == HomeStyle::VinylFlow {
            1.0
        } else {
            0.0
        };
        anim.mode_switch.target = anim.mode_switch.value;

        if let Some(ref tab) = demo_settings {
            anim.settings_open = true;
            anim.settings_reveal.value = 1.0;
            anim.settings_reveal.target = 1.0;
            let tab_idx = if tab.eq_ignore_ascii_case("about") { 1 } else { 0 };
            anim.settings_tab = tab_idx;
            anim.settings_tab_morph.value = tab_idx as f32;
            anim.settings_tab_morph.target = tab_idx as f32;
        }

        if let Some(first) = library.items.first() {
            anim.ambient_primary =
                liquid_glass::SpringColor::new(first.primary_rgb, liquid_glass::SpringConfig::AMBIENT);
            anim.ambient_secondary = liquid_glass::SpringColor::new(
                first.secondary_rgb,
                liquid_glass::SpringConfig::AMBIENT,
            );
        }

        Self {
            startup_files,
            smoke_exit_after_ms,
            demo_sweep,
            demo_preview,
            demo_preview_pin: None,
            smoke_exited: false,
            boot_instant: now,
            sweep_anim: None,
            last_tick: now,
            last_input_instant: now,
            last_click_instant: None,
            last_progress_save: now,
            last_fallback_tick: now,
            config,
            library,
            anim,
            preview: PreviewState::new(now),
            dialog_open: Arc::new(AtomicBool::new(false)),
            active_play_idx: None,
            eof_handled: false,
            last_uploaded_gen: 0,
            zero_copy_dims: (0, 0),
            pending_ring_resize: None,
            pending_zero_copy_ring: None,
            has_active_zero_copy_frame: false,
            last_video_dims: (0, 0),
            live_video_colors: None,
            rendered_frames: 0,
            mouse_pos: [-100.0, -100.0],
            hovered_widget: None,
            seek_bar_rect: None,
            vol_bar_rect: None,
            last_ui: None,
            event_proxy,
            mpv: None,
            renderer: None,
            gpu: None,
            window: None,
        }
    }

    fn reset_video_ring_state(&mut self) {
        self.pending_ring_resize = None;
        self.pending_zero_copy_ring = None;
        self.has_active_zero_copy_frame = false;
        self.last_video_dims = (0, 0);
    }

    fn stop_preview(&mut self) {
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
    }

    fn sync_zero_copy_ring(&mut self, width: u32, height: u32) {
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

    fn play_library_index(&mut self, idx: usize) {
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
                self.anim.show_toast("无法打开该媒体文件");
            } else if let Some(sec) = resume {
                self.anim
                    .show_toast(format!("已从 {} 续播", fmt_time(sec)));
            }
        }
        if let Some(ref w) = self.window {
            w.set_title(&format!("{} — LiquidPlayer", item.title));
            w.request_redraw();
        }
    }

    fn open_files_and_play(&mut self, files: &[PathBuf]) {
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
        if let Some(idx) = first_media_idx {
            self.play_library_index(idx);
        }
        if !pending_subs.is_empty() {
            if let Some(ref mpv) = self.mpv {
                for sub in &pending_subs {
                    let _ = mpv.add_external_subtitle(sub);
                }
                self.anim.show_toast("已挂载外挂字幕");
            }
        }
    }

    fn open_file_and_play(&mut self, path: &Path) {
        self.open_files_and_play(&[path.to_path_buf()]);
    }

    fn trigger_open_file_dialog(&mut self) {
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
                    .set_title("选择媒体或字幕文件")
                    .add_filter("所有支持媒体", &all_media)
                    .add_filter("视频文件", VIDEO_EXTENSIONS)
                    .add_filter("音频文件", AUDIO_EXTENSIONS)
                    .add_filter("外挂字幕", SUBTITLE_EXTENSIONS)
                    .pick_files();
                flag.store(false, Ordering::SeqCst);
                if let Some(files) = picked {
                    if !files.is_empty() {
                        let _ = proxy.send_event(UserEvent::FilesPicked(files));
                    }
                }
            });
    }

    fn trigger_open_folder_dialog(&mut self) {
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
                    .set_title("导入视频文件夹")
                    .pick_folder();
                flag.store(false, Ordering::SeqCst);
                if let Some(folder) = picked {
                    let _ = proxy.send_event(UserEvent::FolderPicked(folder));
                }
            });
    }

    fn toggle_fullscreen(&mut self) {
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

    fn widget_origin(&self, id: WidgetId) -> [f32; 2] {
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

    fn start_theme_sweep(&mut self, kind: SweepKind, wid: WidgetId) {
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

    fn apply_scheme_toggle(&mut self, origin_wid: WidgetId) {
        if self.config.wave_transition {
            self.start_theme_sweep(SweepKind::ColorScheme, origin_wid);
        } else {
            let next = self.anim.toggle_color_scheme();
            self.config.set_scheme(next);
            self.config.save();
            self.anim.show_toast(match next {
                ColorScheme::Dark => "已切换：黑夜模式",
                ColorScheme::Light => "已切换：白天模式",
            });
        }
    }

    fn apply_theme_toggle(&mut self, origin_wid: WidgetId) {
        if self.config.wave_transition {
            self.start_theme_sweep(SweepKind::GlassTheme, origin_wid);
        } else {
            let next = self.anim.toggle_theme();
            self.config.set_glass_theme(next);
            self.config.save();
            self.anim.show_toast(match next {
                GlassTheme::LiquidNative => "已切换：原生液态玻璃",
                GlassTheme::Candy => "已切换：糖果液态主题",
            });
        }
    }

    fn persist_volume_if_needed(&mut self) {
        if self.config.remember_volume {
            if let Some(ref mpv) = self.mpv {
                self.config.saved_volume = mpv.state_snapshot().volume;
                self.config.save();
            }
        }
    }

    fn handle_widget_click(&mut self, id: WidgetId, event_loop: &ActiveEventLoop) {
        self.anim.pulse_press(id);
        match id {
            WidgetId::TopModeEfficiency => {
                self.anim.set_home_style(HomeStyle::Efficiency);
            }
            WidgetId::TopModeVinyl => {
                self.anim.set_home_style(HomeStyle::VinylFlow);
            }
            WidgetId::TopSchemeToggle => {
                self.apply_scheme_toggle(WidgetId::TopSchemeToggle);
            }
            WidgetId::TopThemeToggle => {
                self.apply_theme_toggle(WidgetId::TopThemeToggle);
            }
            WidgetId::TopSettingsToggle => {
                self.anim.set_settings_open(!self.anim.settings_open);
            }
            WidgetId::SettingsBackdrop | WidgetId::SettingsClose => {
                self.anim.set_settings_open(false);
            }
            WidgetId::SettingsCardBody => {}
            WidgetId::SettingsTabGeneral => {
                self.anim.set_settings_tab(0);
            }
            WidgetId::SettingsTabAbout => {
                self.anim.set_settings_tab(1);
            }
            WidgetId::SetToggleScheme => {
                self.apply_scheme_toggle(WidgetId::SetToggleScheme);
            }
            WidgetId::SetToggleTheme => {
                self.apply_theme_toggle(WidgetId::SetToggleTheme);
            }
            WidgetId::SetToggleWave => {
                self.config.wave_transition = !self.config.wave_transition;
                self.config.save();
                self.anim.show_toast(if self.config.wave_transition {
                    "已开启切换波浪动效"
                } else {
                    "已关闭切换波浪动效"
                });
            }
            WidgetId::SetTogglePreview => {
                self.config.preview_enabled = !self.config.preview_enabled;
                self.config.save();
                self.anim.show_toast(if self.config.preview_enabled {
                    "已开启预选自动预览"
                } else {
                    "已关闭预选自动预览"
                });
            }
            WidgetId::SetCyclePreviewDur => {
                let sec = self.config.cycle_preview_duration();
                self.config.save();
                self.anim.show_toast(format!("预览时长：{sec} 秒"));
            }
            WidgetId::SetToggleResume => {
                self.config.resume_playback = !self.config.resume_playback;
                self.config.save();
                self.anim.show_toast(if self.config.resume_playback {
                    "已开启断点续播"
                } else {
                    "已关闭断点续播"
                });
            }
            WidgetId::SetToggleRememberVol => {
                self.config.remember_volume = !self.config.remember_volume;
                if self.config.remember_volume {
                    if let Some(ref mpv) = self.mpv {
                        self.config.saved_volume = mpv.state_snapshot().volume;
                    }
                }
                self.config.save();
                self.anim.show_toast(if self.config.remember_volume {
                    "已开启记住音量"
                } else {
                    "已关闭记住音量"
                });
            }
            WidgetId::SetToggleDefaultHome => {
                if self.config.default_home_style == "vinyl" {
                    self.config.default_home_style = "efficiency".to_string();
                    self.anim.set_home_style(HomeStyle::Efficiency);
                    self.anim.show_toast("默认视图：效率网格");
                } else {
                    self.config.default_home_style = "vinyl".to_string();
                    self.anim.set_home_style(HomeStyle::VinylFlow);
                    self.anim.show_toast("默认视图：唱片氛围");
                }
                self.config.save();
            }
            WidgetId::TopBackHome => {
                self.save_current_progress();
                if let Some(ref mpv) = self.mpv {
                    mpv.stop_to_home();
                }
                if let Some(ref mut renderer) = self.renderer {
                    renderer.clear_zero_copy_ring();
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
                }
            }
            WidgetId::TopOpenFile | WidgetId::HeroOpenVideo => {
                self.trigger_open_file_dialog();
            }
            WidgetId::TopOpenFolder | WidgetId::HeroOpenFolder => {
                self.trigger_open_folder_dialog();
            }
            WidgetId::TopPlaylistToggle | WidgetId::DrawerToggle => {
                self.anim.drawer_open = !self.anim.drawer_open;
                self.anim
                    .drawer_reveal
                    .set_target(if self.anim.drawer_open { 1.0 } else { 0.0 });
            }
            WidgetId::WinMinimize => {
                if let Some(ref w) = self.window {
                    w.set_minimized(true);
                }
            }
            WidgetId::WinMaximize => {
                if let Some(ref w) = self.window {
                    if w.fullscreen().is_some() {
                        w.set_fullscreen(None);
                    } else {
                        w.set_maximized(!w.is_maximized());
                    }
                    crate::window_fx::apply_window_rounding(w, 16.0);
                }
            }
            WidgetId::WinClose => {
                self.save_current_progress();
                self.persist_volume_if_needed();
                self.library.save();
                event_loop.exit();
            }
            WidgetId::GridCard(idx) | WidgetId::DrawerItem(idx) => {
                self.play_library_index(idx);
            }
            WidgetId::VinylCard(idx) => {
                let count = self.library.items.len();
                if idx == self.anim.selected_idx
                    && (self.anim.carousel_pos.value - idx as f32).abs() < 0.25
                {
                    self.play_library_index(idx);
                } else {
                    self.anim.select_carousel(idx, count);
                }
            }
            WidgetId::VinylPlayCurrent => {
                let idx = self.anim.selected_idx;
                self.play_library_index(idx);
            }
            WidgetId::VinylPrev => {
                if self.anim.selected_idx > 0 {
                    self.anim
                        .select_carousel(self.anim.selected_idx - 1, self.library.items.len());
                }
            }
            WidgetId::VinylNext => {
                let n = self.library.items.len();
                if self.anim.selected_idx + 1 < n {
                    self.anim.select_carousel(self.anim.selected_idx + 1, n);
                }
            }
            WidgetId::PlayToggle => {
                if let Some(ref mpv) = self.mpv {
                    mpv.toggle_pause();
                }
            }
            WidgetId::PrevTrack => {
                self.play_adjacent(-1);
            }
            WidgetId::NextTrack => {
                self.play_adjacent(1);
            }
            WidgetId::MuteToggle => {
                if let Some(ref mpv) = self.mpv {
                    mpv.toggle_mute();
                    let st = mpv.state_snapshot();
                    self.anim.show_toast(if !st.muted { "已静音" } else { "取消静音" });
                }
            }
            WidgetId::SpeedCycle => {
                if let Some(ref mpv) = self.mpv {
                    let cur = mpv.state_snapshot().speed;
                    let pos = SPEED_PRESETS
                        .iter()
                        .position(|&x| (x - cur).abs() < 0.08)
                        .unwrap_or(2);
                    let next_sp = SPEED_PRESETS[(pos + 1) % SPEED_PRESETS.len()];
                    mpv.set_speed(next_sp);
                    self.anim.show_toast(format!("倍速 {next_sp}x"));
                }
            }
            WidgetId::AudioTrackCycle => {
                if let Some(ref mpv) = self.mpv {
                    let aid = mpv.cycle_audio_track();
                    self.anim.show_toast(format!("音轨: {aid}"));
                }
            }
            WidgetId::SubTrackCycle => {
                if let Some(ref mpv) = self.mpv {
                    let sid = mpv.cycle_subtitle_track();
                    self.anim.show_toast(format!("字幕: {sid}"));
                }
            }
            WidgetId::FullscreenToggle => {
                self.toggle_fullscreen();
            }
            WidgetId::SeekBar | WidgetId::VolumeBar => {}
        }
    }

    fn play_adjacent(&mut self, delta: isize) {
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
                "已是第一部"
            } else {
                "已是最后一部"
            });
        }
    }

    fn update_seek_from_mouse(&mut self, commit: bool) {
        let Some(r) = self.seek_bar_rect else {
            return;
        };
        let ratio = ((self.mouse_pos[0] - r.x) / r.w.max(1.0)).clamp(0.0, 1.0);
        self.anim.seek_preview_ratio = ratio;
        if commit {
            if let Some(ref mpv) = self.mpv {
                let dur = mpv.state_snapshot().duration;
                if dur > 0.1 {
                    mpv.seek_absolute((ratio as f64) * dur);
                }
            }
        }
    }

    fn update_volume_from_mouse(&mut self) {
        let Some(r) = self.vol_bar_rect else {
            return;
        };
        let ratio = ((self.mouse_pos[0] - r.x) / r.w.max(1.0)).clamp(0.0, 1.0);
        if let Some(ref mpv) = self.mpv {
            let vol = (ratio as f64) * 100.0;
            mpv.set_volume(vol);
        }
    }

    fn save_current_progress(&mut self) {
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

    fn wake_chrome_on_activity(&mut self) {
        self.last_input_instant = Instant::now();
        if self.anim.chrome_reveal.target < 0.99 {
            self.anim.chrome_reveal.set_target(1.0);
        }
        if let Some(ref w) = self.window {
            w.set_cursor_visible(true);
        }
    }

    fn hit_test_widget(&self, px: f32, py: f32) -> Option<WidgetId> {
        let ui = self.last_ui.as_ref()?;
        ui.hits
            .iter()
            .rev()
            .find(|h| h.rect.contains(px, py))
            .map(|h| h.id)
    }

    fn sync_cursor_icon(&self) {
        let Some(ref win) = self.window else {
            return;
        };
        if win.fullscreen().is_none() && !win.is_maximized() {
            let sz = win.inner_size();
            let border = (7.0 * win.scale_factor() as f32).max(6.0);
            if let Some(dir) = hit_test_resize_border(
                sz.width as f32,
                sz.height as f32,
                self.mouse_pos[0],
                self.mouse_pos[1],
                border,
            ) {
                let icon = match dir {
                    ResizeDirection::East | ResizeDirection::West => CursorIcon::EwResize,
                    ResizeDirection::North | ResizeDirection::South => CursorIcon::NsResize,
                    ResizeDirection::NorthEast | ResizeDirection::SouthWest => {
                        CursorIcon::NeswResize
                    }
                    ResizeDirection::NorthWest | ResizeDirection::SouthEast => {
                        CursorIcon::NwseResize
                    }
                };
                win.set_cursor(icon);
                return;
            }
        }

        if self.hovered_widget.is_some()
            || self.anim.dragging_seek
            || self.anim.dragging_volume
            || self.anim.dragging_carousel
        {
            win.set_cursor(CursorIcon::Pointer);
        } else {
            win.set_cursor(CursorIcon::Default);
        }
    }
}

impl ApplicationHandler<UserEvent> for LiquidPlayerApp {
    fn user_event(&mut self, _event_loop: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::VideoFrameReady | UserEvent::Tick => {
                if let Some(ref w) = self.window {
                    w.request_redraw();
                }
            }
            UserEvent::FilesPicked(files) => {
                if let Some(ref w) = self.window {
                    w.set_minimized(false);
                    w.focus_window();
                }
                if !files.is_empty() {
                    self.open_files_and_play(&files);
                }
                if let Some(ref w) = self.window {
                    w.request_redraw();
                }
            }
            UserEvent::FolderPicked(folder) => {
                if let Some(idx) = self.library.add_folder_shallow(&folder) {
                    self.anim.select_carousel(idx, self.library.items.len());
                    self.anim
                        .show_toast(format!("已导入文件夹，共 {} 项", self.library.items.len()));
                } else {
                    self.anim.show_toast("该目录未找到音视频文件");
                }
                if let Some(ref w) = self.window {
                    w.request_redraw();
                }
            }
        }
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }

        let attrs = Window::default_attributes()
            .with_title("LiquidPlayer")
            .with_decorations(false)
            .with_inner_size(LogicalSize::new(1180.0, 720.0))
            .with_min_inner_size(LogicalSize::new(720.0, 460.0));

        let window = match event_loop.create_window(attrs) {
            Ok(w) => Arc::new(w),
            Err(e) => {
                log::error!("Failed to create window: {e}");
                event_loop.exit();
                return;
            }
        };

        let gpu = match GpuContext::new(Arc::clone(&window), event_loop) {
            Ok(ctx) => ctx,
            Err(e) => {
                log::error!("GPU initialization failed: {e}");
                event_loop.exit();
                return;
            }
        };

        let renderer = LiquidRenderer::new(&gpu);
        let proxy = self.event_proxy.clone();
        let wake_cb: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            let _ = proxy.send_event(UserEvent::VideoFrameReady);
        });
        let mpv = match MpvEngine::new_with_gpu(
            gpu.adapter_info.vendor,
            gpu.adapter_info.device,
            gpu.zero_copy_capable,
            Some(wake_cb),
        ) {
            Ok(engine) => Some(engine),
            Err(err) => {
                log::error!("libmpv initialization error: {err}");
                self.anim.show_toast("未找到 libmpv-2.dll");
                None
            }
        };

        let toast_msg = if mpv.as_ref().map(|m| m.is_zero_copy()).unwrap_or(false) {
            "硬件解码已就绪".to_string()
        } else {
            "液态玻璃播放器已就绪".to_string()
        };
        self.anim.show_toast(toast_msg);

        if self.config.remember_volume {
            if let Some(ref m) = mpv {
                m.set_volume(self.config.saved_volume);
            }
        }
        crate::window_fx::apply_window_rounding(&window, 16.0);
        window.request_redraw();

        self.window = Some(window);
        self.gpu = Some(gpu);
        self.renderer = Some(renderer);
        self.mpv = mpv;

        let start_files = std::mem::take(&mut self.startup_files);
        if !start_files.is_empty() {
            self.open_files_and_play(&start_files);
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: winit::window::WindowId,
        event: WindowEvent,
    ) {
        match event {
            WindowEvent::CloseRequested => {
                self.stop_preview();
                self.save_current_progress();
                self.persist_volume_if_needed();
                self.library.save();
                event_loop.exit();
            }

            WindowEvent::Resized(new_size) => {
                if let (Some(ref mut gpu), Some(ref mut renderer)) =
                    (&mut self.gpu, &mut self.renderer)
                {
                    gpu.resize(new_size.width, new_size.height);
                    renderer.notify_resized(gpu);
                }
                if self.anim.page == AppPage::Playing {
                    if self.zero_copy_dims == (0, 0) {
                        self.sync_zero_copy_ring(new_size.width, new_size.height);
                    } else {
                        self.pending_ring_resize = Some(Instant::now());
                    }
                }
                if let Some(ref w) = self.window {
                    crate::window_fx::apply_window_rounding(w, 16.0);
                    w.request_redraw();
                }
            }

            WindowEvent::DroppedFile(path) => {
                self.wake_chrome_on_activity();
                if path.is_dir() {
                    if let Some(idx) = self.library.add_folder_shallow(&path) {
                        self.play_library_index(idx);
                    }
                } else if is_media_file(&path) || is_subtitle_file(&path) {
                    self.open_file_and_play(&path);
                } else {
                    self.anim.show_toast("不支持的文件格式");
                }
            }

            WindowEvent::CursorMoved {
                position: PhysicalPosition { x, y },
                ..
            } => {
                self.mouse_pos = [x as f32, y as f32];
                self.wake_chrome_on_activity();

                if self.anim.dragging_seek {
                    self.update_seek_from_mouse(false);
                } else if self.anim.dragging_volume {
                    self.update_volume_from_mouse();
                } else if self.anim.dragging_carousel && !self.library.items.is_empty() {
                    let dx = self.mouse_pos[0] - self.anim.carousel_drag_last_x;
                    self.anim.carousel_drag_last_x = self.mouse_pos[0];
                    self.anim.carousel_drag_moved += dx.abs();
                    let max_idx = (self.library.items.len() - 1) as f32;
                    let sensitivity = 230.0;
                    let next_pos =
                        (self.anim.carousel_pos.value - dx / sensitivity).clamp(-0.35, max_idx + 0.35);
                    self.anim.carousel_pos.value = next_pos;
                    self.anim.carousel_pos.target = next_pos;
                    self.anim.selected_idx =
                        (next_pos.round() as isize).clamp(0, max_idx as isize) as usize;
                } else {
                    self.hovered_widget = self.hit_test_widget(self.mouse_pos[0], self.mouse_pos[1]);
                }

                self.sync_cursor_icon();
                if let Some(ref w) = self.window {
                    w.request_redraw();
                }
            }

            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                self.wake_chrome_on_activity();

                // 1. Frameless 8-way window resize borders
                if let Some(ref win) = self.window {
                    if win.fullscreen().is_none() && !win.is_maximized() {
                        let sz = win.inner_size();
                        let border = (7.0 * win.scale_factor() as f32).max(6.0);
                        if let Some(dir) = hit_test_resize_border(
                            sz.width as f32,
                            sz.height as f32,
                            self.mouse_pos[0],
                            self.mouse_pos[1],
                            border,
                        ) {
                            let _ = win.drag_resize_window(dir);
                            return;
                        }
                    }
                }

                // 2. Hit-test UI widgets
                let hit = self.hit_test_widget(self.mouse_pos[0], self.mouse_pos[1]);
                self.anim.active_pressed = hit;

                match hit {
                    Some(WidgetId::SeekBar) => {
                        self.anim.dragging_seek = true;
                        self.update_seek_from_mouse(true);
                        return;
                    }
                    Some(WidgetId::VolumeBar) => {
                        self.anim.dragging_volume = true;
                        self.update_volume_from_mouse();
                        return;
                    }
                    Some(WidgetId::VinylCard(_)) => {
                        self.anim.dragging_carousel = true;
                        self.anim.carousel_drag_last_x = self.mouse_pos[0];
                        self.anim.carousel_drag_moved = 0.0;
                        return;
                    }
                    Some(_) => {
                        if let Some(ref w) = self.window {
                            w.request_redraw();
                        }
                        return;
                    }
                    None => {}
                }

                // 3. Top Liquid Glass bar drag / double-click maximize
                let in_top_bar = self
                    .last_ui
                    .as_ref()
                    .map(|u| u.top_drag_bar.contains(self.mouse_pos[0], self.mouse_pos[1]))
                    .unwrap_or(false);

                let now = Instant::now();
                let is_double_click = self
                    .last_click_instant
                    .map(|prev| now.duration_since(prev).as_millis() < 310)
                    .unwrap_or(false);

                if in_top_bar {
                    if is_double_click {
                        self.last_click_instant = None;
                        if let Some(ref w) = self.window {
                            w.set_maximized(!w.is_maximized());
                            crate::window_fx::apply_window_rounding(w, 16.0);
                        }
                    } else {
                        self.last_click_instant = Some(now);
                        if let Some(ref w) = self.window {
                            let _ = w.drag_window();
                        }
                    }
                    return;
                }

                // 4. Empty stage / video area interaction
                if self.anim.page == AppPage::Home && self.anim.home_style == HomeStyle::VinylFlow {
                    self.anim.dragging_carousel = true;
                    self.anim.carousel_drag_last_x = self.mouse_pos[0];
                    self.anim.carousel_drag_moved = 0.0;
                } else if self.anim.page == AppPage::Playing {
                    if is_double_click {
                        self.last_click_instant = None;
                        self.toggle_fullscreen();
                    } else {
                        self.last_click_instant = Some(now);
                    }
                }
            }

            WindowEvent::MouseInput {
                state: ElementState::Released,
                button: MouseButton::Left,
                ..
            } => {
                if self.anim.dragging_seek {
                    self.update_seek_from_mouse(true);
                    self.anim.dragging_seek = false;
                }
                if self.anim.dragging_volume {
                    self.anim.dragging_volume = false;
                    self.persist_volume_if_needed();
                }

                let was_carousel_drag =
                    self.anim.dragging_carousel && self.anim.carousel_drag_moved > 8.0;
                if self.anim.dragging_carousel {
                    self.anim.dragging_carousel = false;
                    let n = self.library.items.len();
                    if n > 0 {
                        let snapped =
                            (self.anim.carousel_pos.value.round() as isize).clamp(0, n as isize - 1)
                                as usize;
                        self.anim.select_carousel(snapped, n);
                    }
                }

                let pressed = self.anim.active_pressed.take();
                if !was_carousel_drag {
                    let released_over = self.hit_test_widget(self.mouse_pos[0], self.mouse_pos[1]);
                    if let (Some(p), Some(r)) = (pressed, released_over) {
                        if p == r {
                            self.handle_widget_click(r, event_loop);
                        }
                    }
                }

                if let Some(ref w) = self.window {
                    w.request_redraw();
                }
            }

            WindowEvent::MouseWheel { delta, .. } => {
                self.wake_chrome_on_activity();
                let steps = match delta {
                    MouseScrollDelta::LineDelta(dx, dy) => {
                        if dx.abs() > dy.abs() {
                            -dx
                        } else {
                            dy
                        }
                    }
                    MouseScrollDelta::PixelDelta(pos) => {
                        let v = if pos.x.abs() > pos.y.abs() {
                            -pos.x
                        } else {
                            pos.y
                        };
                        (v / 48.0) as f32
                    }
                };

                if self.anim.page == AppPage::Home {
                    match self.anim.home_style {
                        HomeStyle::Efficiency => {
                            let next = (self.anim.grid_scroll.target - steps * 88.0)
                                .clamp(0.0, self.anim.grid_max_scroll);
                            self.anim.grid_scroll.set_target(next);
                        }
                        HomeStyle::VinylFlow => {
                            let n = self.library.items.len();
                            if n > 0 && steps.abs() > 0.15 {
                                let next_idx = if steps < 0.0 {
                                    (self.anim.selected_idx + 1).min(n - 1)
                                } else {
                                    self.anim.selected_idx.saturating_sub(1)
                                };
                                self.anim.select_carousel(next_idx, n);
                            }
                        }
                    }
                } else if let Some(ref mpv) = self.mpv {
                    let cur_v = mpv.state_snapshot().volume;
                    let next_v = (cur_v + (steps as f64) * 5.0).clamp(0.0, 130.0);
                    mpv.set_volume(next_v);
                    if self.config.remember_volume {
                        self.config.saved_volume = next_v;
                    }
                    self.anim.show_toast(format!("音量 {:.0}%", next_v));
                }

                if let Some(ref w) = self.window {
                    w.request_redraw();
                }
            }

            WindowEvent::KeyboardInput { event: key_ev, .. } => {
                if key_ev.state != ElementState::Pressed {
                    return;
                }
                self.wake_chrome_on_activity();

                let PhysicalKey::Code(code) = key_ev.physical_key else {
                    return;
                };
                match code {
                    KeyCode::Tab => {
                        if self.anim.page == AppPage::Home {
                            self.anim.toggle_home_style();
                        } else {
                            self.handle_widget_click(WidgetId::TopBackHome, event_loop);
                        }
                    }
                    KeyCode::Space => {
                        if self.anim.page == AppPage::Playing {
                            if let Some(ref mpv) = self.mpv {
                                mpv.toggle_pause();
                            }
                        } else {
                            let idx = self.anim.selected_idx;
                            self.play_library_index(idx);
                        }
                    }
                    KeyCode::Enter => {
                        if self.anim.page == AppPage::Home {
                            let idx = self.anim.selected_idx;
                            self.play_library_index(idx);
                        } else {
                            self.toggle_fullscreen();
                        }
                    }
                    KeyCode::KeyF => {
                        self.toggle_fullscreen();
                    }
                    KeyCode::Escape => {
                        if let Some(ref w) = self.window {
                            if w.fullscreen().is_some() {
                                w.set_fullscreen(None);
                                crate::window_fx::apply_window_rounding(w, 16.0);
                                return;
                            }
                        }
                        if self.anim.settings_open {
                            self.anim.set_settings_open(false);
                        } else if self.anim.drawer_open {
                            self.anim.drawer_open = false;
                            self.anim.drawer_reveal.set_target(0.0);
                        } else if self.anim.page == AppPage::Playing {
                            self.handle_widget_click(WidgetId::TopBackHome, event_loop);
                        }
                    }
                    KeyCode::KeyO => {
                        self.trigger_open_file_dialog();
                    }
                    KeyCode::KeyT => {
                        self.handle_widget_click(WidgetId::TopThemeToggle, event_loop);
                    }
                    KeyCode::PageUp => {
                        if self.anim.page == AppPage::Playing {
                            self.play_adjacent(-1);
                        }
                    }
                    KeyCode::PageDown => {
                        if self.anim.page == AppPage::Playing {
                            self.play_adjacent(1);
                        }
                    }
                    KeyCode::KeyM => {
                        self.handle_widget_click(WidgetId::MuteToggle, event_loop);
                    }
                    KeyCode::KeyA => {
                        self.handle_widget_click(WidgetId::AudioTrackCycle, event_loop);
                    }
                    KeyCode::KeyS => {
                        self.handle_widget_click(WidgetId::SubTrackCycle, event_loop);
                    }
                    KeyCode::ArrowLeft => {
                        if self.anim.page == AppPage::Playing {
                            if let Some(ref mpv) = self.mpv {
                                mpv.seek_relative(-5.0);
                                self.anim.show_toast("快退 5 秒");
                            }
                        } else if self.anim.selected_idx > 0 {
                            self.anim.select_carousel(
                                self.anim.selected_idx - 1,
                                self.library.items.len(),
                            );
                        }
                    }
                    KeyCode::ArrowRight => {
                        if self.anim.page == AppPage::Playing {
                            if let Some(ref mpv) = self.mpv {
                                mpv.seek_relative(5.0);
                                self.anim.show_toast("快进 5 秒");
                            }
                        } else {
                            let n = self.library.items.len();
                            if self.anim.selected_idx + 1 < n {
                                self.anim.select_carousel(self.anim.selected_idx + 1, n);
                            }
                        }
                    }
                    KeyCode::ArrowUp => {
                        if let Some(ref mpv) = self.mpv {
                            let v = (mpv.state_snapshot().volume + 5.0).clamp(0.0, 130.0);
                            mpv.set_volume(v);
                            if self.config.remember_volume {
                                self.config.saved_volume = v;
                            }
                            self.anim.show_toast(format!("音量 {:.0}%", v));
                        }
                    }
                    KeyCode::ArrowDown => {
                        if let Some(ref mpv) = self.mpv {
                            let v = (mpv.state_snapshot().volume - 5.0).clamp(0.0, 130.0);
                            mpv.set_volume(v);
                            if self.config.remember_volume {
                                self.config.saved_volume = v;
                            }
                            self.anim.show_toast(format!("音量 {:.0}%", v));
                        }
                    }
                    _ => {}
                }

                if let Some(ref w) = self.window {
                    w.request_redraw();
                }
            }

            WindowEvent::RedrawRequested => {
                let now = Instant::now();
                let dt = now.duration_since(self.last_tick).as_secs_f32();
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
                                self.anim.show_toast("自动连播下一部");
                            }
                        }
                    } else if self.anim.page == AppPage::Playing {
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

                    // Stage D: Home preselect 300ms debounce + N-second non-looping auto-preview
                    if self.anim.page == AppPage::Home {
                        if matches!(self.hovered_widget, Some(WidgetId::GridCard(_))) {
                            self.demo_preview_pin = None;
                        }
                        let candidate = if self.config.preview_enabled
                            && !self.anim.settings_open
                            && !self.anim.drawer_open
                            && !self.anim.dragging_carousel
                            && self.sweep_anim.is_none()
                        {
                            match self.anim.home_style {
                                HomeStyle::Efficiency => match self.hovered_widget {
                                    Some(WidgetId::GridCard(i))
                                        if i < self.library.items.len() =>
                                    {
                                        Some(i)
                                    }
                                    _ => self
                                        .demo_preview_pin
                                        .filter(|&i| i < self.library.items.len()),
                                },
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
                            if self.preview.active_idx != candidate {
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
                                        if mpv.load_file(&item.path, None).is_ok() {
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

                        if let (Some(aidx), Some(started)) =
                            (self.preview.active_idx, self.preview.started_at)
                        {
                            let dur_limit = Duration::from_secs(
                                self.config.preview_duration_secs.max(1) as u64,
                            );
                            let elapsed_prev = now.duration_since(started);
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
                                self.has_active_zero_copy_frame = true;
                                zero_copy_mode = true;
                                renderer.select_zero_copy_slot(mpv.zero_copy_ready_slot());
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
                    && now.duration_since(self.last_input_instant).as_secs_f32() > 2.8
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
                                self.anim.show_toast(match next {
                                    ColorScheme::Dark => "已切换：黑夜模式",
                                    ColorScheme::Light => "已切换：白天模式",
                                });
                            }
                            if sw.target_theme.is_some() {
                                let next = self.anim.toggle_theme();
                                self.config.set_glass_theme(next);
                                self.config.save();
                                self.anim.show_toast(match next {
                                    GlassTheme::LiquidNative => "已切换：原生液态玻璃",
                                    GlassTheme::Candy => "已切换：糖果液态主题",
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

                let spring_active = self.anim.step(
                    dt,
                    self.hovered_widget,
                    &self.library.items,
                    self.live_video_colors,
                );

                // 6. Build declarative UI geometry & render 4-pass Vulkan Liquid Glass frame
                let sz = win.inner_size();
                let dpi = win.scale_factor() as f32;
                let is_fs = win.fullscreen().is_some() || win.is_maximized();

                let preview_video_idx = if self.anim.page == AppPage::Home
                    && preview_is_video
                    && self.preview.has_video_frame
                {
                    self.preview.active_idx
                } else {
                    None
                };

                let built = build_ui_frame(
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

                let scene = FrameScene {
                    time: elapsed,
                    dpi_scale: dpi,
                    mouse_pos: self.mouse_pos,
                    theme: self.anim.theme,
                    color_scheme: self.anim.color_scheme,
                    capture_sweep_old,
                    sweep: active_sweep,
                    content_clip_y: built.content_clip_y,
                    is_video_mode: self.anim.page == AppPage::Playing && !is_audio_only,
                    zero_copy_video: zero_copy_mode
                        && ((self.anim.page == AppPage::Playing && !is_audio_only)
                            || (self.anim.page == AppPage::Home && preview_video_idx.is_some())),
                    video_rect: built.video_rect,
                    video_corner_radius: built.video_corner_radius,
                    primary_color: self.anim.ambient_primary.value(),
                    secondary_color: self.anim.ambient_secondary.value(),
                    ambient_intensity: if self.anim.page == AppPage::Playing {
                        if is_audio_only { 0.45 } else { 0.30 }
                    } else {
                        0.48
                    },
                    cards: &built.cards,
                    panels: &built.panels,
                    labels: &built.labels,
                };

                if let Err(e) = renderer.render_frame(gpu, &scene) {
                    log::warn!("render_frame error: {e}");
                }
                self.rendered_frames += 1;
                self.last_ui = Some(built);

                // Keep continuous redraws while springs animate or turntable spins;
                // during active video playback, `UserEvent::VideoFrameReady` wakes per frame.
                let keep_animating = spring_active
                    || self.sweep_anim.is_some()
                    || self.anim.vinyl_spin_vel.value.abs() > 0.01
                    || !self.anim.vinyl_spin_vel.is_settled(1e-3);
                if keep_animating {
                    win.request_redraw();
                }
            }

            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let now = Instant::now();
        let preview_pending =
            self.preview.candidate_idx.is_some() || self.preview.active_idx.is_some();
        let need_tick = self.anim.page == AppPage::Playing
            || self.library.pending_thumb_count() > 0
            || preview_pending;
        let tick_ms = if preview_pending { 100 } else { 250 };
        let mut wake_at: Option<Instant> = None;

        if let Some(t0) = self.pending_ring_resize {
            let resize_due = t0 + Duration::from_millis(180);
            if now >= resize_due {
                if let Some(ref w) = self.window {
                    w.request_redraw();
                }
            } else {
                wake_at = Some(resize_due);
            }
        }

        if need_tick {
            let next_tick = self.last_fallback_tick + Duration::from_millis(tick_ms);
            if now >= next_tick {
                self.last_fallback_tick = now;
                if let Some(ref w) = self.window {
                    w.request_redraw();
                }
                let tick_wake = now + Duration::from_millis(tick_ms);
                wake_at = Some(match wake_at {
                    Some(w) if w < tick_wake => w,
                    _ => tick_wake,
                });
            } else {
                wake_at = Some(match wake_at {
                    Some(w) if w < next_tick => w,
                    _ => next_tick,
                });
            }
        }

        if let Some(limit_ms) = self.smoke_exit_after_ms {
            let deadline = self.boot_instant + Duration::from_millis(limit_ms);
            if now >= deadline {
                if !self.smoke_exited {
                    self.smoke_exited = true;
                    let perf = self
                        .mpv
                        .as_ref()
                        .map(|m| m.perf_summary())
                        .unwrap_or_default();
                    let backend = self
                        .gpu
                        .as_ref()
                        .map(|g| g.backend_label)
                        .unwrap_or("none");
                    log::info!(
                        "Smoke test completed cleanly: rendered_frames={}, mpv_frame_gen={}, {}, backend={}",
                        self.rendered_frames,
                        self.last_uploaded_gen,
                        perf,
                        backend
                    );
                    self.library.save();
                }
                event_loop.exit();
            } else {
                let target = match wake_at {
                    Some(t) if t < deadline => t,
                    _ => deadline,
                };
                event_loop.set_control_flow(ControlFlow::WaitUntil(target));
            }
        } else if let Some(t) = wake_at {
            event_loop.set_control_flow(ControlFlow::WaitUntil(t));
        } else {
            event_loop.set_control_flow(ControlFlow::Wait);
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
