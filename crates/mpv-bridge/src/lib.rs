//! Safe, decoupled libmpv playback bridge.
//! - Primary Path (Zero-Copy): `libmpv` `gpu-next` (`libplacebo`) with `D3D11VA` native hardware
//!   decode (supports up to 8K HEVC 12-bit / Dolby Vision / HDR10+ dynamic tone-mapping) rendering
//!   directly into a triple-buffered shared D3D11 VRAM ring imported into Vulkan via
//!   `VK_KHR_external_memory_win32` with ZERO CPU pixel copy.
//! - Fallback Path (SW): `hwdec=auto-copy` + `MPV_RENDER_API_TYPE_SW` 256-byte row-aligned upload.

pub mod boot;
pub mod d3d11_interop;
pub mod ffi;
pub mod state;
mod worker;

pub use state::*;

use d3d11_interop::{D3D11Interop, SharedD3D11Ring};
use ffi::*;
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::path::Path;
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use worker::{
    event_worker_loop, frame_worker_loop, on_mpv_render_update, RawHandlePtr, RawRenderPtr,
    WakeSignal,
};

#[derive(Debug, Clone, Copy, Default)]
pub struct MpvAvOptions {
    pub audio_passthrough: bool,
    pub audio_exclusive: bool,
    pub hdr_compute_peak: bool,
    pub hdr_output: bool,
}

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
    hdr_output: bool,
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

// SAFETY: `MpvEngine` is created on a background init thread and then moved
// to the UI thread exactly once (boot step 3). The only non-Send field is
// `wake_raw_ptr`, which points into the heap allocation owned by the
// `Arc<WakeSignal>` stored in this same struct; moving the struct does not
// move that allocation, and the render-update callback only dereferences it
// while the engine (and therefore the Arc) is alive. All other fields are
// Send (raw mpv pointers are already wrapped in Send/Sync newtypes, and
// libmpv handles are documented as usable from multiple threads).
unsafe impl Send for MpvEngine {}

impl MpvEngine {
    #[allow(dead_code)]
    pub fn new() -> Result<Self, String> {
        Self::new_with_gpu(0, 0, false, MpvAvOptions::default(), None)
    }

    pub fn new_with_gpu(
        vendor_id: u32,
        device_id: u32,
        allow_d3d11_zero_copy: bool,
        av_opts: MpvAvOptions,
        on_frame_ready: Option<Arc<dyn Fn() + Send + Sync>>,
    ) -> Result<Self, String> {
        crate::boot::mark("mpv.enter");
        let _bt=std::time::Instant::now();
        let api = Arc::new(MpvApi::load()?);
        crate::boot::span("mpv.dll_load_api",_bt); let _bt=std::time::Instant::now();
        log::info!(
            "Loaded libmpv-2.dll from {} (API version 0x{:x})",
            api.loaded_path.display(),
            unsafe { (api.client_api_version)() }
        );

        let handle = unsafe { (api.create)() };
        if handle.is_null() {
            return Err("mpv_create() returned NULL".to_string());
        }

        crate::boot::span("mpv.create_handle",_bt); let _bt=std::time::Instant::now();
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

        crate::boot::span("mpv.d3d11_interop_new",_bt); let _bt=std::time::Instant::now();
        // Configure high-end playback, HDR10+ / Dolby Vision tone-mapping & hardware decoding
        Self::set_opt_str(&api, handle, "vo", "libmpv")?;
        let _ = Self::set_opt_str(&api, handle, "force-window", "no");
        let _ = Self::set_opt_str(&api, handle, "audio-display", "no");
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
        let _ = Self::set_opt_str(
            &api,
            handle,
            "hdr-compute-peak",
            if av_opts.hdr_compute_peak { "yes" } else { "no" },
        );
        if av_opts.audio_passthrough {
            let _ = Self::set_opt_str(&api, handle, "ao", "wasapi");
            let _ = Self::set_opt_str(&api, handle, "audio-spdif", "ac3,eac3,truehd,dts,dts-hd");
        } else {
            let _ = Self::set_opt_str(&api, handle, "audio-spdif", "");
        }
        let _ = Self::set_opt_str(
            &api,
            handle,
            "audio-exclusive",
            if av_opts.audio_exclusive { "yes" } else { "no" },
        );
        if av_opts.hdr_output && d3d11_interop.is_some() {
            let _ = Self::set_opt_str(&api, handle, "target-colorspace-hint", "yes");
            let _ = Self::set_opt_str(&api, handle, "target-prim", "bt.2020");
            let _ = Self::set_opt_str(&api, handle, "target-trc", "linear");
        } else {
            let _ = Self::set_opt_str(&api, handle, "tone-mapping", "spline");
            let _ = Self::set_opt_str(&api, handle, "gamut-mapping-mode", "perceptual");
            // NOTE: do NOT force `target-trc`. `target-trc=srgb` made libplacebo emit red/green
            // speckle noise in dark regions of BT.709 limited-range HEVC (verified by render readback:
            // ~20k bad px/frame forced vs 0 with auto). Leaving it on `auto` is clean.
            let _ = Self::set_opt_str(&api, handle, "target-prim", "bt.709");
        }

        crate::boot::span("mpv.set_opts_all",_bt); let _bt=std::time::Instant::now();
        let rc = unsafe { (api.initialize)(handle) };
        crate::boot::span("mpv.initialize",_bt); let _bt=std::time::Instant::now();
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
        crate::boot::span("mpv.render_context_create",_bt); let _bt=std::time::Instant::now();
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
        Self::observe(&api, handle, 19, "audio-codec-name", MPV_FORMAT_STRING);
        Self::observe(&api, handle, 20, "audio-params/format", MPV_FORMAT_STRING);
        Self::observe(&api, handle, 21, "audio-params/channel-count", MPV_FORMAT_INT64);
        Self::observe(&api, handle, 22, "audio-params/channels", MPV_FORMAT_STRING);
        Self::observe(&api, handle, 23, "video-params/sig-peak", MPV_FORMAT_DOUBLE);
        Self::observe(&api, handle, 24, "video-params/max-cll", MPV_FORMAT_DOUBLE);
        Self::observe(&api, handle, 25, "audio-codec", MPV_FORMAT_STRING);

        crate::boot::span("mpv.observe_25_props",_bt); let _bt=std::time::Instant::now();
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
        init_state.audio_passthrough_active = av_opts.audio_passthrough;
        init_state.hdr_output_active = av_opts.hdr_output && is_zero_copy;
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
                frame_worker_loop(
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
                event_worker_loop(e_api, e_handle, e_run, e_state);
            })
            .map_err(|e| format!("spawn mpv-event-worker failed: {e}"))?;

        crate::boot::span("mpv.worker_threads_spawn",_bt);
        crate::boot::mark("mpv.done");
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
            hdr_output: av_opts.hdr_output && is_zero_copy,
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

        let ring = Arc::new(interop.allocate_shared_ring(w, h, self.hdr_output)?);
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
            st.audio_codec_name.clear();
            st.audio_codec_desc.clear();
            st.audio_channels = 0;
            st.sig_peak = 0.0;
            st.max_cll = 0.0;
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

    pub fn apply_av_options(&self, opts: MpvAvOptions) {
        if opts.audio_passthrough {
            let _ = self.set_prop_str("ao", "wasapi");
            let _ = self.set_prop_str("audio-spdif", "ac3,eac3,truehd,dts,dts-hd");
        } else {
            let _ = self.set_prop_str("audio-spdif", "");
        }
        let _ = self.set_prop_str(
            "audio-exclusive",
            if opts.audio_exclusive { "yes" } else { "no" },
        );
        let _ = self.set_prop_str(
            "hdr-compute-peak",
            if opts.hdr_compute_peak { "yes" } else { "no" },
        );
        if let Ok(mut st) = self.state.lock() {
            st.audio_passthrough_active = opts.audio_passthrough;
        }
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
