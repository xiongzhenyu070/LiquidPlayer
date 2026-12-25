use crate::Rect;
use bytemuck::{Pod, Zeroable};
use wgpu::{BindGroup, Buffer};

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(super) struct BlurUniforms {
    pub(super) texel_size: [f32; 2],
    pub(super) offset: f32,
    pub(super) _pad: f32,
}
const _: () = assert!(size_of::<BlurUniforms>() == 16);

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct AmbientUniforms {
    pub screen_size: [f32; 2],
    pub time: f32,
    pub mode: f32,
    pub video_rect: [f32; 4],
    pub primary_color: [f32; 4],
    pub secondary_color: [f32; 4],
    pub extra: [f32; 4],
}
const _: () = assert!(size_of::<AmbientUniforms>() == 80);

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(super) struct SweepUniforms {
    pub(super) screen_size: [f32; 2],
    pub(super) origin: [f32; 2],
    pub(super) progress: f32,
    pub(super) lean: f32,
    pub(super) fade: f32,
    pub(super) time: f32,
    pub(super) use_stops: f32,
    pub(super) dusk: f32,
    pub(super) tight: f32,
    pub(super) soft: f32,
    pub(super) pal_a: [f32; 4],
    pub(super) pal_b: [f32; 4],
    pub(super) pal_c: [f32; 4],
    pub(super) pal_d: [f32; 4],
}
const _: () = assert!(size_of::<SweepUniforms>() == 112);

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(super) struct CardUniformsPadded {
    pub(super) screen_size: [f32; 2],
    pub(super) time: f32,
    pub(super) spin_angle: f32,
    pub(super) center_size: [f32; 4],
    pub(super) tilt_scale_alpha_rad: [f32; 4],
    pub(super) accent_vinyl: [f32; 4],
    pub(super) extra: [f32; 4],
    // Pad to 256 bytes for Vulkan minUniformBufferOffsetAlignment compatibility
    pub(super) _align_pad: [[f32; 4]; 11],
}
const _: () = assert!(size_of::<CardUniformsPadded>() == 256);

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(crate) struct GlassGlobals {
    pub(crate) screen_size: [f32; 2],
    pub(crate) mouse_pos: [f32; 2],
    pub(crate) time: f32,
    pub(crate) dpi_scale: f32,
    pub(crate) theme_mode: f32,      // 0.0 = LiquidNative, 1.0 = Candy
    pub(crate) light_mode: f32,      // 0.0 = Dark, 1.0 = Light
    pub(crate) hdr_mode: f32,        // 0.0 = SDR, 1.0 = scRGB HDR
    pub(crate) sdr_white_scale: f32, // SDR=1.0; scRGB HDR=2.5 (约 200 nit 纸白)
    pub(crate) glass_clarity: f32,   // liquid=1.0, frosted=0.5, lite=0.0
    pub(crate) glass_opacity: f32,   // 0.0 (Clear) ..= 1.0 (Tinted/Frosted)
}
const _: () = assert!(size_of::<GlassGlobals>() == 48);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ColorScheme {
    #[default]
    Dark = 0,
    Light = 1,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SweepKind {
    ColorScheme,
    GlassTheme,
}

#[derive(Debug, Clone, Copy)]
pub struct SweepFrame {
    pub origin: [f32; 2],
    pub progress: f32,
    pub lean: f32,
    pub fade: f32,
    pub dusk: f32,
    pub use_stops: bool,
    pub pal_a: [f32; 3],
    pub pal_b: [f32; 3],
    pub pal_c: [f32; 3],
    pub pal_d: [f32; 3],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GlassTheme {
    /// 默认：清冽通透原生 Apple Liquid Glass（对标 bilalgursen/liquid-glass）
    #[default]
    LiquidNative = 0,
    /// 保留初版风味：蓝紫极光糖果液态玻璃
    Candy = 1,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UiLayer {
    /// 内容层（主页效率卡片、Hero Banner 等，可被顶栏与抽屉完全遮挡并受 content_clip_y 裁剪）
    #[default]
    Content = 0,
    /// 浮层（全局顶部导航栏、播放控制底栏、滑出播放列表抽屉、HUD Toast）
    Overlay = 1,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct GlassPanelGpu {
    pub rect: [f32; 4],
    pub style: [f32; 4],
    pub tint: [f32; 4],
    pub interaction: [f32; 4],
    pub icon_info: [f32; 4],
    pub motion: [f32; 4], // [vel_x, vel_y, squircle_n(默认2.8), liquid_knob_flag(0或1)]
}
const _: () = assert!(size_of::<GlassPanelGpu>() == 96);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum IconId {
    None = 0,
    Play = 1,
    Pause = 2,
    Folder = 3,
    Playlist = 4,
    Fullscreen = 5,
    Volume = 6,
    Mute = 7,
    Minimize = 8,
    Maximize = 9,
    Close = 10,
    Grid = 11,
    Vinyl = 12,
    Back = 13,
    AudioTrack = 14,
    Subtitle = 15,
    Sun = 16,
    Moon = 17,
    Settings = 18,
    PrevTrack = 19,
    NextTrack = 20,
}

#[derive(Debug, Clone, Copy)]
pub struct GlassPanel {
    pub layer: UiLayer,
    pub rect: Rect,
    pub corner_radius: f32,
    pub ior_strength: f32,
    pub blur_mix: f32,
    pub opacity: f32,
    pub tint_rgba: [f32; 4],
    pub hover: f32,
    pub press: f32,
    pub glow: f32,
    pub shadow: f32,
    pub icon: IconId,
    pub icon_scale: f32,
    pub progress_fill: Option<f32>,
    pub vel_x: f32,
    pub vel_y: f32,
    pub squircle_n: f32,
    pub liquid_knob: bool,
    pub z_order: i32,
    pub nav_flow: bool,
}

impl GlassPanel {
    pub fn capsule(rect: Rect, radius: f32) -> Self {
        Self {
            layer: UiLayer::Content,
            rect,
            corner_radius: radius,
            ior_strength: 1.0,
            blur_mix: 0.52,
            opacity: 1.0,
            tint_rgba: [0.16, 0.20, 0.28, 0.16],
            hover: 0.0,
            press: 0.0,
            glow: 0.0,
            shadow: 1.0,
            icon: IconId::None,
            icon_scale: 0.42,
            progress_fill: None,
            vel_x: 0.0,
            vel_y: 0.0,
            squircle_n: 2.8,
            liquid_knob: false,
            z_order: 2,
            nav_flow: false,
        }
    }

    pub fn to_gpu(&self) -> GlassPanelGpu {
        let (prog_val, has_prog) = match self.progress_fill {
            Some(p) => (p.clamp(0.0, 1.0), 1.0),
            None => (-1.0, 0.0),
        };
        let mode_flag = if self.nav_flow {
            2.0
        } else if self.liquid_knob {
            1.0
        } else {
            0.0
        };
        GlassPanelGpu {
            rect: self.rect.to_array(),
            style: [
                self.corner_radius,
                self.ior_strength,
                self.blur_mix,
                self.opacity,
            ],
            tint: self.tint_rgba,
            interaction: [self.hover, self.press, self.glow, self.shadow],
            icon_info: [self.icon as i32 as f32, self.icon_scale, prog_val, has_prog],
            motion: [
                self.vel_x,
                self.vel_y,
                self.squircle_n,
                mode_flag,
            ],
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct CoverCard {
    pub cover_id: Option<u64>,
    pub center: [f32; 2],
    pub size: [f32; 2],
    pub tilt_y_rad: f32,
    pub scale: f32,
    pub alpha: f32,
    pub corner_radius: f32,
    pub accent_rgb: [f32; 3],
    pub vinyl_reveal: f32,
    pub reflection_alpha: f32,
    pub hover_glow: f32,
    pub progress_ratio: f32,
    pub spin_angle: f32,
    pub use_live_video: bool,
}

#[derive(Debug, Clone)]
pub struct TextLabel {
    pub layer: UiLayer,
    pub text: String,
    pub x: f32,
    pub y: f32,
    pub max_w: f32,
    pub max_h: f32,
    pub font_size: f32,
    pub line_height: f32,
    pub color: [u8; 4],
    pub bold: bool,
    pub centered: bool,
    pub clip_bounds: Option<[i32; 4]>,
}

pub struct FrameScene<'a> {
    pub time: f32,
    pub dpi_scale: f32,
    pub mouse_pos: [f32; 2],
    pub theme: GlassTheme,
    pub color_scheme: ColorScheme,
    pub glass_clarity: f32,
    pub glass_opacity: f32,
    pub backdrop_blur_strength: f32,
    pub capture_sweep_old: bool,
    pub sweep: Option<SweepFrame>,
    pub content_clip_y: u32,
    pub is_video_mode: bool,
    pub zero_copy_video: bool,
    /// True only while a live video frame is actually bound for the
    /// current page/preview. Cleared on return Home so a stale uploaded
    /// or zero-copy texture can never leak into the Home acrylic field.
    pub has_live_video: bool,
    /// Home vs Playing: acrylic_merge uses a stricter content-presence
    /// threshold on Home so residual alpha cannot punch through.
    pub is_home: bool,
    /// True while a scroll spring is actively moving; pauses deferred font merges.
    pub is_scrolling: bool,
    pub video_rect: Rect,
    pub video_corner_radius: f32,
    pub primary_color: [f32; 3],
    pub secondary_color: [f32; 3],
    pub ambient_intensity: f32,
    pub cards: &'a [CoverCard],
    pub panels: &'a [GlassPanel],
    pub labels: &'a [TextLabel],
}

pub(crate) const MAX_CARDS: usize = 32;
pub(crate) const MAX_GLASS_PANELS: usize = 256;

pub(super) struct BlurStepBind {
    pub(super) bind_group: BindGroup,
    pub(super) _uniform_buf: Buffer,
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) struct TextCacheKey {
    pub(super) text: String,
    pub(super) font_size_bits: u32,
    pub(super) line_height_bits: u32,
    pub(super) max_w_bits: u32,
    pub(super) max_h_bits: u32,
    pub(super) bold: bool,
    pub(super) centered: bool,
}

pub(super) struct CachedTextBuffer {
    pub(super) buffer: glyphon::Buffer,
    pub(super) last_used_frame: u64,
}

