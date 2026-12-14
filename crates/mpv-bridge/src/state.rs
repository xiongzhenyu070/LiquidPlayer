use crate::d3d11_interop::SharedPixelFormat;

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
    pub audio_codec_name: String,
    pub audio_codec_desc: String,
    pub audio_channels: u32,
    pub audio_passthrough_active: bool,
    pub hdr_output_active: bool,
    pub sig_peak: f64,
    pub max_cll: f64,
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
            audio_codec_name: String::new(),
            audio_codec_desc: String::new(),
            audio_channels: 0,
            audio_passthrough_active: false,
            hdr_output_active: false,
            sig_peak: 0.0,
            max_cll: 0.0,
        }
    }
}

impl PlaybackState {
    /// Formats a minimal live video badge: resolution (`1080P`/`2K`/`4K` or `WxH`), fps, and `HDR` only if active.
    pub fn tech_badge(&self) -> String {
        let mut parts: Vec<String> = Vec::with_capacity(3);
        if self.video_w > 0 && self.video_h > 0 {
            let res = match (self.video_w, self.video_h) {
                (3840, 2160) | (4096, 2160) => "4K".to_string(),
                (2560, 1440) => "2K".to_string(),
                (1920, 1080) => "1080P".to_string(),
                (w, h) => format!("{w}x{h}"),
            };
            parts.push(res);
        }
        if self.fps >= 1.0 {
            parts.push(format!("{:.0}fps", self.fps));
        }
        if self.hdr_output_active {
            parts.push("HDR".to_string());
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::worker::extract_perimeter_colors;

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

    #[test]
    fn tech_badge_formats_minimal_video_info() {
        let mut st = PlaybackState::default();
        st.video_w = 3840;
        st.video_h = 2160;
        st.fps = 120.0;
        st.video_codec = "hevc".to_string();
        st.hdr_output_active = true;
        st.zero_copy_active = true;
        assert_eq!(st.tech_badge(), "4K · 120fps · HDR");

        st.hdr_output_active = false;
        st.video_w = 2560;
        st.video_h = 1440;
        st.fps = 60.0;
        assert_eq!(st.tech_badge(), "2K · 60fps");

        st.video_w = 1920;
        st.video_h = 1080;
        st.fps = 24.0;
        assert_eq!(st.tech_badge(), "1080P · 24fps");

        st.video_w = 1080;
        st.video_h = 1920;
        st.fps = 60.0;
        assert_eq!(st.tech_badge(), "1080x1920 · 60fps");
    }
}
