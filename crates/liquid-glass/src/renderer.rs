//! 4-Pass Vulkan-first Liquid Glass compositor:
//! - Pass 1a: Video aspect-fit + subtle edge-extracted Gaussian margin OR CoverFlow ambient aurora
//! - Pass 1b: 3D perspective CoverFlow vinyl discs & rounded thumbnail cards (drawn into `scene_tex`
//!            so floating Liquid Glass UI panels refract & blur them in real time!)
//! - Pass 2:  4-level Dual-Kawase downsample + upsample Gaussian blur pyramid
//! - Pass 3:  Scene passthrough + instanced Apple Liquid Glass (Snell refraction, Cauchy dispersion,
//!            adaptive underlying luminance/hue sampling, Fresnel specular, SDF vector icons)
//! - Pass 4:  Crisp GPU CJK & Latin typography via `glyphon`

use crate::context::GpuContext;
use crate::layout::Rect;
use bytemuck::{Pod, Zeroable};
use glyphon::{
    Attrs, Buffer as TextBuffer, Cache as GlyphonCache, Color as GlyphonColor, Family, FontSystem,
    Metrics, Resolution, Shaping, SwashCache, TextArea, TextAtlas, TextBounds, TextRenderer,
    Viewport, Weight,
};
use std::collections::HashMap;
use std::mem::size_of;
use wgpu::util::DeviceExt;
use wgpu::*;

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct BlurUniforms {
    texel_size: [f32; 2],
    offset: f32,
    _pad: f32,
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
struct SweepUniforms {
    screen_size: [f32; 2],
    origin: [f32; 2],
    progress: f32,
    lean: f32,
    fade: f32,
    time: f32,
    use_stops: f32,
    dusk: f32,
    tight: f32,
    soft: f32,
    pal_a: [f32; 4],
    pal_b: [f32; 4],
    pal_c: [f32; 4],
    pal_d: [f32; 4],
}
const _: () = assert!(size_of::<SweepUniforms>() == 112);

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct CardUniformsPadded {
    screen_size: [f32; 2],
    time: f32,
    spin_angle: f32,
    center_size: [f32; 4],
    tilt_scale_alpha_rad: [f32; 4],
    accent_vinyl: [f32; 4],
    extra: [f32; 4],
    // Pad to 256 bytes for Vulkan minUniformBufferOffsetAlignment compatibility
    _align_pad: [[f32; 4]; 11],
}
const _: () = assert!(size_of::<CardUniformsPadded>() == 256);

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct GlassGlobals {
    screen_size: [f32; 2],
    mouse_pos: [f32; 2],
    time: f32,
    dpi_scale: f32,
    theme_mode: f32,
    light_mode: f32,
}
const _: () = assert!(size_of::<GlassGlobals>() == 32);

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
}
const _: () = assert!(size_of::<GlassPanelGpu>() == 80);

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
}

impl GlassPanel {
    pub fn capsule(rect: Rect, radius: f32) -> Self {
        Self {
            layer: UiLayer::Content,
            rect,
            corner_radius: radius,
            ior_strength: 1.0,
            blur_mix: 0.84,
            opacity: 1.0,
            tint_rgba: [0.16, 0.20, 0.28, 0.16],
            hover: 0.0,
            press: 0.0,
            glow: 0.0,
            shadow: 1.0,
            icon: IconId::None,
            icon_scale: 0.42,
            progress_fill: None,
        }
    }

    pub fn to_gpu(&self) -> GlassPanelGpu {
        let (prog_val, has_prog) = match self.progress_fill {
            Some(p) => (p.clamp(0.0, 1.0), 1.0),
            None => (-1.0, 0.0),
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
    pub capture_sweep_old: bool,
    pub sweep: Option<SweepFrame>,
    pub content_clip_y: u32,
    pub is_video_mode: bool,
    pub zero_copy_video: bool,
    pub video_rect: Rect,
    pub video_corner_radius: f32,
    pub primary_color: [f32; 3],
    pub secondary_color: [f32; 3],
    pub ambient_intensity: f32,
    pub cards: &'a [CoverCard],
    pub panels: &'a [GlassPanel],
    pub labels: &'a [TextLabel],
}

const MAX_CARDS: usize = 32;
const MAX_GLASS_PANELS: usize = 256;

struct BlurStepBind {
    bind_group: BindGroup,
    _uniform_buf: Buffer,
}

#[derive(Clone, PartialEq, Eq)]
struct TextCacheKey {
    text: String,
    font_size_bits: u32,
    line_height_bits: u32,
    max_w_bits: u32,
    max_h_bits: u32,
    bold: bool,
    centered: bool,
}

pub struct LiquidRenderer {
    linear_sampler: Sampler,

    // Pass 1a: Ambient + Video
    ambient_bgl: BindGroupLayout,
    ambient_pipeline: RenderPipeline,
    ambient_uniform_buf: Buffer,
    ambient_bg: BindGroup,
    video_tex: Texture,
    video_view: TextureView,
    video_dims: (u32, u32),
    zero_copy_slots: Option<[(Texture, BindGroup); 3]>,
    active_zero_copy_slot: usize,

    // Pass 1b: 3D CoverFlow / Thumbnail cards
    card_bgl: BindGroupLayout,
    card_pipeline: RenderPipeline,
    card_uniform_buf: Buffer,
    fallback_cover_tex: Texture,
    fallback_cover_bg: BindGroup,
    video_card_bg: BindGroup,
    zero_copy_card_bgs: Option<[BindGroup; 3]>,
    cover_textures: HashMap<u64, (Texture, BindGroup)>,

    // Pass 2 & Passthrough: Mipmap downsample chain (<=5 mip levels)
    blur_bgl: BindGroupLayout,
    downsample_pipeline: RenderPipeline,
    passthrough_pipeline: RenderPipeline,
    down_steps: Vec<BlurStepBind>,
    passthrough_bg: BindGroup,
    passthrough_dummy_buf: Buffer,

    // Pass 3: Instanced Liquid Glass
    glass_bgl: BindGroupLayout,
    glass_pipeline: RenderPipeline,
    glass_globals_buf: Buffer,
    glass_instance_buf: Buffer,
    glass_bg: BindGroup,

    // Pass 5 (on-demand only): Glass-Sweep full-screen theme transition
    sweep_bgl: BindGroupLayout,
    sweep_pipeline: RenderPipeline,
    sweep_uniform_buf: Buffer,
    sweep_bg: BindGroup,

    // Pass 4: Glyphon GPU Typography (split by UiLayer so Overlay glass strictly occludes Content text)
    font_system: FontSystem,
    swash_cache: SwashCache,
    glyphon_viewport: Viewport,
    text_atlas: TextAtlas,
    overlay_text_atlas: TextAtlas,
    text_renderer: TextRenderer,
    overlay_text_renderer: TextRenderer,
    text_pool: Vec<TextBuffer>,
    text_cache: Vec<TextCacheKey>,
    overlay_text_pool: Vec<TextBuffer>,
    overlay_text_cache: Vec<TextCacheKey>,
    frame_counter: u64,
    cjk_family_name: Option<String>,
}

impl LiquidRenderer {
    pub fn new(ctx: &GpuContext) -> Self {
        let device = &ctx.device;
        let queue = &ctx.queue;
        let target_format = ctx.config.format;

        let linear_sampler = device.create_sampler(&SamplerDescriptor {
            label: Some("liquid_linear_sampler"),
            address_mode_u: AddressMode::ClampToEdge,
            address_mode_v: AddressMode::ClampToEdge,
            address_mode_w: AddressMode::ClampToEdge,
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            mipmap_filter: MipmapFilterMode::Linear,
            ..Default::default()
        });

        // Initial 2x2 dark video texture
        let (video_tex, video_view) = Self::create_rgba_texture(
            device,
            queue,
            2,
            2,
            &[16, 18, 26, 255, 16, 18, 26, 255, 16, 18, 26, 255, 16, 18, 26, 255],
            "video_frame_tex",
        );

        // --- Pass 1a: Ambient + Video pipeline ---
        let ambient_shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("ambient_video_wgsl"),
            source: ShaderSource::Wgsl(include_str!("shaders/ambient_video.wgsl").into()),
        });
        let ambient_bgl = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("ambient_bgl"),
            entries: &[
                Self::tex_bgl_entry(0),
                Self::sampler_bgl_entry(1),
                Self::uniform_bgl_entry(2, false, size_of::<AmbientUniforms>() as u64),
            ],
        });
        let ambient_pl = device.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("ambient_pl"),
            bind_group_layouts: &[Some(&ambient_bgl)],
            immediate_size: 0,
        });
        let ambient_pipeline = Self::make_fullscreen_pipeline(
            device,
            &ambient_pl,
            &ambient_shader,
            "vs_main",
            "fs_main",
            target_format,
            None,
        );
        let ambient_uniform_buf = device.create_buffer(&BufferDescriptor {
            label: Some("ambient_uniform_buf"),
            size: size_of::<AmbientUniforms>() as u64,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let ambient_bg = device.create_bind_group(&BindGroupDescriptor {
            label: Some("ambient_bg"),
            layout: &ambient_bgl,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureView(&video_view),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::Sampler(&linear_sampler),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: ambient_uniform_buf.as_entire_binding(),
                },
            ],
        });

        // --- Pass 1b: 3D CoverFlow / Thumbnail Card pipeline ---
        let card_shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("card_3d_wgsl"),
            source: ShaderSource::Wgsl(include_str!("shaders/card_3d.wgsl").into()),
        });
        let card_bgl = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("card_bgl"),
            entries: &[
                Self::tex_bgl_entry(0),
                Self::sampler_bgl_entry(1),
                Self::uniform_bgl_entry(2, true, size_of::<CardUniformsPadded>() as u64),
            ],
        });
        let card_pl = device.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("card_pl"),
            bind_group_layouts: &[Some(&card_bgl)],
            immediate_size: 0,
        });
        let card_pipeline = Self::make_fullscreen_pipeline(
            device,
            &card_pl,
            &card_shader,
            "vs_card",
            "fs_card",
            target_format,
            Some(BlendState::ALPHA_BLENDING),
        );
        let card_uniform_buf = device.create_buffer(&BufferDescriptor {
            label: Some("card_dynamic_uniform_buf"),
            size: (size_of::<CardUniformsPadded>() * MAX_CARDS) as u64,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let (fallback_cover_tex, fallback_cover_view) = Self::create_rgba_texture(
            device,
            queue,
            2,
            2,
            &[60, 110, 210, 255, 110, 70, 220, 255, 40, 150, 190, 255, 90, 60, 180, 255],
            "fallback_cover_tex",
        );
        let fallback_cover_bg = Self::make_card_bg(
            device,
            &card_bgl,
            &fallback_cover_view,
            &linear_sampler,
            &card_uniform_buf,
        );
        let video_card_bg = Self::make_card_bg(
            device,
            &card_bgl,
            &video_view,
            &linear_sampler,
            &card_uniform_buf,
        );

        // --- Pass 2: Dual-Kawase Blur & Passthrough ---
        let blur_shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("blur_wgsl"),
            source: ShaderSource::Wgsl(include_str!("shaders/blur.wgsl").into()),
        });
        let blur_bgl = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("blur_bgl"),
            entries: &[
                Self::tex_bgl_entry(0),
                Self::sampler_bgl_entry(1),
                Self::uniform_bgl_entry(2, false, size_of::<BlurUniforms>() as u64),
            ],
        });
        let blur_pl = device.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("blur_pl"),
            bind_group_layouts: &[Some(&blur_bgl)],
            immediate_size: 0,
        });
        let downsample_pipeline = Self::make_fullscreen_pipeline(
            device,
            &blur_pl,
            &blur_shader,
            "vs_fullscreen",
            "fs_downsample",
            target_format,
            None,
        );
        let passthrough_pipeline = Self::make_fullscreen_pipeline(
            device,
            &blur_pl,
            &blur_shader,
            "vs_fullscreen",
            "fs_passthrough",
            target_format,
            None,
        );

        let passthrough_dummy_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("passthrough_dummy_buf"),
            contents: bytemuck::bytes_of(&BlurUniforms {
                texel_size: [1.0, 1.0],
                offset: 0.0,
                _pad: 0.0,
            }),
            usage: BufferUsages::UNIFORM,
        });

        let (down_steps, passthrough_bg) = Self::build_blur_chain(
            device,
            &blur_bgl,
            &linear_sampler,
            &passthrough_dummy_buf,
            ctx,
        );

        // --- Pass 3: Instanced Liquid Glass ---
        let glass_shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("liquid_glass_wgsl"),
            source: ShaderSource::Wgsl(include_str!("shaders/liquid_glass.wgsl").into()),
        });
        let glass_bgl = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("glass_bgl"),
            entries: &[
                Self::tex_bgl_entry(0),
                Self::tex_bgl_entry(1),
                Self::sampler_bgl_entry(2),
                Self::uniform_bgl_entry(3, false, size_of::<GlassGlobals>() as u64),
            ],
        });
        let glass_pl = device.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("glass_pl"),
            bind_group_layouts: &[Some(&glass_bgl)],
            immediate_size: 0,
        });
        let glass_globals_buf = device.create_buffer(&BufferDescriptor {
            label: Some("glass_globals_buf"),
            size: size_of::<GlassGlobals>() as u64,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let glass_instance_buf = device.create_buffer(&BufferDescriptor {
            label: Some("glass_instance_buf"),
            size: (size_of::<GlassPanelGpu>() * MAX_GLASS_PANELS) as u64,
            usage: BufferUsages::VERTEX | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let instance_layout = VertexBufferLayout {
            array_stride: size_of::<GlassPanelGpu>() as BufferAddress,
            step_mode: VertexStepMode::Instance,
            attributes: &[
                VertexAttribute {
                    format: VertexFormat::Float32x4,
                    offset: 0,
                    shader_location: 0,
                },
                VertexAttribute {
                    format: VertexFormat::Float32x4,
                    offset: 16,
                    shader_location: 1,
                },
                VertexAttribute {
                    format: VertexFormat::Float32x4,
                    offset: 32,
                    shader_location: 2,
                },
                VertexAttribute {
                    format: VertexFormat::Float32x4,
                    offset: 48,
                    shader_location: 3,
                },
                VertexAttribute {
                    format: VertexFormat::Float32x4,
                    offset: 64,
                    shader_location: 4,
                },
            ],
        };

        let glass_pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("liquid_glass_pipeline"),
            layout: Some(&glass_pl),
            vertex: VertexState {
                module: &glass_shader,
                entry_point: Some("vs_glass"),
                buffers: &[Some(instance_layout)],
                compilation_options: PipelineCompilationOptions::default(),
            },
            fragment: Some(FragmentState {
                module: &glass_shader,
                entry_point: Some("fs_glass"),
                targets: &[Some(ColorTargetState {
                    format: target_format,
                    blend: Some(BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: ColorWrites::ALL,
                })],
                compilation_options: PipelineCompilationOptions::default(),
            }),
            primitive: PrimitiveState::default(),
            depth_stencil: None,
            multisample: MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let glass_bg = Self::build_glass_bg(
            device,
            &glass_bgl,
            &linear_sampler,
            &glass_globals_buf,
            ctx,
        );

        // --- Pass 5 (on-demand): Glass-Sweep transition pipeline ---
        let sweep_shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("sweep_wgsl"),
            source: ShaderSource::Wgsl(include_str!("shaders/sweep.wgsl").into()),
        });
        let sweep_bgl = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("sweep_bgl"),
            entries: &[
                Self::tex_bgl_entry(0),
                Self::tex_bgl_entry(1),
                Self::sampler_bgl_entry(2),
                Self::uniform_bgl_entry(3, false, size_of::<SweepUniforms>() as u64),
            ],
        });
        let sweep_pl = device.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("sweep_pl"),
            bind_group_layouts: &[Some(&sweep_bgl)],
            immediate_size: 0,
        });
        let sweep_pipeline = Self::make_fullscreen_pipeline(
            device,
            &sweep_pl,
            &sweep_shader,
            "vs_sweep",
            "fs_sweep",
            target_format,
            None,
        );
        let sweep_uniform_buf = device.create_buffer(&BufferDescriptor {
            label: Some("sweep_uniform_buf"),
            size: size_of::<SweepUniforms>() as u64,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sweep_bg = Self::build_sweep_bg(
            device,
            &sweep_bgl,
            &linear_sampler,
            &sweep_uniform_buf,
            ctx,
        );

        // --- Pass 4: Glyphon GPU Typography ---
        let font_system = FontSystem::new();
        let preferred_candidates = [
            "Microsoft YaHei UI",
            "Microsoft YaHei",
            "PingFang SC",
            "DengXian",
            "SimHei",
        ];
        let mut cjk_family_name = None;
        for cand in preferred_candidates {
            let exists = font_system
                .db()
                .faces()
                .any(|f| f.families.iter().any(|(name, _)| name.eq_ignore_ascii_case(cand)));
            if exists {
                cjk_family_name = Some(cand.to_string());
                break;
            }
        }
        log::info!("Selected UI typography family: {:?}", cjk_family_name);

        let swash_cache = SwashCache::new();
        let glyphon_cache = GlyphonCache::new(device);
        let glyphon_viewport = Viewport::new(device, &glyphon_cache);
        let mut text_atlas = TextAtlas::new(device, queue, &glyphon_cache, target_format);
        let mut overlay_text_atlas = TextAtlas::new(device, queue, &glyphon_cache, target_format);
        let text_renderer =
            TextRenderer::new(&mut text_atlas, device, MultisampleState::default(), None);
        let overlay_text_renderer = TextRenderer::new(
            &mut overlay_text_atlas,
            device,
            MultisampleState::default(),
            None,
        );

        Self {
            linear_sampler,
            ambient_bgl,
            ambient_pipeline,
            ambient_uniform_buf,
            ambient_bg,
            video_tex,
            video_view,
            video_dims: (2, 2),
            zero_copy_slots: None,
            active_zero_copy_slot: 0,
            card_bgl,
            card_pipeline,
            card_uniform_buf,
            fallback_cover_tex,
            fallback_cover_bg,
            video_card_bg,
            zero_copy_card_bgs: None,
            cover_textures: HashMap::new(),
            blur_bgl,
            downsample_pipeline,
            passthrough_pipeline,
            down_steps,
            passthrough_bg,
            passthrough_dummy_buf,
            glass_bgl,
            glass_pipeline,
            glass_globals_buf,
            glass_instance_buf,
            glass_bg,
            sweep_bgl,
            sweep_pipeline,
            sweep_uniform_buf,
            sweep_bg,
            font_system,
            swash_cache,
            glyphon_viewport,
            text_atlas,
            overlay_text_atlas,
            text_renderer,
            overlay_text_renderer,
            text_pool: Vec::new(),
            text_cache: Vec::new(),
            overlay_text_pool: Vec::new(),
            overlay_text_cache: Vec::new(),
            frame_counter: 0,
            cjk_family_name,
        }
    }

    pub fn notify_resized(&mut self, ctx: &GpuContext) {
        let (down_steps, passthrough_bg) = Self::build_blur_chain(
            &ctx.device,
            &self.blur_bgl,
            &self.linear_sampler,
            &self.passthrough_dummy_buf,
            ctx,
        );
        self.down_steps = down_steps;
        self.passthrough_bg = passthrough_bg;
        self.glass_bg = Self::build_glass_bg(
            &ctx.device,
            &self.glass_bgl,
            &self.linear_sampler,
            &self.glass_globals_buf,
            ctx,
        );
        self.sweep_bg = Self::build_sweep_bg(
            &ctx.device,
            &self.sweep_bgl,
            &self.linear_sampler,
            &self.sweep_uniform_buf,
            ctx,
        );
    }

    /// Binds a triple-buffered ring of zero-copy shared VRAM textures.
    pub fn set_zero_copy_video_ring(&mut self, ctx: &GpuContext, textures: [Texture; 3]) {
        let mut card_bgs: Vec<BindGroup> = Vec::with_capacity(3);
        let mut make_slot = |tex: Texture| -> (Texture, BindGroup) {
            let view = tex.create_view(&TextureViewDescriptor::default());
            let bg = ctx.device.create_bind_group(&BindGroupDescriptor {
                label: Some("zero_copy_ambient_bg"),
                layout: &self.ambient_bgl,
                entries: &[
                    BindGroupEntry {
                        binding: 0,
                        resource: BindingResource::TextureView(&view),
                    },
                    BindGroupEntry {
                        binding: 1,
                        resource: BindingResource::Sampler(&self.linear_sampler),
                    },
                    BindGroupEntry {
                        binding: 2,
                        resource: self.ambient_uniform_buf.as_entire_binding(),
                    },
                ],
            });
            card_bgs.push(Self::make_card_bg(
                &ctx.device,
                &self.card_bgl,
                &view,
                &self.linear_sampler,
                &self.card_uniform_buf,
            ));
            (tex, bg)
        };
        let [t0, t1, t2] = textures;
        self.zero_copy_slots = Some([make_slot(t0), make_slot(t1), make_slot(t2)]);
        self.zero_copy_card_bgs = <[BindGroup; 3]>::try_from(card_bgs).ok();
        self.active_zero_copy_slot = 0;
    }

    pub fn select_zero_copy_slot(&mut self, slot: usize) {
        self.active_zero_copy_slot = slot % 3;
    }

    pub fn clear_zero_copy_ring(&mut self) {
        self.zero_copy_slots = None;
        self.zero_copy_card_bgs = None;
    }

    /// Uploads a 256-byte row-aligned `rgb0` decoded video frame into Vulkan texture memory (SW fallback).
    pub fn upload_video_frame(
        &mut self,
        ctx: &GpuContext,
        width: u32,
        height: u32,
        padded_bytes_per_row: u32,
        pixels: &[u8],
    ) {
        if width == 0 || height == 0 {
            return;
        }
        let needed = (padded_bytes_per_row as usize).saturating_mul(height as usize);
        if pixels.len() < needed {
            return;
        }

        if self.video_dims != (width, height) {
            let tex = ctx.device.create_texture(&TextureDescriptor {
                label: Some("video_frame_tex"),
                size: Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format: TextureFormat::Rgba8Unorm,
                usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let view = tex.create_view(&TextureViewDescriptor::default());
            self.ambient_bg = ctx.device.create_bind_group(&BindGroupDescriptor {
                label: Some("ambient_bg"),
                layout: &self.ambient_bgl,
                entries: &[
                    BindGroupEntry {
                        binding: 0,
                        resource: BindingResource::TextureView(&view),
                    },
                    BindGroupEntry {
                        binding: 1,
                        resource: BindingResource::Sampler(&self.linear_sampler),
                    },
                    BindGroupEntry {
                        binding: 2,
                        resource: self.ambient_uniform_buf.as_entire_binding(),
                    },
                ],
            });
            self.video_card_bg = Self::make_card_bg(
                &ctx.device,
                &self.card_bgl,
                &view,
                &self.linear_sampler,
                &self.card_uniform_buf,
            );
            self.video_tex = tex;
            self.video_view = view;
            self.video_dims = (width, height);
        }

        ctx.queue.write_texture(
            TexelCopyTextureInfo {
                texture: &self.video_tex,
                mip_level: 0,
                origin: Origin3d::ZERO,
                aspect: TextureAspect::All,
            },
            &pixels[..needed],
            TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded_bytes_per_row),
                rows_per_image: Some(height),
            },
            Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
    }

    /// Registers or updates a thumbnail cover texture for efficiency grid & 3D CoverFlow discs.
    pub fn upload_cover_art(
        &mut self,
        ctx: &GpuContext,
        cover_id: u64,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) {
        if width == 0 || height == 0 || rgba.len() < (width * height * 4) as usize {
            return;
        }
        let (tex, view) =
            Self::create_rgba_texture(&ctx.device, &ctx.queue, width, height, rgba, "cover_art");
        let bg = Self::make_card_bg(
            &ctx.device,
            &self.card_bgl,
            &view,
            &self.linear_sampler,
            &self.card_uniform_buf,
        );
        self.cover_textures.insert(cover_id, (tex, bg));
    }

    pub fn has_cover_art(&self, cover_id: u64) -> bool {
        self.cover_textures.contains_key(&cover_id)
    }

    pub fn render_frame(&mut self, ctx: &mut GpuContext, scene: &FrameScene<'_>) -> Result<(), String> {
        let sw_w = ctx.config.width;
        let sw_h = ctx.config.height;
        if sw_w == 0 || sw_h == 0 {
            return Ok(());
        }

        let frame = match ctx.surface.get_current_texture() {
            CurrentSurfaceTexture::Success(f) | CurrentSurfaceTexture::Suboptimal(f) => f,
            CurrentSurfaceTexture::Timeout | CurrentSurfaceTexture::Occluded => return Ok(()),
            CurrentSurfaceTexture::Outdated => {
                ctx.surface.configure(&ctx.device, &ctx.config);
                return Ok(());
            }
            CurrentSurfaceTexture::Lost => {
                ctx.surface.configure(&ctx.device, &ctx.config);
                return Ok(());
            }
            CurrentSurfaceTexture::Validation => {
                return Err("Surface validation error".to_string());
            }
        };

        let screen_size = [sw_w as f32, sw_h as f32];

        // 1. Upload Ambient / Video uniforms
        let mode_val = if !scene.is_video_mode {
            0.0
        } else if scene.zero_copy_video && self.zero_copy_slots.is_some() {
            2.0
        } else {
            1.0
        };
        let light_mode = match scene.color_scheme {
            ColorScheme::Dark => 0.0,
            ColorScheme::Light => 1.0,
        };
        let amb_u = AmbientUniforms {
            screen_size,
            time: scene.time,
            mode: mode_val,
            video_rect: scene.video_rect.to_array(),
            primary_color: [
                scene.primary_color[0],
                scene.primary_color[1],
                scene.primary_color[2],
                scene.ambient_intensity,
            ],
            secondary_color: [
                scene.secondary_color[0],
                scene.secondary_color[1],
                scene.secondary_color[2],
                scene.video_corner_radius,
            ],
            extra: [light_mode, 0.0, 0.0, 0.0],
        };
        ctx.queue
            .write_buffer(&self.ambient_uniform_buf, 0, bytemuck::bytes_of(&amb_u));

        // 2. Upload 3D CoverFlow / Thumbnail Card uniforms
        let card_count = scene.cards.len().min(MAX_CARDS);
        if card_count > 0 {
            let mut card_buf_data = Vec::with_capacity(card_count);
            for c in &scene.cards[..card_count] {
                let has_tex = c
                    .cover_id
                    .map(|id| self.cover_textures.contains_key(&id))
                    .unwrap_or(false);
                card_buf_data.push(CardUniformsPadded {
                    screen_size,
                    time: scene.time,
                    spin_angle: c.spin_angle,
                    center_size: [c.center[0], c.center[1], c.size[0], c.size[1]],
                    tilt_scale_alpha_rad: [c.tilt_y_rad, c.scale, c.alpha, c.corner_radius],
                    accent_vinyl: [
                        c.accent_rgb[0],
                        c.accent_rgb[1],
                        c.accent_rgb[2],
                        c.vinyl_reveal,
                    ],
                    extra: [
                        c.reflection_alpha,
                        if c.use_live_video || has_tex { 1.0 } else { 0.0 },
                        c.hover_glow,
                        c.progress_ratio,
                    ],
                    _align_pad: [[0.0; 4]; 11],
                });
            }
            ctx.queue.write_buffer(
                &self.card_uniform_buf,
                0,
                bytemuck::cast_slice(&card_buf_data),
            );
        }

        // 3. Upload Liquid Glass globals & panel instances
        let theme_mode = match scene.theme {
            GlassTheme::LiquidNative => 0.0,
            GlassTheme::Candy => 1.0,
        };
        let globals = GlassGlobals {
            screen_size,
            mouse_pos: scene.mouse_pos,
            time: scene.time,
            dpi_scale: scene.dpi_scale,
            theme_mode,
            light_mode,
        };
        ctx.queue
            .write_buffer(&self.glass_globals_buf, 0, bytemuck::bytes_of(&globals));

        let total_panel_count = scene.panels.len().min(MAX_GLASS_PANELS);
        let mut content_panel_count = 0usize;
        if total_panel_count > 0 {
            let mut gpu_panels: Vec<GlassPanelGpu> = Vec::with_capacity(total_panel_count);
            for p in scene.panels[..total_panel_count]
                .iter()
                .filter(|p| p.layer == UiLayer::Content)
            {
                gpu_panels.push(p.to_gpu());
            }
            content_panel_count = gpu_panels.len();
            for p in scene.panels[..total_panel_count]
                .iter()
                .filter(|p| p.layer == UiLayer::Overlay)
            {
                gpu_panels.push(p.to_gpu());
            }
            ctx.queue.write_buffer(
                &self.glass_instance_buf,
                0,
                bytemuck::cast_slice(&gpu_panels),
            );
        }
        let overlay_panel_count = total_panel_count.saturating_sub(content_panel_count);

        // 4. Prepare layered Glyphon text buffers (Content vs Overlay)
        let mut content_labels: Vec<&TextLabel> = Vec::new();
        let mut overlay_labels: Vec<&TextLabel> = Vec::new();
        for lbl in scene.labels {
            match lbl.layer {
                UiLayer::Content => content_labels.push(lbl),
                UiLayer::Overlay => overlay_labels.push(lbl),
            }
        }

        if !scene.labels.is_empty() {
            self.glyphon_viewport.update(
                &ctx.queue,
                Resolution {
                    width: sw_w,
                    height: sw_h,
                },
            );
            let family = match &self.cjk_family_name {
                Some(name) => Family::Name(name.as_str()),
                None => Family::SansSerif,
            };
            if !content_labels.is_empty() {
                Self::prepare_text_layer(
                    &mut self.font_system,
                    &mut self.swash_cache,
                    &mut self.text_atlas,
                    &self.glyphon_viewport,
                    &mut self.text_renderer,
                    &mut self.text_pool,
                    &mut self.text_cache,
                    &family,
                    &ctx.device,
                    &ctx.queue,
                    sw_w,
                    sw_h,
                    &content_labels,
                );
            }
            if !overlay_labels.is_empty() {
                Self::prepare_text_layer(
                    &mut self.font_system,
                    &mut self.swash_cache,
                    &mut self.overlay_text_atlas,
                    &self.glyphon_viewport,
                    &mut self.overlay_text_renderer,
                    &mut self.overlay_text_pool,
                    &mut self.overlay_text_cache,
                    &family,
                    &ctx.device,
                    &ctx.queue,
                    sw_w,
                    sw_h,
                    &overlay_labels,
                );
            }
        }

        // --- Record GPU Command Buffer ---
        let mut encoder = ctx
            .device
            .create_command_encoder(&CommandEncoderDescriptor {
                label: Some("liquid_frame_encoder"),
            });

        let swapchain_view = frame.texture.create_view(&TextureViewDescriptor::default());
        let active_amb_bg = if scene.zero_copy_video {
            self.zero_copy_slots
                .as_ref()
                .map(|slots| &slots[self.active_zero_copy_slot % 3].1)
                .unwrap_or(&self.ambient_bg)
        } else {
            &self.ambient_bg
        };

        let use_sweep_target = scene.capture_sweep_old || scene.sweep.is_some();
        let need_blur = total_panel_count > 0;
        let pure_video_fast_path =
            !need_blur && card_count == 0 && scene.labels.is_empty() && !use_sweep_target;
        let clip_y = scene.content_clip_y.min(sw_h.saturating_sub(1));

        if pure_video_fast_path {
            // Single-pass direct render to swapchain when HUD/controls are hidden (1 RenderPass total)
            let mut rpass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("pass1_direct_video"),
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: &swapchain_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: Operations {
                        load: LoadOp::Clear(Color::BLACK),
                        store: StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            rpass.set_pipeline(&self.ambient_pipeline);
            rpass.set_bind_group(0, active_amb_bg, &[]);
            rpass.draw(0..3, 0..1);
        } else {
            // PASS 1 (into offscreen `scene_tex` mip 0): Ambient/Video + 3D CoverFlow Cards
            {
                let mut rpass = encoder.begin_render_pass(&RenderPassDescriptor {
                    label: Some("pass1_scene"),
                    color_attachments: &[Some(RenderPassColorAttachment {
                        view: ctx.targets.scene_base_view(),
                        depth_slice: None,
                        resolve_target: None,
                        ops: Operations {
                            load: LoadOp::Clear(Color::BLACK),
                            store: StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                rpass.set_pipeline(&self.ambient_pipeline);
                rpass.set_bind_group(0, active_amb_bg, &[]);
                rpass.draw(0..3, 0..1);

                if card_count > 0 {
                    rpass.set_pipeline(&self.card_pipeline);
                    for (i, card) in scene.cards[..card_count].iter().enumerate() {
                        let dyn_offset = (i * size_of::<CardUniformsPadded>()) as u32;
                        let bg = if card.use_live_video {
                            if scene.zero_copy_video {
                                self.zero_copy_card_bgs
                                    .as_ref()
                                    .map(|bgs| &bgs[self.active_zero_copy_slot % 3])
                                    .unwrap_or(&self.video_card_bg)
                            } else {
                                &self.video_card_bg
                            }
                        } else {
                            card.cover_id
                                .and_then(|id| self.cover_textures.get(&id).map(|(_, b)| b))
                                .unwrap_or(&self.fallback_cover_bg)
                        };
                        rpass.set_bind_group(0, bg, &[dyn_offset]);
                        rpass.draw(0..6, 0..1);
                    }
                }
            }

            // PASS 2: Generate <=5-level mip chain on `scene_tex` (only when Glass panels are visible)
            if need_blur {
                for (idx, step) in self.down_steps.iter().enumerate() {
                    let target_view = &ctx.targets.scene_mip_views[idx + 1].0;
                    let mut rpass = encoder.begin_render_pass(&RenderPassDescriptor {
                        label: Some("pass2_mip_downsample"),
                        color_attachments: &[Some(RenderPassColorAttachment {
                            view: target_view,
                            depth_slice: None,
                            resolve_target: None,
                            ops: Operations {
                                load: LoadOp::Clear(Color::BLACK),
                                store: StoreOp::Store,
                            },
                        })],
                        depth_stencil_attachment: None,
                        timestamp_writes: None,
                        occlusion_query_set: None,
                        multiview_mask: None,
                    });
                    rpass.set_pipeline(&self.downsample_pipeline);
                    rpass.set_bind_group(0, &step.bind_group, &[]);
                    rpass.draw(0..3, 0..1);
                }
            }

            // PASS 3 & 4 (into Swapchain, or offscreen sweep_old / sweep_new during theme sweep)
            let target_view: &TextureView = if scene.capture_sweep_old {
                &ctx.targets.sweep_old_view
            } else if scene.sweep.is_some() {
                &ctx.targets.sweep_new_view
            } else {
                &swapchain_view
            };
            {
                let mut rpass = encoder.begin_render_pass(&RenderPassDescriptor {
                    label: Some("pass3_final_composite"),
                    color_attachments: &[Some(RenderPassColorAttachment {
                        view: target_view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: Operations {
                            load: LoadOp::Clear(Color::BLACK),
                            store: StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });

                // Draw crisp background scene below top bar, and clean ambient above clip_y
                if clip_y > 0 {
                    rpass.set_scissor_rect(0, 0, sw_w, clip_y);
                    rpass.set_pipeline(&self.ambient_pipeline);
                    rpass.set_bind_group(0, active_amb_bg, &[]);
                    rpass.draw(0..3, 0..1);

                    rpass.set_scissor_rect(0, clip_y, sw_w, sw_h - clip_y);
                    rpass.set_pipeline(&self.passthrough_pipeline);
                    rpass.set_bind_group(0, &self.passthrough_bg, &[]);
                    rpass.draw(0..3, 0..1);

                    rpass.set_scissor_rect(0, 0, sw_w, sw_h);
                } else {
                    rpass.set_pipeline(&self.passthrough_pipeline);
                    rpass.set_bind_group(0, &self.passthrough_bg, &[]);
                    rpass.draw(0..3, 0..1);
                }

                // Layer 0 (Content): Scissored below top bar, drawn BEFORE Overlay glass so Overlay cleanly occludes it
                if content_panel_count > 0 || card_count > 0 || !content_labels.is_empty() {
                    if clip_y > 0 {
                        rpass.set_scissor_rect(0, clip_y, sw_w, sw_h - clip_y);
                    }
                    if content_panel_count > 0 {
                        rpass.set_pipeline(&self.glass_pipeline);
                        rpass.set_bind_group(0, &self.glass_bg, &[]);
                        rpass.set_vertex_buffer(0, self.glass_instance_buf.slice(..));
                        rpass.draw(0..6, 0..(content_panel_count as u32));
                    }
                    if card_count > 0 {
                        rpass.set_pipeline(&self.card_pipeline);
                        for (i, card) in scene.cards[..card_count].iter().enumerate() {
                            let dyn_offset = (i * size_of::<CardUniformsPadded>()) as u32;
                            let bg = card
                                .cover_id
                                .and_then(|id| self.cover_textures.get(&id).map(|(_, b)| b))
                                .unwrap_or(&self.fallback_cover_bg);
                            rpass.set_bind_group(0, bg, &[dyn_offset]);
                            rpass.draw(0..6, 0..1);
                        }
                    }
                    if !content_labels.is_empty() {
                        let _ = self.text_renderer.render(
                            &self.text_atlas,
                            &self.glyphon_viewport,
                            &mut rpass,
                        );
                    }
                    if clip_y > 0 {
                        rpass.set_scissor_rect(0, 0, sw_w, sw_h);
                    }
                }

                // Layer 1 (Overlay): Top bar, floating playback dock, slide-over drawer, HUD toasts
                if overlay_panel_count > 0 {
                    rpass.set_pipeline(&self.glass_pipeline);
                    rpass.set_bind_group(0, &self.glass_bg, &[]);
                    rpass.set_vertex_buffer(0, self.glass_instance_buf.slice(..));
                    rpass.draw(
                        0..6,
                        (content_panel_count as u32)..(total_panel_count as u32),
                    );
                }
                if !overlay_labels.is_empty() {
                    let _ = self.overlay_text_renderer.render(
                        &self.overlay_text_atlas,
                        &self.glyphon_viewport,
                        &mut rpass,
                    );
                }
            }

            if use_sweep_target {
                let sw = scene.sweep.unwrap_or(SweepFrame {
                    origin: [screen_size[0] * 0.5, 40.0],
                    progress: 0.0,
                    lean: 0.0,
                    fade: 1.0,
                    dusk: 0.0,
                    use_stops: false,
                    pal_a: [0.0; 3],
                    pal_b: [0.0; 3],
                    pal_c: [0.0; 3],
                    pal_d: [0.0; 3],
                });
                let su = SweepUniforms {
                    screen_size,
                    origin: sw.origin,
                    progress: sw.progress,
                    lean: sw.lean,
                    fade: sw.fade,
                    time: scene.time,
                    use_stops: if sw.use_stops { 1.0 } else { 0.0 },
                    dusk: sw.dusk,
                    tight: 28.0,
                    soft: 1.2,
                    pal_a: [sw.pal_a[0], sw.pal_a[1], sw.pal_a[2], 1.0],
                    pal_b: [sw.pal_b[0], sw.pal_b[1], sw.pal_b[2], 1.0],
                    pal_c: [sw.pal_c[0], sw.pal_c[1], sw.pal_c[2], 1.0],
                    pal_d: [sw.pal_d[0], sw.pal_d[1], sw.pal_d[2], 1.0],
                };
                ctx.queue
                    .write_buffer(&self.sweep_uniform_buf, 0, bytemuck::bytes_of(&su));

                let mut rpass = encoder.begin_render_pass(&RenderPassDescriptor {
                    label: Some("pass5_glass_sweep"),
                    color_attachments: &[Some(RenderPassColorAttachment {
                        view: &swapchain_view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: Operations {
                            load: LoadOp::Clear(Color::BLACK),
                            store: StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                rpass.set_pipeline(&self.sweep_pipeline);
                rpass.set_bind_group(0, &self.sweep_bg, &[]);
                rpass.draw(0..3, 0..1);
            }
        }

        ctx.queue.submit(Some(encoder.finish()));
        ctx.queue.present(frame);
        self.frame_counter = self.frame_counter.wrapping_add(1);
        if self.frame_counter % 60 == 0 {
            self.text_atlas.trim();
            self.overlay_text_atlas.trim();
        }
        let _ = &self.fallback_cover_tex;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn prepare_text_layer(
        font_system: &mut FontSystem,
        swash_cache: &mut SwashCache,
        text_atlas: &mut TextAtlas,
        glyphon_viewport: &Viewport,
        renderer: &mut TextRenderer,
        text_pool: &mut Vec<TextBuffer>,
        text_cache: &mut Vec<TextCacheKey>,
        family: &Family<'_>,
        device: &Device,
        queue: &Queue,
        sw_w: u32,
        sw_h: u32,
        labels: &[&TextLabel],
    ) {
        if labels.is_empty() {
            return;
        }
        while text_pool.len() < labels.len() {
            text_pool.push(TextBuffer::new(font_system, Metrics::new(14.0, 20.0)));
        }

        for (i, lbl) in labels.iter().enumerate() {
            let key = TextCacheKey {
                text: lbl.text.clone(),
                font_size_bits: lbl.font_size.max(8.0).to_bits(),
                line_height_bits: lbl.line_height.max(10.0).to_bits(),
                max_w_bits: lbl.max_w.max(16.0).to_bits(),
                max_h_bits: lbl.max_h.max(12.0).to_bits(),
                bold: lbl.bold,
                centered: lbl.centered,
            };
            let needs_recreate = text_cache.get(i) != Some(&key);
            if needs_recreate {
                let buf = &mut text_pool[i];
                buf.set_metrics(Metrics::new(
                    lbl.font_size.max(8.0),
                    lbl.line_height.max(10.0),
                ));
                buf.set_size(Some(lbl.max_w.max(16.0)), Some(lbl.max_h.max(12.0)));
                let mut attrs = Attrs::new().family(*family);
                if lbl.bold {
                    attrs = attrs.weight(Weight::SEMIBOLD);
                }
                let align = if lbl.centered {
                    Some(glyphon::cosmic_text::Align::Center)
                } else {
                    None
                };
                buf.set_text(&lbl.text, &attrs, Shaping::Advanced, align);
                buf.shape_until_scroll(font_system, false);
                if i < text_cache.len() {
                    text_cache[i] = key;
                } else {
                    text_cache.push(key);
                }
            }
        }

        let mut areas = Vec::with_capacity(labels.len());
        for (i, lbl) in labels.iter().enumerate() {
            let bounds = match lbl.clip_bounds {
                Some([l, t, r, b]) => TextBounds {
                    left: l,
                    top: t,
                    right: r,
                    bottom: b,
                },
                None => TextBounds {
                    left: 0,
                    top: 0,
                    right: sw_w as i32,
                    bottom: sw_h as i32,
                },
            };
            areas.push(TextArea {
                buffer: &text_pool[i],
                left: lbl.x,
                top: lbl.y,
                scale: 1.0,
                bounds,
                default_color: GlyphonColor::rgba(
                    lbl.color[0],
                    lbl.color[1],
                    lbl.color[2],
                    lbl.color[3],
                ),
                custom_glyphs: &[],
            });
        }

        let _ = renderer.prepare(
            device,
            queue,
            font_system,
            text_atlas,
            glyphon_viewport,
            areas,
            swash_cache,
        );
    }

    fn build_blur_chain(
        device: &Device,
        blur_bgl: &BindGroupLayout,
        sampler: &Sampler,
        passthrough_buf: &Buffer,
        ctx: &GpuContext,
    ) -> (Vec<BlurStepBind>, BindGroup) {
        let mk_step = |src_view: &TextureView, src_w: u32, src_h: u32, offset: f32| -> BlurStepBind {
            let u = BlurUniforms {
                texel_size: [1.0 / (src_w.max(1) as f32), 1.0 / (src_h.max(1) as f32)],
                offset,
                _pad: 0.0,
            };
            let buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("mip_step_ubuf"),
                contents: bytemuck::bytes_of(&u),
                usage: BufferUsages::UNIFORM,
            });
            let bg = device.create_bind_group(&BindGroupDescriptor {
                label: Some("mip_step_bg"),
                layout: blur_bgl,
                entries: &[
                    BindGroupEntry {
                        binding: 0,
                        resource: BindingResource::TextureView(src_view),
                    },
                    BindGroupEntry {
                        binding: 1,
                        resource: BindingResource::Sampler(sampler),
                    },
                    BindGroupEntry {
                        binding: 2,
                        resource: buf.as_entire_binding(),
                    },
                ],
            });
            BlurStepBind {
                bind_group: bg,
                _uniform_buf: buf,
            }
        };

        let mip_views = &ctx.targets.scene_mip_views;
        let mut down_steps = Vec::with_capacity(mip_views.len().saturating_sub(1));
        for i in 0..mip_views.len().saturating_sub(1) {
            let (ref src_view, w, h) = mip_views[i];
            down_steps.push(mk_step(src_view, w, h, 0.5));
        }

        let passthrough_bg = device.create_bind_group(&BindGroupDescriptor {
            label: Some("passthrough_bg"),
            layout: blur_bgl,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureView(ctx.targets.scene_base_view()),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::Sampler(sampler),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: passthrough_buf.as_entire_binding(),
                },
            ],
        });

        (down_steps, passthrough_bg)
    }

    fn build_glass_bg(
        device: &Device,
        glass_bgl: &BindGroupLayout,
        sampler: &Sampler,
        globals_buf: &Buffer,
        ctx: &GpuContext,
    ) -> BindGroup {
        device.create_bind_group(&BindGroupDescriptor {
            label: Some("glass_bg"),
            layout: glass_bgl,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureView(&ctx.targets.scene_view),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::TextureView(ctx.targets.final_blur_view()),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: BindingResource::Sampler(sampler),
                },
                BindGroupEntry {
                    binding: 3,
                    resource: globals_buf.as_entire_binding(),
                },
            ],
        })
    }

    fn build_sweep_bg(
        device: &Device,
        sweep_bgl: &BindGroupLayout,
        sampler: &Sampler,
        sweep_buf: &Buffer,
        ctx: &GpuContext,
    ) -> BindGroup {
        device.create_bind_group(&BindGroupDescriptor {
            label: Some("sweep_bg"),
            layout: sweep_bgl,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureView(&ctx.targets.sweep_old_view),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::TextureView(&ctx.targets.sweep_new_view),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: BindingResource::Sampler(sampler),
                },
                BindGroupEntry {
                    binding: 3,
                    resource: sweep_buf.as_entire_binding(),
                },
            ],
        })
    }

    fn make_card_bg(
        device: &Device,
        bgl: &BindGroupLayout,
        view: &TextureView,
        sampler: &Sampler,
        uniform_buf: &Buffer,
    ) -> BindGroup {
        device.create_bind_group(&BindGroupDescriptor {
            label: Some("card_bg"),
            layout: bgl,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureView(view),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::Sampler(sampler),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: BindingResource::Buffer(BufferBinding {
                        buffer: uniform_buf,
                        offset: 0,
                        size: std::num::NonZeroU64::new(size_of::<CardUniformsPadded>() as u64),
                    }),
                },
            ],
        })
    }

    fn create_rgba_texture(
        device: &Device,
        queue: &Queue,
        width: u32,
        height: u32,
        rgba: &[u8],
        label: &str,
    ) -> (Texture, TextureView) {
        let tex = device.create_texture(&TextureDescriptor {
            label: Some(label),
            size: Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba8Unorm,
            usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            TexelCopyTextureInfo {
                texture: &tex,
                mip_level: 0,
                origin: Origin3d::ZERO,
                aspect: TextureAspect::All,
            },
            &rgba[..(width * height * 4) as usize],
            TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        let view = tex.create_view(&TextureViewDescriptor::default());
        (tex, view)
    }

    fn make_fullscreen_pipeline(
        device: &Device,
        layout: &PipelineLayout,
        shader: &ShaderModule,
        vs_entry: &str,
        fs_entry: &str,
        format: TextureFormat,
        blend: Option<BlendState>,
    ) -> RenderPipeline {
        device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some(fs_entry),
            layout: Some(layout),
            vertex: VertexState {
                module: shader,
                entry_point: Some(vs_entry),
                buffers: &[],
                compilation_options: PipelineCompilationOptions::default(),
            },
            fragment: Some(FragmentState {
                module: shader,
                entry_point: Some(fs_entry),
                targets: &[Some(ColorTargetState {
                    format,
                    blend,
                    write_mask: ColorWrites::ALL,
                })],
                compilation_options: PipelineCompilationOptions::default(),
            }),
            primitive: PrimitiveState::default(),
            depth_stencil: None,
            multisample: MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        })
    }

    const fn tex_bgl_entry(binding: u32) -> BindGroupLayoutEntry {
        BindGroupLayoutEntry {
            binding,
            visibility: ShaderStages::FRAGMENT,
            ty: BindingType::Texture {
                sample_type: TextureSampleType::Float { filterable: true },
                view_dimension: TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        }
    }

    const fn sampler_bgl_entry(binding: u32) -> BindGroupLayoutEntry {
        BindGroupLayoutEntry {
            binding,
            visibility: ShaderStages::FRAGMENT,
            ty: BindingType::Sampler(SamplerBindingType::Filtering),
            count: None,
        }
    }

    const fn uniform_bgl_entry(
        binding: u32,
        has_dynamic_offset: bool,
        min_size: u64,
    ) -> BindGroupLayoutEntry {
        BindGroupLayoutEntry {
            binding,
            visibility: ShaderStages::VERTEX_FRAGMENT,
            ty: BindingType::Buffer {
                ty: BufferBindingType::Uniform,
                has_dynamic_offset,
                min_binding_size: std::num::NonZeroU64::new(min_size),
            },
            count: None,
        }
    }
}
