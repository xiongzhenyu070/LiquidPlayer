//! Safe, decoupled libmpv playback bridge.
//! - Primary Path (Zero-Copy): `libmpv` `gpu-next` (`libplacebo`) with `D3D11VA` native hardware
//!   decode (supports up to 8K HEVC 12-bit / Dolby Vision / HDR10+ dynamic tone-mapping) rendering
//!   directly into a triple-buffered shared D3D11 VRAM ring imported into Vulkan via
//!   `VK_KHR_external_memory_win32` with ZERO CPU pixel copy.
//! - Fallback Path (SW): `hwdec=auto-copy` + `MPV_RENDER_API_TYPE_SW` 256-byte row-aligned upload.

pub mod d3d11_interop;
pub mod ffi;

use d3d11_interop::{D3D11Interop, SharedD3D11Ring, SharedPixelFormat};
use ffi::*;
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::path::Path;
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use windows::core::Interface;

/// Align `val` upward to a power-of-two `align`.
pub const fn align_up(val: usize, align: usize) -> usize {
    (val + align - 1) & !(align - 1)
}

#[derive(Debug, Clone)]
pub struct ZeroCopyRingHandles {
    pub width: u32,
    pub height: u32,
    pub format: SharedPixelFormat,
    pub nt_handles: [isize; 3],
}

#[derive(Debug, Clone)]
pub struct PlaybackState {
    pub media_title: String,
    pub file_path: String,
    pub time_pos: f64,
    pub duration: f64,
    pub paused: bool,
    pub muted: bool,
    pub volume: f64,
    pub speed: f64,
    pub video_w: u32,
    pub video_h: u32,
    pub has_video: bool,
    pub eof_reached: bool,
    pub aid_label: String,
    pub sid_label: String,
    pub hwdec_current: String,
    pub video_codec: String,
    pub pixel_format: String,
    pub gamma: String,
    pub primaries: String,
    pub fps: f64,
    pub zero_copy_active: bool,
}

impl Default for PlaybackState {
    fn default() -> Self {
        Self {
            media_title: String::new(),
            file_path: String::new(),
            time_pos: 0.0,
            duration: 0.0,
            paused: true,
            muted: false,
            volume: 80.0,
            speed: 1.0,
            video_w: 1920,
            video_h: 1080,
            has_video: false,
            eof_reached: false,
            aid_label: "默认".to_string(),
            sid_label: "默认".to_string(),
            hwdec_current: String::new(),
            video_codec: String::new(),
            pixel_format: String::new(),
            gamma: String::new(),
            primaries: String::new(),
            fps: 0.0,
            zero_copy_active: false,
        }
    }
}

impl PlaybackState {
    /// Formats a concise live technical badge for the top Glass bar (e.g. `4K · HEVC · 12bit · HDR10/PQ · D3D11VA`).
    pub fn tech_badge(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if self.video_w >= 7000 {
            parts.push("8K".to_string());
        } else if self.video_w >= 3800 {
            parts.push("4K".to_string());
        } else if self.video_w >= 1900 {
            parts.push("1080P".to_string());
        } else if self.video_w > 0 {
            parts.push(format!("{}x{}", self.video_w, self.video_h));
        }
        if self.fps >= 100.0 {
            parts.push(format!("{:.0}Hz", self.fps));
        } else if self.fps >= 48.0 {
            parts.push(format!("{:.0}fps", self.fps));
        }
        if !self.video_codec.is_empty() {
            let c = self.video_codec.to_uppercase();
            let short_codec = if c.contains("HEVC") || c.contains("H.265") || c.contains("H265") {
                "H.265".to_string()
            } else if c.contains("H.264") || c.contains("AVC") || c.contains("H264") {
                "H.264".to_string()
            } else if c.contains("AV1") {
                "AV1".to_string()
            } else if c.contains("VP9") {
                "VP9".to_string()
            } else if c.contains("VP8") {
                "VP8".to_string()
            } else {
                c.split_whitespace().next().unwrap_or("").chars().take(8).collect()
            };
            if !short_codec.is_empty() {
                parts.push(short_codec);
            }
        }
        let pf = self.pixel_format.to_ascii_lowercase();
        if pf.contains("12") || pf.contains("p012") {
            parts.push("12bit".to_string());
        } else if pf.contains("10") || pf.contains("p010") {
            parts.push("10bit".to_string());
        }
        let gm = self.gamma.to_ascii_lowercase();
        if gm.contains("dolby") || gm.contains("dovi") {
            parts.push("杜比(SDR)".to_string());
        } else if gm.contains("pq") || gm.contains("st2084") {
            parts.push("HDR10(SDR)".to_string());
        } else if gm.contains("hlg") {
            parts.push("HLG(SDR)".to_string());
        }
        if !self.hwdec_current.is_empty() && self.hwdec_current != "no" {
            let hw = if self.hwdec_current.eq_ignore_ascii_case("d3d11va") {
                "D3D11硬解".to_string()
            } else {
                format!("{}硬解", self.hwdec_current)
            };
            parts.push(hw);
        } else if self.has_video {
            parts.push("软解".to_string());
        }
        if self.zero_copy_active {
            parts.push("零拷贝".to_string());
        }
        parts.join(" · ")
    }
}

pub struct DecodedFrame {
    pub generation: u64,
    pub width: u32,
    pub height: u32,
    pub padded_bytes_per_row: u32,
    pub pixels: Vec<u8>,
    pub primary_rgb: [f32; 3],
    pub secondary_rgb: [f32; 3],
}

struct WakeSignal {
    pending: Mutex<bool>,
    cvar: Condvar,
}

impl WakeSignal {
    fn new() -> Self {
        Self {
            pending: Mutex::new(false),
            cvar: Condvar::new(),
        }
    }

    fn notify(&self) {
        if let Ok(mut g) = self.pending.lock() {
            *g = true;
            self.cvar.notify_one();
        }
    }

    fn wait_timeout(&self, dur: Duration) -> bool {
        let Ok(mut g) = self.pending.lock() else {
            return false;
        };
        if !*g {
            let Ok((guard, _)) = self.cvar.wait_timeout(g, dur) else {
                return false;
            };
            g = guard;
        }
        let was_set = *g;
        *g = false;
        was_set
    }
}

unsafe extern "C" fn on_mpv_render_update(ctx: *mut c_void) {
    if !ctx.is_null() {
        let sig = &*(ctx as *const WakeSignal);
        sig.notify();
    }
}

struct RawHandlePtr(*mut mpv_handle);
unsafe impl Send for RawHandlePtr {}
unsafe impl Sync for RawHandlePtr {}

struct RawRenderPtr(*mut mpv_render_context);
unsafe impl Send for RawRenderPtr {}
unsafe impl Sync for RawRenderPtr {}

pub struct MpvEngine {
    api: Arc<MpvApi>,
    handle: RawHandlePtr,
    render_ctx: RawRenderPtr,
    d3d11_interop: Option<Arc<D3D11Interop>>,
    d3d11_ring: Arc<Mutex<Option<Arc<SharedD3D11Ring>>>>,
    retired_rings: Vec<Arc<SharedD3D11Ring>>,
    ready_slot: Arc<AtomicUsize>,
    ring_ready_for_display: Arc<AtomicBool>,
    is_zero_copy: bool,
    wake_signal: Arc<WakeSignal>,
    wake_raw_ptr: *const WakeSignal,
    running: Arc<AtomicBool>,
    state: Arc<Mutex<PlaybackState>>,
    latest_frame: Arc<Mutex<Option<Arc<DecodedFrame>>>>,
    frame_gen: Arc<AtomicU64>,
    render_count: Arc<AtomicU64>,
    render_total_us: Arc<AtomicU64>,
    render_thread: Option<JoinHandle<()>>,
    event_thread: Option<JoinHandle<()>>,
}

impl MpvEngine {
    #[allow(dead_code)]
    pub fn new() -> Result<Self, String> {
        Self::new_with_gpu(0, 0, false, None)
    }

    pub fn new_with_gpu(
        vendor_id: u32,
        device_id: u32,
        allow_d3d11_zero_copy: bool,
        on_frame_ready: Option<Arc<dyn Fn() + Send + Sync>>,
    ) -> Result<Self, String> {
        let api = Arc::new(MpvApi::load()?);
        log::info!(
            "Loaded libmpv-2.dll from {} (API version 0x{:x})",
            api.loaded_path.display(),
            unsafe { (api.client_api_version)() }
        );

        let handle = unsafe { (api.create)() };
        if handle.is_null() {
            return Err("mpv_create() returned NULL".to_string());
        }

        let mut d3d11_interop: Option<Arc<D3D11Interop>> = None;
        if allow_d3d11_zero_copy {
            match D3D11Interop::new_matching_adapter(vendor_id, device_id) {
                Ok(interop) => {
                    log::info!(
                        "Initialized matched D3D11 interop adapter: {}",
                        interop.adapter_desc
                    );
                    d3d11_interop = Some(Arc::new(interop));
                }
                Err(e) => {
                    log::warn!("D3D11 zero-copy unavailable ({e}), falling back to SW path");
                }
            }
        }

        // Configure high-end playback, HDR10+ / Dolby Vision tone-mapping & hardware decoding
        Self::set_opt_str(&api, handle, "vo", "libmpv")?;
        let hwdec_list = if d3d11_interop.is_some() {
            "d3d11va,d3d11va-copy"
        } else {
            "auto-copy"
        };
        let _ = Self::set_opt_str(&api, handle, "hwdec", hwdec_list);
        let _ = Self::set_opt_str(&api, handle, "vd-lavc-dr", "yes");
        let _ = Self::set_opt_str(&api, handle, "vd-lavc-threads", "0");
        let _ = Self::set_opt_str(&api, handle, "keep-open", "yes");
        let _ = Self::set_opt_str(&api, handle, "keepaspect", "no");
        let _ = Self::set_opt_str(&api, handle, "idle", "yes");
        let _ = Self::set_opt_str(&api, handle, "audio-pitch-correction", "yes");
        let _ = Self::set_opt_str(&api, handle, "sub-auto", "fuzzy");
        let _ = Self::set_opt_str(&api, handle, "video-timing-offset", "0");
        let _ = Self::set_opt_str(&api, handle, "volume", "80");

        // Fast iGPU-friendly gpu-next preset with HDR10+ / Dolby Vision & perceptual wide-gamut tone-mapping
        let _ = Self::set_opt_str(&api, handle, "profile", "fast");
        let _ = Self::set_opt_str(&api, handle, "scale", "bilinear");
        let _ = Self::set_opt_str(&api, handle, "dscale", "bilinear");
        let _ = Self::set_opt_str(&api, handle, "cscale", "bilinear");
        let _ = Self::set_opt_str(&api, handle, "correct-downscaling", "no");
        let _ = Self::set_opt_str(&api, handle, "linear-downscaling", "no");
        let _ = Self::set_opt_str(&api, handle, "sigmoid-upscaling", "no");
        let _ = Self::set_opt_str(&api, handle, "deband", "no");
        let _ = Self::set_opt_str(&api, handle, "dither-depth", "no");
        let _ = Self::set_opt_str(&api, handle, "dolbyvision", "yes");
        let _ = Self::set_opt_str(&api, handle, "hdr-compute-peak", "no");
        let _ = Self::set_opt_str(&api, handle, "tone-mapping", "spline");
        let _ = Self::set_opt_str(&api, handle, "gamut-mapping-mode", "perceptual");
        // NOTE: do NOT force `target-trc`. `target-trc=srgb` made libplacebo emit red/green
        // speckle noise in dark regions of BT.709 limited-range HEVC (verified by render readback:
        // ~20k bad px/frame forced vs 0 with auto). Leaving it on `auto` is clean.
        let _ = Self::set_opt_str(&api, handle, "target-prim", "bt.709");

        let rc = unsafe { (api.initialize)(handle) };
        if rc < 0 {
            unsafe { (api.terminate_destroy)(handle) };
            return Err(format!("mpv_initialize failed: {}", Self::err_str(&api, rc)));
        }
        if let Ok(lvl) = CString::new("warn") {
            unsafe {
                (api.request_log_messages)(handle, lvl.as_ptr());
            }
        }

        // Try Zero-Copy D3D11 + gpu-next render context first, fall back cleanly to SW if unsupported
        let mut render_ctx: *mut mpv_render_context = ptr::null_mut();
        let mut is_zero_copy = false;

        if let Some(ref interop) = d3d11_interop {
            let api_d3d11 = CString::new("d3d11").unwrap();
            let renderer_gpu_next = CString::new("gpu-next").unwrap();
            let mut d3d11_init = mpv_d3d11_init_params {
                device: interop.raw_device_ptr(),
            };
            let mut adv: c_int = 1;
            let mut d3d_params = [
                mpv_render_param {
                    param_type: MPV_RENDER_PARAM_API_TYPE,
                    data: api_d3d11.as_ptr() as *mut c_void,
                },
                mpv_render_param {
                    param_type: MPV_RENDER_PARAM_D3D11_INIT_PARAMS,
                    data: (&mut d3d11_init as *mut mpv_d3d11_init_params) as *mut c_void,
                },
                mpv_render_param {
                    param_type: MPV_RENDER_PARAM_RENDERER,
                    data: renderer_gpu_next.as_ptr() as *mut c_void,
                },
                mpv_render_param {
                    param_type: MPV_RENDER_PARAM_ADVANCED_CONTROL,
                    data: (&mut adv as *mut c_int) as *mut c_void,
                },
                mpv_render_param {
                    param_type: MPV_RENDER_PARAM_INVALID,
                    data: ptr::null_mut(),
                },
            ];
            let d3d_rc = unsafe {
                (api.render_context_create)(&mut render_ctx, handle, d3d_params.as_mut_ptr())
            };
            if d3d_rc >= 0 && !render_ctx.is_null() {
                is_zero_copy = true;
                log::info!(
                    "Activated ZERO-COPY libmpv [d3d11 + gpu-next] pipeline (Dolby Vision & HDR10+ ready)"
                );
            } else {
                log::warn!(
                    "mpv_render_context_create(d3d11) returned {}, falling back to SW",
                    Self::err_str(&api, d3d_rc)
                );
                render_ctx = ptr::null_mut();
            }
        }

        if !is_zero_copy {
            let _ = Self::set_opt_str(&api, handle, "profile", "sw-fast");
            let api_sw = CString::new("sw").unwrap();
            let mut sw_params = [
                mpv_render_param {
                    param_type: MPV_RENDER_PARAM_API_TYPE,
                    data: api_sw.as_ptr() as *mut c_void,
                },
                mpv_render_param {
                    param_type: MPV_RENDER_PARAM_INVALID,
                    data: ptr::null_mut(),
                },
            ];
            let sw_rc = unsafe {
                (api.render_context_create)(&mut render_ctx, handle, sw_params.as_mut_ptr())
            };
            if sw_rc < 0 || render_ctx.is_null() {
                unsafe { (api.terminate_destroy)(handle) };
                return Err(format!(
                    "mpv_render_context_create(sw) failed: {}",
                    Self::err_str(&api, sw_rc)
                ));
            }
            d3d11_interop = None;
        }

        // Observe playback & media codec/HDR properties
        Self::observe(&api, handle, 1, "time-pos", MPV_FORMAT_DOUBLE);
        Self::observe(&api, handle, 2, "duration", MPV_FORMAT_DOUBLE);
        Self::observe(&api, handle, 3, "pause", MPV_FORMAT_FLAG);
        Self::observe(&api, handle, 4, "eof-reached", MPV_FORMAT_FLAG);
        Self::observe(&api, handle, 5, "volume", MPV_FORMAT_DOUBLE);
        Self::observe(&api, handle, 6, "speed", MPV_FORMAT_DOUBLE);
        Self::observe(&api, handle, 7, "mute", MPV_FORMAT_FLAG);
        Self::observe(&api, handle, 8, "video-params/w", MPV_FORMAT_INT64);
        Self::observe(&api, handle, 9, "video-params/h", MPV_FORMAT_INT64);
        Self::observe(&api, handle, 10, "media-title", MPV_FORMAT_STRING);
        Self::observe(&api, handle, 11, "hwdec-current", MPV_FORMAT_STRING);
        Self::observe(&api, handle, 12, "video-codec", MPV_FORMAT_STRING);
        Self::observe(&api, handle, 13, "video-params/pixelformat", MPV_FORMAT_STRING);
        Self::observe(&api, handle, 14, "video-params/gamma", MPV_FORMAT_STRING);
        Self::observe(&api, handle, 15, "video-params/primaries", MPV_FORMAT_STRING);
        Self::observe(&api, handle, 16, "container-fps", MPV_FORMAT_DOUBLE);
        Self::observe(&api, handle, 17, "dwidth", MPV_FORMAT_INT64);
        Self::observe(&api, handle, 18, "dheight", MPV_FORMAT_INT64);

        let wake_signal = Arc::new(WakeSignal::new());
        let wake_raw_ptr = Arc::as_ptr(&wake_signal);
        unsafe {
            (api.render_context_set_update_callback)(
                render_ctx,
                Some(on_mpv_render_update),
                wake_raw_ptr as *mut c_void,
            );
        }

        let running = Arc::new(AtomicBool::new(true));
        let mut init_state = PlaybackState::default();
        init_state.zero_copy_active = is_zero_copy;
        let state = Arc::new(Mutex::new(init_state));
        let latest_frame = Arc::new(Mutex::new(None));
        let frame_gen = Arc::new(AtomicU64::new(0));
        let render_count = Arc::new(AtomicU64::new(0));
        let render_total_us = Arc::new(AtomicU64::new(0));
        let d3d11_ring = Arc::new(Mutex::new(None));
        let ready_slot = Arc::new(AtomicUsize::new(0));
        let ring_ready_for_display = Arc::new(AtomicBool::new(false));

        let r_api = Arc::clone(&api);
        let r_ctx = RawRenderPtr(render_ctx);
        let r_wake = Arc::clone(&wake_signal);
        let r_run = Arc::clone(&running);
        let r_state = Arc::clone(&state);
        let r_frame = Arc::clone(&latest_frame);
        let r_gen = Arc::clone(&frame_gen);
        let r_cnt = Arc::clone(&render_count);
        let r_us = Arc::clone(&render_total_us);
        let r_interop = d3d11_interop.clone();
        let r_ring = Arc::clone(&d3d11_ring);
        let r_slot = Arc::clone(&ready_slot);
        let r_ring_ready = Arc::clone(&ring_ready_for_display);
        let r_cb = on_frame_ready;

        let render_thread = thread::Builder::new()
            .name("mpv-frame-worker".to_string())
            .spawn(move || {
                Self::frame_worker_loop(
                    r_api,
                    r_ctx,
                    r_wake,
                    r_run,
                    r_state,
                    r_frame,
                    r_gen,
                    r_cnt,
                    r_us,
                    r_interop,
                    r_ring,
                    r_slot,
                    r_ring_ready,
                    r_cb,
                );
            })
            .map_err(|e| format!("spawn mpv-frame-worker failed: {e}"))?;

        let e_api = Arc::clone(&api);
        let e_handle = RawHandlePtr(handle);
        let e_run = Arc::clone(&running);
        let e_state = Arc::clone(&state);

        let event_thread = thread::Builder::new()
            .name("mpv-event-worker".to_string())
            .spawn(move || {
                Self::event_worker_loop(e_api, e_handle, e_run, e_state);
            })
            .map_err(|e| format!("spawn mpv-event-worker failed: {e}"))?;

        Ok(Self {
            api,
            handle: RawHandlePtr(handle),
            render_ctx: RawRenderPtr(render_ctx),
            d3d11_interop,
            d3d11_ring,
            retired_rings: Vec::new(),
            ready_slot,
            ring_ready_for_display,
            is_zero_copy,
            wake_signal,
            wake_raw_ptr,
            running,
            state,
            latest_frame,
            frame_gen,
            render_count,
            render_total_us,
            render_thread: Some(render_thread),
            event_thread: Some(event_thread),
        })
    }

    pub fn is_zero_copy(&self) -> bool {
        self.is_zero_copy
    }

    /// Reallocates the triple-buffered D3D11 shared NT-handle ring for zero-copy Vulkan presentation.
    pub fn resize_zero_copy_target(
        &mut self,
        width: u32,
        height: u32,
    ) -> Result<Option<ZeroCopyRingHandles>, String> {
        let Some(ref interop) = self.d3d11_interop else {
            return Ok(None);
        };
        let w = width.clamp(128, 7680);
        let h = height.clamp(128, 4320);

        if let Ok(guard) = self.d3d11_ring.lock() {
            if let Some(ref existing) = *guard {
                if existing.width == w && existing.height == h {
                    return Ok(None);
                }
            }
        }

        let ring = Arc::new(interop.allocate_shared_ring(w, h)?);
        let handles = ZeroCopyRingHandles {
            width: ring.width,
            height: ring.height,
            format: ring.format,
            nt_handles: [
                ring.slots[0].nt_handle,
                ring.slots[1].nt_handle,
                ring.slots[2].nt_handle,
            ],
        };

        self.ring_ready_for_display.store(false, Ordering::Release);
        if let Ok(mut guard) = self.d3d11_ring.lock() {
            if let Some(old) = guard.replace(ring) {
                // Keep old rings alive until engine drop (or bounded trim) so GPU/Vulkan never touches freed handles
                self.retired_rings.push(old);
                if self.retired_rings.len() > 3 {
                    self.retired_rings.remove(0);
                }
            }
        }
        self.wake_signal.notify();
        Ok(Some(handles))
    }

    pub fn zero_copy_ready_slot(&self) -> usize {
        self.ready_slot.load(Ordering::Acquire)
    }

    pub fn zero_copy_has_frame(&self) -> bool {
        self.ring_ready_for_display.load(Ordering::Acquire)
    }

    #[allow(clippy::too_many_arguments)]
    fn frame_worker_loop(
        api: Arc<MpvApi>,
        render_ctx: RawRenderPtr,
        wake: Arc<WakeSignal>,
        running: Arc<AtomicBool>,
        state: Arc<Mutex<PlaybackState>>,
        latest_frame: Arc<Mutex<Option<Arc<DecodedFrame>>>>,
        frame_gen: Arc<AtomicU64>,
        render_count: Arc<AtomicU64>,
        render_total_us: Arc<AtomicU64>,
        d3d11_interop: Option<Arc<D3D11Interop>>,
        d3d11_ring: Arc<Mutex<Option<Arc<SharedD3D11Ring>>>>,
        ready_slot: Arc<AtomicUsize>,
        ring_ready_for_display: Arc<AtomicBool>,
        on_frame_ready: Option<Arc<dyn Fn() + Send + Sync>>,
    ) {
        let sw_fmt = CString::new("rgb0").unwrap();
        let mut reusable_buf: Vec<u8> = Vec::new();
        let mut write_cursor: usize = 0;

        while running.load(Ordering::Acquire) {
            wake.wait_timeout(Duration::from_millis(16));
            while running.load(Ordering::Acquire) {
                let flags = unsafe { (api.render_context_update)(render_ctx.0) };
                if (flags & MPV_RENDER_UPDATE_FRAME) == 0 {
                    break;
                }

                if let Some(ref interop) = d3d11_interop {
                    let ring_opt = d3d11_ring.lock().ok().and_then(|g| g.clone());
                    if let Some(ring) = ring_opt {
                        let next_slot = (write_cursor + 1) % 3;
                        let mut fbo = mpv_d3d11_fbo {
                            tex: ring.render_tex.as_raw(),
                        };
                        let mut block_time: c_int = 0;
                        let mut params = [
                            mpv_render_param {
                                param_type: MPV_RENDER_PARAM_D3D11_FBO,
                                data: (&mut fbo as *mut mpv_d3d11_fbo) as *mut c_void,
                            },
                            mpv_render_param {
                                param_type: MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME,
                                data: (&mut block_time as *mut c_int) as *mut c_void,
                            },
                            mpv_render_param {
                                param_type: MPV_RENDER_PARAM_INVALID,
                                data: ptr::null_mut(),
                            },
                        ];
                        let t0 = std::time::Instant::now();
                        let rc =
                            unsafe { (api.render_context_render)(render_ctx.0, params.as_mut_ptr()) };
                        let t_render_ms = t0.elapsed().as_secs_f64() * 1000.0;
                        if rc >= 0 {
                            interop.copy_and_commit_slot(&ring, next_slot);
                            if render_count.load(Ordering::Relaxed) < 6 {
                                log::info!(
                                    "worker render rc={rc} render_ms={t_render_ms:.1} total_ms={:.1} ring={}x{}",
                                    t0.elapsed().as_secs_f64() * 1000.0,
                                    ring.width,
                                    ring.height
                                );
                            }
                            let dt_us = t0.elapsed().as_micros() as u64;
                            render_count.fetch_add(1, Ordering::Relaxed);
                            render_total_us.fetch_add(dt_us, Ordering::Relaxed);
                            write_cursor = next_slot;
                            ready_slot.store(next_slot, Ordering::Release);
                            ring_ready_for_display.store(true, Ordering::Release);
                            frame_gen.fetch_add(1, Ordering::AcqRel);
                            if let Some(ref cb) = on_frame_ready {
                                cb();
                            }
                            continue;
                        } else {
                            log::warn!("mpv_render_context_render failed rc={rc} ({t_render_ms:.1}ms)");
                        }
                    } else {
                        log::info!("mpv frame pending but no D3D11 ring allocated yet");
                    }
                    break;
                }

                // Software fallback path (for non-Vulkan / legacy adapters without external memory)
                let (src_w, src_h) = if let Ok(st) = state.lock() {
                    (st.video_w.max(64), st.video_h.max(64))
                } else {
                    (1280, 720)
                };

                let (target_w, target_h) = if src_w > 1920 || src_h > 1080 {
                    let scale = (1920.0 / src_w as f32).min(1080.0 / src_h as f32);
                    (
                        ((src_w as f32 * scale).round() as u32).max(64) & !1,
                        ((src_h as f32 * scale).round() as u32).max(64) & !1,
                    )
                } else {
                    (src_w & !1, src_h & !1)
                };

                let stride = align_up((target_w as usize) * 4, 256);
                let total_bytes = stride * (target_h as usize);
                if reusable_buf.len() != total_bytes {
                    reusable_buf.resize(total_bytes, 0u8);
                }

                let mut size_arr: [c_int; 2] = [target_w as c_int, target_h as c_int];
                let mut block_time: c_int = 0;
                let mut stride_val: usize = stride;

                let mut params = [
                    mpv_render_param {
                        param_type: MPV_RENDER_PARAM_SW_SIZE,
                        data: size_arr.as_mut_ptr() as *mut c_void,
                    },
                    mpv_render_param {
                        param_type: MPV_RENDER_PARAM_SW_FORMAT,
                        data: sw_fmt.as_ptr() as *mut c_void,
                    },
                    mpv_render_param {
                        param_type: MPV_RENDER_PARAM_SW_STRIDE,
                        data: (&mut stride_val as *mut usize) as *mut c_void,
                    },
                    mpv_render_param {
                        param_type: MPV_RENDER_PARAM_SW_POINTER,
                        data: reusable_buf.as_mut_ptr() as *mut c_void,
                    },
                    mpv_render_param {
                        param_type: MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME,
                        data: (&mut block_time as *mut c_int) as *mut c_void,
                    },
                    mpv_render_param {
                        param_type: MPV_RENDER_PARAM_INVALID,
                        data: ptr::null_mut(),
                    },
                ];

                let t0 = std::time::Instant::now();
                let rc = unsafe { (api.render_context_render)(render_ctx.0, params.as_mut_ptr()) };
                if rc >= 0 {
                    let dt_us = t0.elapsed().as_micros() as u64;
                    render_count.fetch_add(1, Ordering::Relaxed);
                    render_total_us.fetch_add(dt_us, Ordering::Relaxed);
                    let (primary_rgb, secondary_rgb) =
                        extract_perimeter_colors(&reusable_buf, target_w as usize, target_h as usize, stride);
                    let gen = frame_gen.fetch_add(1, Ordering::AcqRel) + 1;

                    let frame = Arc::new(DecodedFrame {
                        generation: gen,
                        width: target_w,
                        height: target_h,
                        padded_bytes_per_row: stride as u32,
                        pixels: reusable_buf.clone(),
                        primary_rgb,
                        secondary_rgb,
                    });

                    if let Ok(mut slot) = latest_frame.lock() {
                        *slot = Some(frame);
                    }
                    if let Ok(mut st) = state.lock() {
                        st.has_video = true;
                    }
                    if let Some(ref cb) = on_frame_ready {
                        cb();
                    }
                } else {
                    break;
                }
            }
        }
    }

    fn event_worker_loop(
        api: Arc<MpvApi>,
        handle: RawHandlePtr,
        running: Arc<AtomicBool>,
        state: Arc<Mutex<PlaybackState>>,
    ) {
        while running.load(Ordering::Acquire) {
            let ev_ptr = unsafe { (api.wait_event)(handle.0, 0.05) };
            if ev_ptr.is_null() {
                continue;
            }
            let ev = unsafe { &*ev_ptr };
            match ev.event_id {
                MPV_EVENT_NONE => {}
                MPV_EVENT_SHUTDOWN => break,
                MPV_EVENT_LOG_MESSAGE => {
                    if !ev.data.is_null() {
                        let msg = unsafe { &*(ev.data as *const mpv_event_log_message) };
                        let prefix = if msg.prefix.is_null() {
                            "mpv".to_string()
                        } else {
                            unsafe { CStr::from_ptr(msg.prefix) }
                                .to_string_lossy()
                                .into_owned()
                        };
                        let text = if msg.text.is_null() {
                            String::new()
                        } else {
                            unsafe { CStr::from_ptr(msg.text) }
                                .to_string_lossy()
                                .trim_end()
                                .to_string()
                        };
                        if !text.is_empty() {
                            log::warn!("[libmpv/{prefix}] {text}");
                        }
                    }
                }
                MPV_EVENT_FILE_LOADED => {
                    if let Ok(mut st) = state.lock() {
                        st.eof_reached = false;
                        st.has_video = true;
                    }
                }
                MPV_EVENT_END_FILE => {
                    if !ev.data.is_null() {
                        let end = unsafe { &*(ev.data as *const mpv_event_end_file) };
                        if end.reason == MPV_END_FILE_REASON_EOF {
                            if let Ok(mut st) = state.lock() {
                                st.eof_reached = true;
                                st.paused = true;
                            }
                        }
                    }
                }
                MPV_EVENT_PROPERTY_CHANGE => {
                    if !ev.data.is_null() {
                        let prop = unsafe { &*(ev.data as *const mpv_event_property) };
                        Self::apply_property_change(&state, ev.reply_userdata, prop);
                    }
                }
                _ => {}
            }
        }
    }

    fn apply_property_change(
        state: &Arc<Mutex<PlaybackState>>,
        userdata: u64,
        prop: &mpv_event_property,
    ) {
        if prop.data.is_null() || prop.format == MPV_FORMAT_NONE {
            return;
        }
        let Ok(mut st) = state.lock() else {
            return;
        };
        unsafe {
            let read_str = || -> String {
                let c_str_ptr = *(prop.data as *const *const c_char);
                if c_str_ptr.is_null() {
                    String::new()
                } else {
                    CStr::from_ptr(c_str_ptr).to_string_lossy().into_owned()
                }
            };
            match (userdata, prop.format) {
                (1, MPV_FORMAT_DOUBLE) => st.time_pos = *(prop.data as *const f64),
                (2, MPV_FORMAT_DOUBLE) => st.duration = (*(prop.data as *const f64)).max(0.0),
                (3, MPV_FORMAT_FLAG) => st.paused = *(prop.data as *const c_int) != 0,
                (4, MPV_FORMAT_FLAG) => st.eof_reached = *(prop.data as *const c_int) != 0,
                (5, MPV_FORMAT_DOUBLE) => st.volume = *(prop.data as *const f64),
                (6, MPV_FORMAT_DOUBLE) => st.speed = *(prop.data as *const f64),
                (7, MPV_FORMAT_FLAG) => st.muted = *(prop.data as *const c_int) != 0,
                (8, MPV_FORMAT_INT64) => {
                    let w = *(prop.data as *const i64);
                    if w > 0 && st.video_w == 0 {
                        st.video_w = w as u32;
                    }
                }
                (9, MPV_FORMAT_INT64) => {
                    let h = *(prop.data as *const i64);
                    if h > 0 && st.video_h == 0 {
                        st.video_h = h as u32;
                    }
                }
                (17, MPV_FORMAT_INT64) => {
                    let w = *(prop.data as *const i64);
                    if w > 0 {
                        st.video_w = w as u32;
                    }
                }
                (18, MPV_FORMAT_INT64) => {
                    let h = *(prop.data as *const i64);
                    if h > 0 {
                        st.video_h = h as u32;
                    }
                }
                (10, MPV_FORMAT_STRING) => st.media_title = read_str(),
                (11, MPV_FORMAT_STRING) => {
                    st.hwdec_current = read_str();
                    if !st.hwdec_current.is_empty() {
                        log::info!(
                            "mpv active decoder: hwdec={}, codec={}, pix_fmt={}, gamma={}, primaries={}",
                            st.hwdec_current, st.video_codec, st.pixel_format, st.gamma, st.primaries
                        );
                    }
                }
                (12, MPV_FORMAT_STRING) => st.video_codec = read_str(),
                (13, MPV_FORMAT_STRING) => {
                    st.pixel_format = read_str();
                    if !st.pixel_format.is_empty() {
                        log::info!(
                            "mpv video params: hwdec={}, codec={}, pix_fmt={}, gamma={}, primaries={}",
                            st.hwdec_current, st.video_codec, st.pixel_format, st.gamma, st.primaries
                        );
                    }
                }
                (14, MPV_FORMAT_STRING) => st.gamma = read_str(),
                (15, MPV_FORMAT_STRING) => st.primaries = read_str(),
                (16, MPV_FORMAT_DOUBLE) => st.fps = (*(prop.data as *const f64)).max(0.0),
                _ => {}
            }
        }
    }

    pub fn load_file(&self, path: &Path, start_sec: Option<f64>) -> Result<(), String> {
        self.ring_ready_for_display.store(false, Ordering::Release);
        let path_str = path.to_string_lossy().into_owned();
        if let Ok(mut st) = self.state.lock() {
            st.file_path = path_str.clone();
            st.media_title = path
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| path_str.clone());
            st.paused = false;
            st.eof_reached = false;
            st.has_video = false;
            st.video_w = 0;
            st.video_h = 0;
            st.hwdec_current.clear();
            st.video_codec.clear();
            st.pixel_format.clear();
            st.gamma.clear();
            st.primaries.clear();
        }

        self.run_cmd(&["loadfile", &path_str, "replace"])?;
        self.set_flag_async("pause", false);

        if let Some(sec) = start_sec {
            if sec > 2.0 {
                let s = format!("{sec:.2}");
                let _ = self.set_prop_str("time-pos", &s);
            }
        }
        Ok(())
    }

    pub fn toggle_pause(&self) {
        let next = if let Ok(st) = self.state.lock() {
            if st.eof_reached {
                let _ = self.run_cmd(&["seek", "0", "absolute"]);
                false
            } else {
                !st.paused
            }
        } else {
            false
        };
        self.set_flag_async("pause", next);
    }

    pub fn stop_to_home(&self) {
        self.set_flag_async("pause", true);
    }

    pub fn seek_absolute(&self, sec: f64) {
        let s = format!("{:.3}", sec.max(0.0));
        let _ = self.run_cmd_async(&["seek", &s, "absolute", "exact"]);
    }

    pub fn seek_relative(&self, delta_sec: f64) {
        let s = format!("{delta_sec:.2}");
        let _ = self.run_cmd_async(&["seek", &s, "relative"]);
    }

    pub fn set_volume(&self, vol: f64) {
        let mut v = vol.clamp(0.0, 130.0);
        if let Ok(mut st) = self.state.lock() {
            st.volume = v;
        }
        if let Ok(c_name) = CString::new("volume") {
            unsafe {
                (self.api.set_property_async)(
                    self.handle.0,
                    0,
                    c_name.as_ptr(),
                    MPV_FORMAT_DOUBLE,
                    (&mut v as *mut f64) as *mut c_void,
                );
            }
        }
    }

    pub fn toggle_mute(&self) {
        let next = self.state.lock().map(|s| !s.muted).unwrap_or(false);
        self.set_flag_async("mute", next);
    }

    pub fn set_speed(&self, speed: f64) {
        let mut sp = speed.clamp(0.25, 3.0);
        if let Ok(mut st) = self.state.lock() {
            st.speed = sp;
        }
        if let Ok(c_name) = CString::new("speed") {
            unsafe {
                (self.api.set_property_async)(
                    self.handle.0,
                    0,
                    c_name.as_ptr(),
                    MPV_FORMAT_DOUBLE,
                    (&mut sp as *mut f64) as *mut c_void,
                );
            }
        }
    }

    pub fn cycle_audio_track(&self) -> String {
        let _ = self.run_cmd(&["cycle", "aid"]);
        let val = self
            .get_osd_string("aid")
            .unwrap_or_else(|| "切换".to_string());
        if let Ok(mut st) = self.state.lock() {
            st.aid_label = val.clone();
        }
        val
    }

    pub fn cycle_subtitle_track(&self) -> String {
        let _ = self.run_cmd(&["cycle", "sid"]);
        let val = self
            .get_osd_string("sid")
            .unwrap_or_else(|| "关闭".to_string());
        if let Ok(mut st) = self.state.lock() {
            st.sid_label = val.clone();
        }
        val
    }

    pub fn add_external_subtitle(&self, sub_path: &Path) -> Result<(), String> {
        let s = sub_path.to_string_lossy().into_owned();
        self.run_cmd(&["sub-add", &s, "select"])
    }

    pub fn state_snapshot(&self) -> PlaybackState {
        self.state.lock().map(|g| g.clone()).unwrap_or_default()
    }

    pub fn latest_frame(&self) -> Option<Arc<DecodedFrame>> {
        self.latest_frame.lock().ok().and_then(|g| g.clone())
    }

    pub fn frame_generation(&self) -> u64 {
        self.frame_gen.load(Ordering::Acquire)
    }

    pub fn perf_summary(&self) -> String {
        let cnt = self.render_count.load(Ordering::Relaxed);
        let us = self.render_total_us.load(Ordering::Relaxed);
        let avg_ms = if cnt > 0 {
            (us as f64 / cnt as f64) / 1000.0
        } else {
            0.0
        };
        format!("mpv_renders={cnt}, avg_render_ms={avg_ms:.2}")
    }

    fn set_flag_async(&self, prop: &str, val: bool) {
        let mut v: c_int = i32::from(val);
        if let Ok(c_name) = CString::new(prop) {
            unsafe {
                (self.api.set_property_async)(
                    self.handle.0,
                    0,
                    c_name.as_ptr(),
                    MPV_FORMAT_FLAG,
                    (&mut v as *mut c_int) as *mut c_void,
                );
            }
        }
    }

    fn set_prop_str(&self, name: &str, val: &str) -> Result<(), String> {
        let cn = CString::new(name).map_err(|e| e.to_string())?;
        let cv = CString::new(val).map_err(|e| e.to_string())?;
        let rc = unsafe { (self.api.set_property_string)(self.handle.0, cn.as_ptr(), cv.as_ptr()) };
        if rc < 0 {
            Err(Self::err_str(&self.api, rc))
        } else {
            Ok(())
        }
    }

    fn get_osd_string(&self, name: &str) -> Option<String> {
        let cn = CString::new(name).ok()?;
        let ptr = unsafe { (self.api.get_property_string)(self.handle.0, cn.as_ptr()) };
        if ptr.is_null() {
            return None;
        }
        let s = unsafe { CStr::from_ptr(ptr).to_string_lossy().into_owned() };
        unsafe { (self.api.free)(ptr as *mut c_void) };
        Some(s)
    }

    fn run_cmd(&self, args: &[&str]) -> Result<(), String> {
        let c_strings: Vec<CString> = args
            .iter()
            .filter_map(|s| CString::new(*s).ok())
            .collect();
        let mut ptrs: Vec<*const c_char> = c_strings.iter().map(|cs| cs.as_ptr()).collect();
        ptrs.push(ptr::null());
        let rc = unsafe { (self.api.command)(self.handle.0, ptrs.as_mut_ptr()) };
        if rc < 0 {
            Err(format!("mpv_command({args:?}) failed: {}", Self::err_str(&self.api, rc)))
        } else {
            Ok(())
        }
    }

    fn run_cmd_async(&self, args: &[&str]) -> Result<(), String> {
        let c_strings: Vec<CString> = args
            .iter()
            .filter_map(|s| CString::new(*s).ok())
            .collect();
        let mut ptrs: Vec<*const c_char> = c_strings.iter().map(|cs| cs.as_ptr()).collect();
        ptrs.push(ptr::null());
        let rc = unsafe { (self.api.command_async)(self.handle.0, 0, ptrs.as_mut_ptr()) };
        if rc < 0 {
            Err(Self::err_str(&self.api, rc))
        } else {
            Ok(())
        }
    }

    fn set_opt_str(api: &MpvApi, handle: *mut mpv_handle, k: &str, v: &str) -> Result<(), String> {
        let ck = CString::new(k).unwrap();
        let cv = CString::new(v).unwrap();
        let rc = unsafe { (api.set_option_string)(handle, ck.as_ptr(), cv.as_ptr()) };
        if rc < 0 {
            Err(format!("set_option_string({k}={v}): {}", Self::err_str(api, rc)))
        } else {
            Ok(())
        }
    }

    fn observe(api: &MpvApi, handle: *mut mpv_handle, id: u64, prop: &str, fmt: c_int) {
        if let Ok(cp) = CString::new(prop) {
            unsafe {
                (api.observe_property)(handle, id, cp.as_ptr(), fmt);
            }
        }
    }

    fn err_str(api: &MpvApi, code: c_int) -> String {
        unsafe {
            let p = (api.error_string)(code);
            if p.is_null() {
                format!("error {code}")
            } else {
                CStr::from_ptr(p).to_string_lossy().into_owned()
            }
        }
    }
}

impl Drop for MpvEngine {
    fn drop(&mut self) {
        self.running.store(false, Ordering::Release);
        unsafe {
            (self.api.render_context_set_update_callback)(
                self.render_ctx.0,
                None,
                ptr::null_mut(),
            );
            (self.api.wakeup)(self.handle.0);
        }
        self.wake_signal.notify();

        if let Some(jh) = self.render_thread.take() {
            let _ = jh.join();
        }
        if let Some(jh) = self.event_thread.take() {
            let _ = jh.join();
        }

        unsafe {
            if !self.render_ctx.0.is_null() {
                (self.api.render_context_free)(self.render_ctx.0);
                self.render_ctx.0 = ptr::null_mut();
            }
            if !self.handle.0.is_null() {
                (self.api.terminate_destroy)(self.handle.0);
                self.handle.0 = ptr::null_mut();
            }
        }
        let _ = self.wake_raw_ptr;
    }
}

pub fn extract_perimeter_colors(
    buf: &[u8],
    width: usize,
    height: usize,
    stride: usize,
) -> ([f32; 3], [f32; 3]) {
    if width < 8 || height < 8 || buf.len() < stride * height {
        return ([0.20, 0.42, 0.78], [0.46, 0.22, 0.68]);
    }

    let sample_px = |x: usize, y: usize| -> [f32; 3] {
        let cx = x.min(width - 1);
        let cy = y.min(height - 1);
        let idx = cy * stride + cx * 4;
        [
            buf[idx] as f32 / 255.0,
            buf[idx + 1] as f32 / 255.0,
            buf[idx + 2] as f32 / 255.0,
        ]
    };

    let pad_x = (width / 18).max(2);
    let pad_y = (height / 18).max(2);

    let mut c1 = [0.0_f32; 3];
    let mut c2 = [0.0_f32; 3];
    let steps = 5usize;

    for i in 0..steps {
        let tx = pad_x + (width - pad_x * 2) * i / (steps - 1).max(1);
        let ty = pad_y + (height - pad_y * 2) * i / (steps - 1).max(1);

        let top = sample_px(tx, pad_y);
        let left = sample_px(pad_x, ty);
        let bot = sample_px(tx, height - 1 - pad_y);
        let right = sample_px(width - 1 - pad_x, ty);

        for k in 0..3 {
            c1[k] += (top[k] + left[k]) * 0.5;
            c2[k] += (bot[k] + right[k]) * 0.5;
        }
    }

    let inv = 1.0 / (steps as f32);
    ([c1[0] * inv, c1[1] * inv, c1[2] * inv], [c2[0] * inv, c2[1] * inv, c2[2] * inv])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stride_alignment_matches_wgpu_256() {
        assert_eq!(align_up(1920 * 4, 256), 7680);
        assert_eq!(align_up(1280 * 4, 256), 5120);
        assert_eq!(align_up(854 * 4, 256) % 256, 0);
    }

    #[test]
    fn perimeter_color_extraction_reads_edges() {
        let w = 64usize;
        let h = 64usize;
        let stride = align_up(w * 4, 256);
        let mut buf = vec![0u8; stride * h];
        for y in 0..h {
            for x in 0..w {
                let off = y * stride + x * 4;
                buf[off] = 50;
                buf[off + 1] = 150;
                buf[off + 2] = 250;
            }
        }
        let (p, s) = extract_perimeter_colors(&buf, w, h, stride);
        assert!((p[2] - 250.0 / 255.0).abs() < 0.02);
        assert!((s[1] - 150.0 / 255.0).abs() < 0.02);
    }
}
