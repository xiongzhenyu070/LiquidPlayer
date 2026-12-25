//! Main `winit` ApplicationHandler driving the 120Hz Vulkan Liquid Glass compositor,
//! RK4 spring animations, frameless window gestures, CoverFlow 3D vinyl carousel, and `libmpv` playback.

mod input;
mod playback;
mod render;

use crate::config::AppConfig;
use crate::library::{is_media_file, is_subtitle_file, MediaLibrary};
use crate::ui::{AppPage, BuiltUi, HomeStyle, UiAnimator, WidgetId};
use crate::UserEvent;
use liquid_glass::{
    hit_test_resize_border, ColorScheme, GlassTheme, GpuContext, LiquidRenderer, Rect,
    SweepFrame, SweepKind,
};
use mpv_bridge::{MpvAvOptions, MpvEngine};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoopProxy};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Icon, Window};

fn load_app_icon() -> Option<Icon> {
    const ICO_BYTES: &[u8] = include_bytes!("../../../../assets/liquid-player.ico");
    let img = image::load_from_memory(ICO_BYTES).ok()?.into_rgba8();
    let (w, h) = img.dimensions();
    Icon::from_rgba(img.into_raw(), w, h).ok()
}

const SPEED_PRESETS: &[f64] = &[0.5, 0.75, 1.0, 1.25, 1.5, 2.0];


pub(super) struct ThemeSweepAnim {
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
    fading_out: bool,
    fade_out_started: Option<Instant>,
    fade_out_from_vol: f64,
    saved_user_volume: Option<f64>,
    last_applied_vol: f64,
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
            fading_out: false,
            fade_out_started: None,
            fade_out_from_vol: 0.0,
            saved_user_volume: None,
            last_applied_vol: -1.0,
        }
    }
}

/// Boot step 3: libmpv lifecycle. The engine initializes on a background
/// thread after the first true liquid-glass frame; user operations issued
/// while `Loading` are queued in `PendingMpvOps` and replayed on ready.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MpvState {
    NotStarted,
    Loading,
    Ready,
    Failed,
}

#[derive(Default)]
pub(super) struct PendingMpvOps {
    pub(super) play_idx: Option<usize>,
    pub(super) subtitles: Vec<PathBuf>,
    pub(super) volume: Option<f64>,
    pub(super) muted: Option<bool>,
    pub(super) speed: Option<f64>,
    pub(super) paused: Option<bool>,
    pub(super) seek_ratio: Option<f64>,
    pub(super) seek_rel_sec: f64,
    pub(super) audio_cycles: u32,
    pub(super) sub_cycles: u32,
    pub(super) av_dirty: bool,
}

pub(super) struct MpvSpawnParams {
    pub(super) vendor_id: u32,
    pub(super) device_id: u32,
    pub(super) zero_copy_capable: bool,
    pub(super) av_opts: MpvAvOptions,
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
    last_wheel_instant: Option<Instant>,
    last_progress_save: Instant,
    last_fallback_tick: Instant,
    auto_update_checked: bool,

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
    /// A live video frame is bound for the current page/preview.
    /// Cleared on every return-Home / stop-preview / new play so Home
    /// never composites the previous video as an acrylic ghost.
    has_live_video: bool,
    demo_home_cycles: u32,
    demo_cycles_done: u32,
    demo_next_at: Option<Instant>,
    last_video_dims: (u32, u32),
    live_video_colors: Option<([f32; 3], [f32; 3])>,
    rendered_frames: u64,

    mouse_pos: [f32; 2],
    hovered_widget: Option<WidgetId>,
    seek_bar_rect: Option<Rect>,
    vol_bar_rect: Option<Rect>,
    glass_opacity_bar_rect: Option<Rect>,
    last_ui: Option<BuiltUi>,
    event_proxy: EventLoopProxy<UserEvent>,

    /// White-window A+B+C: window created hidden, DWM acrylic/rounding
    /// applied before show, renderer compiled on a background thread,
    /// window shown only after the first true glass frame presents.
    window_shown: bool,
    /// winit Occluded state: Home flow pauses while fully covered /
    /// minimized so Poll never busy-spins on an invisible surface.
    window_occluded: bool,
    window_focused: bool,
    next_unfocused_flow_at: Option<Instant>,
    /// DXC isolation: set once we rebuilt GPU+renderer on FXC after
    /// a DXC pipeline-compile failure, so we never loop.
    dxc_fallback_tried: bool,
    renderer_loading: bool,
    renderer_ready_at: Option<Instant>,
    pending_focus_on_show: bool,
    pending_folders: Vec<PathBuf>,
    mpv_state: MpvState,
    pending_ops: PendingMpvOps,
    mpv_spawn_params: Option<MpvSpawnParams>,
    mpv_spawn_fallback_at: Option<Instant>,
    closing: bool,
    boot_first_video_frame_marked: bool,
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
        crate::boot::mark("app_new.enter");
        let _bt=Instant::now();
        let config = AppConfig::load();
        crate::boot::span("app_new.config_load",_bt); let _bt=Instant::now();
        let thumb_proxy = event_proxy.clone();
        let wake_on_thumb: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            let _ = thumb_proxy.send_event(UserEvent::Tick);
        });
        let library = MediaLibrary::load_or_init(Some(wake_on_thumb));
        crate::boot::span("app_new.library_load_or_init",_bt); let _bt=Instant::now();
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

        crate::boot::span("app_new.anim_init",_bt);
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
            last_wheel_instant: None,
            last_progress_save: now,
            last_fallback_tick: now,
            auto_update_checked: false,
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
            has_live_video: false,
            demo_home_cycles: std::env::var("LIQUID_DEMO_HOME_CYCLES")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(0),
            demo_cycles_done: 0,
            demo_next_at: None,
            last_video_dims: (0, 0),
            live_video_colors: None,
            rendered_frames: 0,
            mouse_pos: [-100.0, -100.0],
            hovered_widget: None,
            seek_bar_rect: None,
            vol_bar_rect: None,
            glass_opacity_bar_rect: None,
            last_ui: None,
            event_proxy,
            window_shown: false,
            window_occluded: false,
            window_focused: true,
            next_unfocused_flow_at: None,
            dxc_fallback_tried: false,
            renderer_loading: false,
            renderer_ready_at: None,
            pending_focus_on_show: false,
            pending_folders: Vec::new(),
            mpv_state: MpvState::NotStarted,
            pending_ops: PendingMpvOps::default(),
            mpv_spawn_params: None,
            mpv_spawn_fallback_at: None,
            closing: false,
            boot_first_video_frame_marked: false,
            mpv: None,
            renderer: None,
            gpu: None,
            window: None,
        }
    }

}

impl LiquidPlayerApp {
    /// Mount the background-compiled renderer, open any queued startup
    /// files, and request the first frame. The window stays hidden until
    /// that frame actually presents (see render.rs), with a timed
    /// fallback in `about_to_wait` so the app can never stay invisible.
    fn on_renderer_ready(&mut self, renderer: Box<LiquidRenderer>) {
        if self.closing {
            log::info!("renderer-init: ready after close requested, dropping renderer");
            return;
        }
        self.renderer_loading = false;
        self.renderer = Some(*renderer);
        self.on_renderer_ready_mounted();
    }

    fn on_renderer_ready_mounted(&mut self) {
        crate::boot::mark("renderer_async.ready_mounted");
        self.renderer_ready_at = Some(Instant::now());
        self.mpv_spawn_fallback_at = Some(Instant::now() + Duration::from_millis(700));
        // Rebuild bind groups against the current targets in case a
        // resize landed while compilation was in flight.
        if let (Some(ref gpu), Some(ref mut renderer)) = (&self.gpu, &mut self.renderer) {
            renderer.notify_resized(gpu);
        }
        let start_files = std::mem::take(&mut self.startup_files);
        if !start_files.is_empty() {
            self.open_files_and_play(&start_files);
            crate::boot::mark("renderer_async.open_startup_files");
        }
        // Boundary: single-instance / picker events that arrived
        // before resumed (or before the renderer mounted) get their
        // folder import, title and focus applied now, exactly once.
        let folders = std::mem::take(&mut self.pending_folders);
        for folder in &folders {
            if let Some(idx) = self.library.add_folder_shallow(folder) {
                self.anim.select_carousel(idx, self.library.items.len());
            }
        }
        if self.pending_focus_on_show {
            if let Some(ref w) = self.window {
                if start_files.is_empty() && self.anim.page == AppPage::Home {
                    w.set_title("LiquidPlayer");
                }
                if self.window_shown {
                    self.pending_focus_on_show = false;
                    w.set_minimized(false);
                    w.focus_window();
                }
            }
        }
        crate::boot::mark("renderer_async.request_redraw_first");
        // A hidden Win32 window may never receive RedrawRequested, so
        // drive the first frame directly: present to the (hidden)
        // DirectComposition swapchain, and render.rs shows the window
        // only after that present succeeds. If the surface reports
        // occluded, about_to_wait retries on its tick and finally
        // falls back to showing after 1.5s.
        self.render_redraw_frame();
        if !self.window_shown {
            if let Some(ref w) = self.window {
                w.request_redraw();
            }
        }
    }

    /// Show the window exactly once, after the first true glass frame
    /// has presented (or from the about_to_wait fallback).
    pub(super) fn show_window_once(&mut self, reason: &str) {
        if self.window_shown {
            return;
        }
        self.window_shown = true;
        if let Some(ref w) = self.window {
            // Re-assert acrylic/rounding right before show in case DWM
            // dropped them while the window was hidden.
            crate::window_fx::apply_window_rounding(w, 16.0);
            crate::window_fx::apply_window_theme(
                w,
                self.anim.color_scheme == ColorScheme::Dark,
            );
            w.set_visible(true);
            // Re-assert DWM backdrop after show: Win11 may drop
            // DWMSBT_TRANSIENTWINDOW applied while hidden (dead-white).
            crate::window_fx::apply_window_rounding(w, 16.0);
            crate::window_fx::apply_window_theme(
                w,
                self.anim.color_scheme == ColorScheme::Dark,
            );
            w.focus_window();
            if self.pending_focus_on_show {
                self.pending_focus_on_show = false;
                w.set_minimized(false);
                w.focus_window();
            }
            w.request_redraw();
        }
        crate::boot::mark(&format!("window.shown_{reason}"));
        crate::boot::mark_once("t_window_shown");
        log::info!("Window shown ({reason})");
    }

    /// Spawn background pipeline compilation for `gpu` and arm mpv
    /// spawn params. Used by `resumed` and by the DXC->FXC rebuild
    /// in the RendererFailed handler.
    fn spawn_renderer(&mut self, gpu: &GpuContext) {
        let font_proxy = self.event_proxy.clone();
        let font_wake: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            let _ = font_proxy.send_event(UserEvent::Tick);
        });
        let locale = if crate::i18n::is_en() { "en-US" } else { "zh-CN" };
        let theme = self.anim.theme;
        // Pipeline tiering input: Home first screen needs card pipelines
        // on frame one; a file launch defers them to idle prewarm.
        let first_screen_home =
            self.startup_files.is_empty() && self.anim.page == AppPage::Home;
        let device = gpu.device.clone();
        let queue = gpu.queue.clone();
        let target_format = gpu.config.format;
        let hdr_active = gpu.hdr_active;
        let targets = gpu.targets.clone();
        let ready_proxy = self.event_proxy.clone();
        self.renderer_loading = true;
        crate::boot::mark("renderer_async.spawn");
        let spawned = std::thread::Builder::new()
            .name("renderer-init".into())
            .spawn(move || {
                // Error scope is initialization-only (never in the
                // render hot path): capture wgpu validation errors
                // (e.g. DXC rejecting a pipeline) as a value instead of
                // relying only on the fatal-panic path, so
                // RendererFailed/FXC rebuild gets the real error text.
                // LIQUID_WGPU_ERROR_SCOPE=off disables it for A/B timing.
                let error_scope = if std::env::var("LIQUID_WGPU_ERROR_SCOPE")
                    .map(|v| v.eq_ignore_ascii_case("off"))
                    .unwrap_or(false)
                {
                    None
                } else {
                    Some(device.clone().push_error_scope(wgpu::ErrorFilter::Validation))
                };
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    LiquidRenderer::new_parts(
                    device,
                    queue,
                    target_format,
                    hdr_active,
                    targets,
                    locale,
                    Some(font_wake),
                    theme,
                    first_screen_home,
                    )
                }));
                let scope_error = error_scope
                    .and_then(|scope| pollster::block_on(scope.pop()));
                match (result, scope_error) {
                    (Ok(_renderer), Some(err)) => {
                        let _ = ready_proxy.send_event(UserEvent::RendererFailed(format!(
                            "wgpu validation error during renderer init: {err}"
                        )));
                    }
                    (Ok(renderer), None) => {
                        if ready_proxy
                            .send_event(UserEvent::RendererReady(Box::new(renderer)))
                            .is_err()
                        {
                            log::info!("renderer-init: app closed during init, renderer dropped");
                        }
                    }
                    (Err(payload), _) => {
                        let msg = payload
                            .downcast_ref::<&str>()
                            .map(|s| s.to_string())
                            .or_else(|| payload.downcast_ref::<String>().cloned())
                            .unwrap_or_else(|| "unknown panic".to_string());
                        let _ = ready_proxy.send_event(UserEvent::RendererFailed(msg));
                    }
                }
            });
        if let Err(e) = spawned {
            log::error!("renderer-init: failed to spawn thread: {e}");
            self.renderer_loading = false;
            let renderer = LiquidRenderer::new(gpu, locale, None, theme, first_screen_home);
            self.renderer = Some(renderer);
            self.renderer_ready_at = Some(Instant::now());
        }
                // Boot step 3: do NOT initialize libmpv here. The renderer is ready,
        // so request the first true liquid-glass frame immediately and let
        // `spawn_mpv_init` run on a background thread after that frame is
        // presented (with a timed fallback in `about_to_wait` if the first
        // redraw is somehow never delivered, e.g. a fully occluded window).
        let av_opts = MpvAvOptions {
            audio_passthrough: self.config.audio_passthrough,
            audio_exclusive: self.config.audio_exclusive,
            hdr_compute_peak: self.config.hdr_compute_peak,
            hdr_output: gpu.hdr_active,
        };
        self.mpv_spawn_params = Some(MpvSpawnParams {
            vendor_id: gpu.adapter_info.vendor,
            device_id: gpu.adapter_info.device,
            zero_copy_capable: gpu.zero_copy_capable,
            av_opts,
        });
        // mpv spawn fallback is armed in `on_renderer_ready` (after the
        // first frame), not here: the 700ms timer must not fire while
        // pipelines are still compiling on the background thread.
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
                if self.renderer.is_none() {
                    // Arrived before resumed/renderer mount (single-instance
                    // forward during pipeline compilation): queue the files
                    // and remember to focus once the window is shown.
                    if !files.is_empty() {
                        self.startup_files.extend(files);
                    }
                    self.pending_focus_on_show = true;
                    return;
                }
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
            UserEvent::RendererReady(renderer) => {
                self.on_renderer_ready(renderer);
            }
            UserEvent::RendererFailed(err) => {
                // DXC isolation: a side-by-side dxcompiler.dll that
                // rejects a pipeline (e.g. naga HLSL DXC refuses with
                // E_INVALIDARG) must never kill startup. Rebuild the
                // whole GPU context + renderer once on FXC; only a
                // failure there (or a non-DXC failure) exits.
                let dxc_was_active = self.gpu.as_ref().map(|g| g.dxc_active).unwrap_or(false);
                if dxc_was_active && !self.dxc_fallback_tried && !self.closing {
                    self.dxc_fallback_tried = true;
                    log::error!(
                        "Renderer init failed under DXC ({err}); rebuilding GPU+renderer on FXC"
                    );
                    crate::boot::mark("renderer.dxc_fallback_fxc_rebuild");
                    std::env::set_var("WGPU_DX12_COMPILER", "fxc");
                    // Release every old GPU object BEFORE creating the
                    // new context on the same window: mpv/zero-copy
                    // textures, then renderer pipelines, then the
                    // GpuContext itself (its Surface must be gone or
                    // the new create_surface on this HWND can fail /
                    // keep the old DXC swapchain alive).
                    self.mpv = None;
                    self.pending_zero_copy_ring = None;
                    self.has_active_zero_copy_frame = false;
                    self.has_live_video = false;
                    drop(self.renderer.take());
                    drop(self.gpu.take());
                    let window = self.window.clone().expect("window exists on renderer failure");
                    match GpuContext::new(window.clone(), _event_loop, self.config.hdr_output) {
                        Ok(mut gpu) => {
                            let is_dark = self.anim.color_scheme == ColorScheme::Dark;
                            crate::window_fx::apply_window_theme(&window, is_dark);
                            let backdrop_ok = crate::window_fx::apply_window_rounding(&window, 16.0);
                            if !backdrop_ok {
                                log::info!("DWM system backdrop unavailable (Win10 fallback); using opaque aurora background");
                                gpu.transparent_active = false;
                            } else if gpu.transparent_active {
                                gpu.present_initial_transparent_frame();
                            }
                            self.spawn_renderer(&gpu);
                            self.gpu = Some(gpu);
                        }
                        Err(e) => {
                            log::error!("FXC fallback GPU initialization failed: {e}");
                            self.renderer_loading = false;
                            _event_loop.exit();
                        }
                    }
                } else {
                    // Never leave an invisible zombie.
                    log::error!("Renderer initialization failed: {err}");
                    self.renderer_loading = false;
                    _event_loop.exit();
                }
            }
            UserEvent::MpvReady(engine) => {
                self.on_mpv_ready(engine);
            }
            UserEvent::MpvFailed(err) => {
                self.on_mpv_failed(err);
            }
            UserEvent::UpdateChecked { status, silent } => {
                match &status {
                    crate::updater::UpdateStatus::Available(info) => {
                        self.anim.show_toast(if crate::i18n::is_en() {
                            format!("Update v{} available · Check Settings", info.version)
                        } else {
                            format!("发现新版本 v{} · 可前往设置查看", info.version)
                        });
                    }
                    crate::updater::UpdateStatus::UpToDate { current, .. } if !silent => {
                        self.anim.show_toast(if crate::i18n::is_en() {
                            format!("Up to date (v{current})")
                        } else {
                            format!("已是最新版本 (v{current})")
                        });
                    }
                    crate::updater::UpdateStatus::Failed(_) if !silent => {
                        self.anim.show_toast(crate::i18n::tr(
                            "检查更新失败，请检查网络或代理",
                            "Update check failed; check network/proxy",
                        ));
                    }
                    _ => {}
                }
                self.anim.update_status = status;
                if let Some(ref w) = self.window {
                    w.request_redraw();
                }
            }
            UserEvent::FolderPicked(folder) => {
                if self.renderer.is_none() {
                    self.pending_folders.push(folder);
                    self.pending_focus_on_show = true;
                    return;
                }
                if let Some(idx) = self.library.add_folder_shallow(&folder) {
                    self.anim.select_carousel(idx, self.library.items.len());
                    let msg = if crate::i18n::is_en() {
                        format!("Imported folder ({} items)", self.library.items.len())
                    } else {
                        format!("已导入文件夹，共 {} 项", self.library.items.len())
                    };
                    self.anim.show_toast(msg);
                } else {
                    self.anim.show_toast(crate::i18n::tr("该目录未找到音视频文件", "No media files found"));
                }
                if let Some(ref w) = self.window {
                    w.request_redraw();
                }
            }
        }
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        crate::boot::mark("resumed.enter");
        let _bt_all=Instant::now();
        let _bt=Instant::now();
        if self.window.is_some() {
            return;
        }

        let icon = load_app_icon();
        crate::boot::span("resumed.icon_decode",_bt); let _bt=Instant::now();
        let mut attrs = Window::default_attributes()
            .with_title("LiquidPlayer")
            .with_decorations(false)
            .with_transparent(true)
            .with_inner_size(LogicalSize::new(1180.0, 720.0))
            .with_min_inner_size(LogicalSize::new(720.0, 460.0))
            .with_window_icon(icon.clone());

        #[cfg(target_os = "windows")]
        {
            use winit::platform::windows::{
                BackdropType, CornerPreference, WindowAttributesExtWindows,
            };
            attrs = attrs
                .with_taskbar_icon(icon)
                .with_no_redirection_bitmap(true)
                .with_system_backdrop(BackdropType::TransientWindow)
                .with_corner_preference(CornerPreference::Round);
        }

        let window = match event_loop.create_window(attrs) {
            Ok(w) => Arc::new(w),
            Err(e) => {
                log::error!("Failed to create window: {e}");
                event_loop.exit();
                return;
            }
        };

        let is_dark = self.anim.color_scheme == ColorScheme::Dark;
        // Apply immersive dark mode BEFORE backdrop/rounding so Win11 never flashes a light sheet.
        crate::window_fx::apply_window_theme(&window, is_dark);
        let _ = crate::window_fx::apply_window_rounding(&window, 16.0);

        crate::boot::span("resumed.window_create",_bt); let _bt=Instant::now();
        let mut gpu = match GpuContext::new(Arc::clone(&window), event_loop, self.config.hdr_output) {
            Ok(ctx) => ctx,
            Err(e) => {
                log::error!("GPU initialization failed: {e}");
                event_loop.exit();
                return;
            }
        };

        crate::boot::span("resumed.gpu_context_total",_bt); let _bt=Instant::now();
        // Re-assert official DWM attributes after DirectComposition swapchain creation
        // on the visible window (matching v1.0.0 behaviour so Win11 Acrylic stays live).
        crate::window_fx::apply_window_theme(&window, is_dark);
        let backdrop_ok = crate::window_fx::apply_window_rounding(&window, 16.0);
        if !backdrop_ok {
            log::info!("DWM system backdrop unavailable (Win10 fallback); using opaque aurora background");
            gpu.transparent_active = false;
        } else if gpu.transparent_active {
            gpu.present_initial_transparent_frame();
        }
        self.window_shown = true;
        crate::boot::mark("window.shown_initial_acrylic");
        crate::boot::mark_once("t_window_shown");
        crate::boot::span("resumed.dwm_acrylic_rounding",_bt); let _bt=Instant::now();
        // White-window C: compile every pipeline on a background thread
        // from cloneable wgpu Device/Queue handles. `resumed` returns
        // immediately so the main thread keeps pumping messages (the
        // hidden window can never be dragged into a "not responding"
        // ghost); `UserEvent::RendererReady` mounts the renderer and
        // the first presented frame triggers the show.
        self.spawn_renderer(&gpu);
        crate::boot::span("resumed.renderer_spawned",_bt); let _bt=Instant::now();
        crate::boot::span("resumed.mpv_deferred",_bt);

        self.window = Some(window);
        self.gpu = Some(gpu);
        self.mpv = None;
        crate::boot::span("resumed.total_hidden_window_pumping",_bt_all);
        // Startup files are opened in `on_renderer_ready` so the very
        // first presented (and first visible) frame is already the
        // Playing page for a file launch.
        if self.renderer.is_some() {
            // Synchronous fallback path (thread spawn failed).
            self.on_renderer_ready_mounted();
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
                self.closing = true;
                self.stop_preview();
                self.save_current_progress();
                self.persist_volume_if_needed();
                self.library.save();
                event_loop.exit();
            }

            WindowEvent::Focused(focused) => {
                self.window_focused = focused;
                if focused {
                    self.next_unfocused_flow_at = None;
                    if let Some(ref w) = self.window {
                        w.request_redraw();
                    }
                }
            }

            WindowEvent::Occluded(occluded) => {
                self.window_occluded = occluded;
                if !occluded {
                    if let Some(ref w) = self.window {
                        w.request_redraw();
                    }
                }
            }

            WindowEvent::Resized(new_size) => {
                // Zero-size (minimized) events never configure the
                // surface; a resize landing while pipelines compile
                // still updates the GPU context so the mounted
                // renderer binds current-size targets.
                if new_size.width > 0 && new_size.height > 0 {
                    if let Some(ref mut gpu) = self.gpu {
                        if gpu.resize(new_size.width, new_size.height) {
                            if let Some(ref mut renderer) = self.renderer {
                                renderer.notify_resized(gpu);
                            }
                        }
                    }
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
                    self.anim.show_toast(crate::i18n::tr("不支持的文件格式", "Unsupported file format"));
                }
            }

            WindowEvent::CursorMoved {
                position: PhysicalPosition { x, y },
                ..
            } => {
                let prev_mouse = self.mouse_pos;
                self.mouse_pos = [x as f32, y as f32];
                let moved_dist = ((self.mouse_pos[0] - prev_mouse[0]).powi(2)
                    + (self.mouse_pos[1] - prev_mouse[1]).powi(2))
                .sqrt();
                if moved_dist < 2.0 {
                    // Ignore spurious Windows WM_MOUSEMOVE jitter (e.g. when hiding cursor)
                    return;
                }
                self.wake_chrome_on_activity();

                if self.anim.dragging_seek {
                    self.update_seek_from_mouse(false);
                } else if let Some(sw) = self.anim.dragging_switch {
                    self.anim.switch_drag_moved += moved_dist;
                    let track_rect = match sw {
                        WidgetId::TopModeEfficiency | WidgetId::TopModeVinyl => {
                            self.anim.mode_switch_rect
                        }
                        WidgetId::SettingsTabGeneral | WidgetId::SettingsTabAbout => {
                            self.anim.settings_tab_rect
                        }
                        _ => self
                            .last_ui
                            .as_ref()
                            .and_then(|u| u.hits.iter().find(|h| h.id == sw).map(|h| h.rect)),
                    };
                    if let Some(rect) = track_rect {
                        let ratio = ((self.mouse_pos[0] - rect.x) / rect.w.max(1.0)).clamp(0.0, 1.0);
                        self.anim.set_switch_drag(sw, ratio);
                    }
                } else if self.anim.dragging_glass_opacity {
                    self.update_glass_opacity_from_mouse();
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
                button: MouseButton::Right,
                ..
            } => {
                self.wake_chrome_on_activity();
                if self.anim.page == AppPage::Home
                    && self.anim.home_style == HomeStyle::Efficiency
                    && !self.anim.settings_open
                    && !self.anim.drawer_open
                    && !self.anim.info_modal_open
                {
                    match self.hit_test_widget(self.mouse_pos[0], self.mouse_pos[1]) {
                        Some(WidgetId::GridCard(idx)) if idx < self.library.items.len() => {
                            self.anim.open_context_menu(idx, self.mouse_pos);
                        }
                        _ => self.anim.close_context_menu(),
                    }
                } else {
                    self.anim.close_context_menu();
                }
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
                self.anim.press_drag_origin = self.mouse_pos;
                if hit.map(|w| w.is_draggable_switch()).unwrap_or(false) {
                    self.anim.dragging_switch = hit;
                    self.anim.switch_drag_moved = 0.0;
                }

                match hit {
                    Some(WidgetId::SeekBar) => {
                        self.anim.dragging_seek = true;
                        self.update_seek_from_mouse(true);
                        return;
                    }
                    Some(WidgetId::SetGlassOpacityBar) => {
                        self.anim.dragging_glass_opacity = true;
                        self.update_glass_opacity_from_mouse();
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
                if self.anim.dragging_glass_opacity {
                    self.anim.dragging_glass_opacity = false;
                    self.anim.glass_opacity_vel_x = 0.0;
                    self.config.save();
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
                let mut was_switch_scrub = false;
                if let Some(sw) = self.anim.dragging_switch.take() {
                    if self.anim.switch_drag_moved > 5.0 {
                        was_switch_scrub = true;
                        self.commit_dragged_switch(sw, event_loop);
                    }
                }
                if !was_carousel_drag && !was_switch_scrub {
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
                self.last_wheel_instant = Some(Instant::now());
                let dpi = self
                    .window
                    .as_ref()
                    .map(|w| w.scale_factor() as f32)
                    .unwrap_or(1.0)
                    .clamp(1.0, 2.5);
                let (is_pixel, raw_scroll) = match delta {
                    MouseScrollDelta::LineDelta(dx, dy) => (
                        false,
                        if dx.abs() > dy.abs() { -dx } else { dy },
                    ),
                    MouseScrollDelta::PixelDelta(pos) => (
                        true,
                        (if pos.x.abs() > pos.y.abs() { -pos.x } else { pos.y }) as f32,
                    ),
                };
                let steps = if is_pixel { raw_scroll / (48.0 * dpi) } else { raw_scroll };

                self.anim.close_context_menu();
                if self.anim.settings_open {
                    if is_pixel {
                        let next = (self.anim.settings_scroll.value - raw_scroll)
                            .clamp(0.0, self.anim.settings_max_scroll);
                        self.anim.settings_scroll.snap(next);
                    } else {
                        let next = (self.anim.settings_scroll.target - raw_scroll * 92.0 * dpi)
                            .clamp(0.0, self.anim.settings_max_scroll);
                        self.anim.settings_scroll.launch_to(
                            next,
                            liquid_glass::SpringConfig::SCROLL,
                            0.55,
                        );
                    }
                } else if self.anim.drawer_open {
                    if is_pixel {
                        let next = (self.anim.drawer_scroll.value - raw_scroll)
                            .clamp(0.0, self.anim.drawer_max_scroll);
                        self.anim.drawer_scroll.snap(next);
                    } else {
                        let next = (self.anim.drawer_scroll.target - raw_scroll * 92.0 * dpi)
                            .clamp(0.0, self.anim.drawer_max_scroll);
                        self.anim.drawer_scroll.launch_to(
                            next,
                            liquid_glass::SpringConfig::SCROLL,
                            0.55,
                        );
                    }
                } else if self.anim.info_modal_open {
                    // Block scrolling behind centered media details modal
                } else if self.anim.page == AppPage::Home {
                    match self.anim.home_style {
                        HomeStyle::Efficiency => {
                            if is_pixel {
                                let next = (self.anim.grid_scroll.value - raw_scroll)
                                    .clamp(0.0, self.anim.grid_max_scroll);
                                self.anim.grid_scroll.snap(next);
                            } else {
                                let next = (self.anim.grid_scroll.target - raw_scroll * 132.0 * dpi)
                                    .clamp(0.0, self.anim.grid_max_scroll);
                                self.anim.grid_scroll.launch_to(
                                    next,
                                    liquid_glass::SpringConfig::SCROLL,
                                    0.55,
                                );
                            }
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
                } else if self.anim.page == AppPage::Playing {
                    self.adjust_volume_ui((steps as f64) * 5.0);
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
                            self.toggle_pause_ui();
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
                        if self.anim.ctx_menu_open {
                            self.anim.close_context_menu();
                        } else if self.anim.info_modal_open {
                            self.anim.close_media_info();
                        } else if self.anim.settings_open {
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
                            self.seek_relative_ui(-5.0);
                        } else if self.anim.selected_idx > 0 {
                            self.anim.select_carousel(
                                self.anim.selected_idx - 1,
                                self.library.items.len(),
                            );
                        }
                    }
                    KeyCode::ArrowRight => {
                        if self.anim.page == AppPage::Playing {
                            self.seek_relative_ui(5.0);
                        } else {
                            let n = self.library.items.len();
                            if self.anim.selected_idx + 1 < n {
                                self.anim.select_carousel(self.anim.selected_idx + 1, n);
                            }
                        }
                    }
                    KeyCode::ArrowUp => {
                        self.adjust_volume_ui(5.0);
                    }
                    KeyCode::ArrowDown => {
                        self.adjust_volume_ui(-5.0);
                    }
                    _ => {}
                }

                if let Some(ref w) = self.window {
                    w.request_redraw();
                }
            }

            WindowEvent::RedrawRequested => {
                self.render_redraw_frame();
            }

            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let now = Instant::now();
        let preview_pending =
            self.preview.candidate_idx.is_some() || self.preview.active_idx.is_some();
        if self.mpv_state == MpvState::NotStarted {
            if let Some(at) = self.mpv_spawn_fallback_at {
                if now >= at {
                    self.spawn_mpv_init();
                }
            }
        }
        // White-window fallback: if the first frame somehow never
        // presents (fully occluded surface), show anyway shortly after
        // the renderer mounts rather than staying invisible forever.
        if !self.window_shown && self.renderer.is_some() {
            if let Some(at) = self.renderer_ready_at {
                if now.duration_since(at) >= Duration::from_millis(1500) {
                    self.show_window_once("fallback_timeout");
                }
            }
        }
        // Deferred silent multi-source update check (3.5s after boot, never during smoke tests)
        if self.window_shown
            && !self.auto_update_checked
            && self.config.auto_check_updates
            && self.smoke_exit_after_ms.is_none()
        {
            if now.duration_since(self.boot_instant) >= Duration::from_millis(3500) {
                self.auto_update_checked = true;
                self.trigger_update_check(true);
            }
        }
        // Deferred font scan, Home-only fallback: with no video launch
        // there is no first-video trigger, so start it after a long
        // shown idle (8s) instead of competing with startup. A video
        // launch starts it in render.rs right after first video present.
        if self.window_shown && self.anim.page == AppPage::Home {
            if let Some(at) = self.renderer_ready_at {
                if now.duration_since(at) >= Duration::from_secs(8) {
                    if let Some(ref mut renderer) = self.renderer {
                        renderer.start_font_backfill("home_idle_8s");
                    }
                }
            }
        }
        let need_tick = self.renderer_loading
            || !self.window_shown
            || (self.demo_home_cycles > 0 && self.demo_cycles_done < self.demo_home_cycles)
            || self.anim.page == AppPage::Playing
            || self.mpv_state == MpvState::Loading
            || self.library.pending_thumb_count() > 0
            || preview_pending
            || self
                .renderer
                .as_ref()
                .map(|r| r.font_backfill_pending() || r.deferred_prewarm_pending())
                .unwrap_or(false);
        let tick_ms = if preview_pending || !self.window_shown { 100 } else { 250 };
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

        if self.mpv_state == MpvState::NotStarted {
            if let Some(at) = self.mpv_spawn_fallback_at {
                if at > now {
                    wake_at = Some(match wake_at {
                        Some(w) if w < at => w,
                        _ => at,
                    });
                }
            }
        }

        if need_tick {
            let next_tick = self.last_fallback_tick + Duration::from_millis(tick_ms);
            if now >= next_tick {
                self.last_fallback_tick = now;
                if !self.window_shown && self.renderer.is_some() {
                    // Hidden window: RedrawRequested may not arrive;
                    // retry the direct first-frame present on the tick.
                    self.render_redraw_frame();
                }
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

        // Home flow (user decision: smoothest first, no power saving,
        // no artificial frame cap): while Home is shown and not
        // occluded/minimized, redraw every frame so the time-driven
        // ambient aurora + acrylic light field actually flow. The
        // swapchain is AutoVsync/Fifo, so this runs at panel rate
        // (e.g. 120Hz) without tearing. Playing page is excluded:
        // video frames drive redraws there, flow must not steal it.
        let window_live = self
            .window
            .as_ref()
            .map(|w| {
                let s = w.inner_size();
                s.width > 0 && s.height > 0 && !w.is_minimized().unwrap_or(false)
            })
            .unwrap_or(false);
        let home_flow = self.window_shown
            && !self.window_occluded
            && !self.closing
            && self.renderer.is_some()
            && self.anim.page == AppPage::Home
            && window_live;
        // Focused Home flow is driven by the conditional request_redraw
        // at the end of RedrawRequested (VSync-paced, no Poll busy-spin).
        // Unfocused Home flow降频 to a 100ms tick so the light field
        // still moves without burning a core behind other windows.
        if home_flow && !self.window_focused {
            match self.next_unfocused_flow_at {
                Some(at) if now < at => {
                    wake_at = Some(match wake_at {
                        Some(w) if w < at => w,
                        _ => at,
                    });
                }
                _ => {
                    self.next_unfocused_flow_at =
                        Some(now + Duration::from_millis(100));
                    if let Some(ref w) = self.window {
                        w.request_redraw();
                    }
                    let at = now + Duration::from_millis(100);
                    wake_at = Some(match wake_at {
                        Some(w) if w < at => w,
                        _ => at,
                    });
                }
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

