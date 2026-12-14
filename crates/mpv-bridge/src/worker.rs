use crate::d3d11_interop::{D3D11Interop, SharedD3D11Ring};
use crate::ffi::*;
use crate::state::{align_up, DecodedFrame, PlaybackState};
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;
use windows::core::Interface;

pub(crate) struct WakeSignal {
    pending: Mutex<bool>,
    cvar: Condvar,
}

impl WakeSignal {
    pub(crate) fn new() -> Self {
        Self {
            pending: Mutex::new(false),
            cvar: Condvar::new(),
        }
    }

    pub(crate) fn notify(&self) {
        if let Ok(mut g) = self.pending.lock() {
            *g = true;
            self.cvar.notify_one();
        }
    }

    pub(crate) fn wait_timeout(&self, dur: Duration) -> bool {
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

pub(crate) unsafe extern "C" fn on_mpv_render_update(ctx: *mut c_void) {
    if !ctx.is_null() {
        let sig = &*(ctx as *const WakeSignal);
        sig.notify();
    }
}

pub(crate) struct RawHandlePtr(pub(crate) *mut mpv_handle);
unsafe impl Send for RawHandlePtr {}
unsafe impl Sync for RawHandlePtr {}

pub(crate) struct RawRenderPtr(pub(crate) *mut mpv_render_context);
unsafe impl Send for RawRenderPtr {}
unsafe impl Sync for RawRenderPtr {}

#[allow(clippy::too_many_arguments)]
pub(crate) fn frame_worker_loop(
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

pub(crate) fn event_worker_loop(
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
                    apply_property_change(&state, ev.reply_userdata, prop);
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
            (19, MPV_FORMAT_STRING) => st.audio_codec_name = read_str(),
            (20, MPV_FORMAT_STRING) => {
                let _fmt = read_str();
            }
            (21, MPV_FORMAT_INT64) => {
                let ch = *(prop.data as *const i64);
                if ch > 0 {
                    st.audio_channels = ch as u32;
                }
            }
            (22, MPV_FORMAT_STRING) => {
                let _ch_layout = read_str();
            }
            (23, MPV_FORMAT_DOUBLE) => {
                let pk = *(prop.data as *const f64);
                if pk.is_finite() && pk > 0.0 {
                    st.sig_peak = pk;
                }
            }
            (24, MPV_FORMAT_DOUBLE) => {
                let cll = *(prop.data as *const f64);
                if cll.is_finite() && cll > 0.0 {
                    st.max_cll = cll;
                }
            }
            (25, MPV_FORMAT_STRING) => st.audio_codec_desc = read_str(),
            _ => {}
        }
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
