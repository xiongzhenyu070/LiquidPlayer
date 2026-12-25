//! 4-Pass Vulkan-first Liquid Glass compositor:
//! - Pass 1a: Video aspect-fit + subtle edge-extracted Gaussian margin OR CoverFlow ambient aurora
//! - Pass 1b: 3D perspective CoverFlow vinyl discs & rounded thumbnail cards (drawn into `scene_tex`
//!            so floating Liquid Glass UI panels refract & blur them in real time!)
//! - Pass 2:  4-level Dual-Kawase downsample + upsample Gaussian blur pyramid
//! - Pass 3:  Scene passthrough + instanced Apple Liquid Glass (Snell refraction, Cauchy dispersion,
//!            adaptive underlying luminance/hue sampling, Fresnel specular, SDF vector icons)
//! - Pass 4:  Crisp GPU CJK & Latin typography via `glyphon`

mod font_boot;
mod liquid_bridge;
mod luma_probe;
mod pipelines;
mod text;
pub mod types;

pub use types::*;

use crate::context::{srgb_view_format, GpuContext, OffscreenTargets};
use crate::Rect;
use glyphon::{
    Cache as GlyphonCache, Family, FontSystem, Resolution, SwashCache, TextAtlas, TextRenderer,
    Viewport,
};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::time::{Duration, Instant};
use std::mem::size_of;
use wgpu::util::DeviceExt;
use wgpu::*;

/// Boot step 1: pipelines that are not needed for every first frame are
/// compiled lazily on first use instead of during renderer construction.
pub(super) struct AcrylicPipelines {
    prepare_bgl: BindGroupLayout,
    prepare_pipeline: RenderPipeline,
    prepare_bg: BindGroup,
    merge_bgl: BindGroupLayout,
    merge_pipeline: RenderPipeline,
    merge_bg: BindGroup,
}

pub(super) struct SweepPipeline {
    bgl: BindGroupLayout,
    pipeline: RenderPipeline,
    bg: BindGroup,
}

/// Tier-1 pipelines compiled on a below-normal-priority background thread
/// after the first glass frame presents (pipeline tiering, Gemini round 2).
/// Bind groups for acrylic/sweep are built on install against the then
/// current targets, so a resize during prewarm cannot strand stale views.
pub(super) struct DeferredPipelines {
    card: Option<RenderPipeline>,
    downsample: Option<RenderPipeline>,
    passthrough: Option<RenderPipeline>,
    backdrop_blur: Option<RenderPipeline>,
    glass: Option<RenderPipeline>,
    acrylic: Option<(
        BindGroupLayout,
        RenderPipeline,
        BindGroupLayout,
        RenderPipeline,
    )>,
    sweep: Option<(BindGroupLayout, RenderPipeline)>,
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
    card_pl: PipelineLayout,
    // Tier-1 on a video launch (Home launch needs cards on frame one).
    card_pipeline: Option<RenderPipeline>,
    card_uniform_buf: Buffer,
    fallback_cover_tex: Texture,
    fallback_cover_bg: BindGroup,
    video_card_bg: BindGroup,
    zero_copy_card_bgs: Option<[BindGroup; 3]>,
    cover_textures: HashMap<u64, (Texture, BindGroup)>,

    // Pass 2 & Passthrough: Mipmap downsample chain (<=5 mip levels)
    blur_bgl: BindGroupLayout,
    blur_pl: PipelineLayout,
    // Tier-1 in native SDR (liquid-rust path); Tier-0 for Candy/HDR.
    // backdrop_blur is always Tier-1 (secondary menus only).
    downsample_pipeline: Option<RenderPipeline>,
    passthrough_pipeline: Option<RenderPipeline>,
    backdrop_blur_pipeline: Option<RenderPipeline>,
    down_steps: Vec<BlurStepBind>,
    passthrough_bg: BindGroup,
    passthrough_dummy_buf: Buffer,
    backdrop_blur_buf: Buffer,
    backdrop_blur_bg: BindGroup,
    luma_probe: luma_probe::LumaProbe,

    // Pass 3: Instanced Liquid Glass
    glass_bgl: BindGroupLayout,
    glass_pl: PipelineLayout,
    // Tier-1 in native SDR; Tier-0 for Candy/HDR.
    glass_pipeline: Option<RenderPipeline>,
    ui_overlay_pipeline: RenderPipeline,
    card_glass_pipeline: RenderPipeline,
    card_glass_bg: BindGroup,
    // `None` until first needed in Candy/HDR startup (boot step 1); eager
    // when the initial frame is native-theme SDR, which needs it at once.
    liquid_engine: Option<liquid_rust::Renderer>,
    glass_globals_buf: Buffer,
    glass_instance_buf: Buffer,
    glass_bg: BindGroup,
    acrylic_bridge_buf: Buffer,
    acrylic: Option<AcrylicPipelines>,

    // Pass 5 (on-demand only): Glass-Sweep full-screen theme transition
    sweep_uniform_buf: Buffer,
    sweep: Option<SweepPipeline>,
    target_format: TextureFormat,
    deferred_rx: Option<Receiver<DeferredPipelines>>,
    deferred_prewarm_started: bool,

    // Pass 4: Glyphon GPU Typography (split by UiLayer so Overlay glass strictly occludes Content text)
    font_system: FontSystem,
    swash_cache: SwashCache,
    glyphon_viewport: Viewport,
    text_atlas: TextAtlas,
    overlay_text_atlas: TextAtlas,
    text_renderer: TextRenderer,
    overlay_text_renderer: TextRenderer,
    text_cache: HashMap<TextCacheKey, CachedTextBuffer>,
    overlay_text_cache: HashMap<TextCacheKey, CachedTextBuffer>,
    frame_counter: u64,
    cjk_family_name: Option<String>,
    // Boot step 2: background full-font-library backfill (see font_boot.rs).
    font_ui_face: Option<String>,
    font_wake: Option<Arc<dyn Fn() + Send + Sync>>,
    font_backfill_deferred: bool,
    font_backfill_rx: Option<Receiver<Vec<PathBuf>>>,
    font_backfill_queue: VecDeque<PathBuf>,
    font_backfill_started: Option<Instant>,
}

impl LiquidRenderer {
    pub fn new(
        ctx: &GpuContext,
        locale: &str,
        font_wake: Option<Arc<dyn Fn() + Send + Sync>>,
        initial_theme: GlassTheme,
        first_screen_home: bool,
    ) -> Self {
        Self::new_parts(
            ctx.device.clone(),
            ctx.queue.clone(),
            ctx.config.format,
            ctx.hdr_active,
            ctx.targets.clone(),
            locale,
            font_wake,
            initial_theme,
            first_screen_home,
        )
    }

    /// Construct from cloneable wgpu handles only (`Device`/`Queue` and the
    /// offscreen target views are `Send + Sync` Arc handles), so the whole
    /// pipeline-compilation cost can run on a background thread while the
    /// main thread keeps pumping the winit event loop with the window
    /// still hidden (white-window step A+B+C). The finished renderer is
    /// sent back to the main thread and mounted before the first frame.
    #[allow(clippy::too_many_arguments)]
    pub fn new_parts(
        device_owned: Device,
        queue_owned: Queue,
        target_format: TextureFormat,
        hdr_active: bool,
        targets: OffscreenTargets,
        locale: &str,
        font_wake: Option<Arc<dyn Fn() + Send + Sync>>,
        initial_theme: GlassTheme,
        first_screen_home: bool,
    ) -> Self {
        crate::boot::mark("renderer.enter");
        // Pipeline tiering: Tier-0 is only what the first presented frame
        // draws. Native SDR draws through liquid-rust + acrylic, so the
        // WGSL glass/blur chain is Tier-1; Candy/HDR draws through that
        // chain, so it is Tier-0 there. Cards are Tier-0 only when Home
        // is the first screen. Everything else prewarms in the
        // background after the first present (see start_deferred_prewarm)
        // and is also ensured on demand, so navigation can never wait
        // for prewarm to finish.
        let native_sdr = initial_theme == GlassTheme::LiquidNative && !hdr_active;
        let tier0_card = first_screen_home;
        let tier0_wgsl_glass_chain = !native_sdr;
        crate::boot::mark(&format!(
            "renderer.pipeline_tier0_home{}_native{}",
            first_screen_home as u8, native_sdr as u8
        ));
        let _bt=Instant::now();
        let device = &device_owned;
        let queue = &queue_owned;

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

        crate::boot::span("renderer.sampler_video_tex",_bt); let _bt=Instant::now();
        // --- Pass 1a: Ambient + Video pipeline ---
        let ambient_shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("ambient_video_wgsl"),
            source: ShaderSource::Wgsl(include_str!("../shaders/ambient_video.wgsl").into()),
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

        crate::boot::span("renderer.pipeline_ambient",_bt); let _bt=Instant::now();
        // --- Pass 1b: 3D CoverFlow / Thumbnail Card pipeline ---
        let card_shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("card_3d_wgsl"),
            source: ShaderSource::Wgsl(include_str!("../shaders/card_3d.wgsl").into()),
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
        let card_pipeline = if tier0_card {
            Some(Self::make_fullscreen_pipeline(
                device,
                &card_pl,
                &card_shader,
                "vs_card",
                "fs_card",
                target_format,
                Some(BlendState::ALPHA_BLENDING),
            ))
        } else {
            crate::boot::mark("renderer.pipeline_card_deferred");
            None
        };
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

        crate::boot::span("renderer.pipeline_card",_bt); let _bt=Instant::now();
        // --- Pass 2: Dual-Kawase Blur & Passthrough ---
        let blur_shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("blur_wgsl"),
            source: ShaderSource::Wgsl(include_str!("../shaders/blur.wgsl").into()),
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
        let (downsample_pipeline, passthrough_pipeline) = if tier0_wgsl_glass_chain {
            (
                Some(Self::make_fullscreen_pipeline(
                    device,
                    &blur_pl,
                    &blur_shader,
                    "vs_fullscreen",
                    "fs_downsample",
                    target_format,
                    None,
                )),
                Some(Self::make_fullscreen_pipeline(
                    device,
                    &blur_pl,
                    &blur_shader,
                    "vs_fullscreen",
                    "fs_passthrough",
                    target_format,
                    None,
                )),
            )
        } else {
            crate::boot::mark("renderer.pipeline_blur_deferred");
            (None, None)
        };
        // Secondary-menu backdrop blur is never on the first frame.
        let backdrop_blur_pipeline: Option<RenderPipeline> = None;
        crate::boot::mark("renderer.pipeline_backdrop_deferred");

        let passthrough_dummy_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("passthrough_dummy_buf"),
            contents: bytemuck::bytes_of(&BlurUniforms {
                texel_size: [1.0, 1.0],
                offset: 0.0,
                _pad: 0.0,
            }),
            usage: BufferUsages::UNIFORM,
        });
        let backdrop_blur_buf = device.create_buffer(&BufferDescriptor {
            label: Some("backdrop_blur_buf"),
            size: size_of::<BlurUniforms>() as u64,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let backdrop_blur_bg = device.create_bind_group(&BindGroupDescriptor {
            label: Some("backdrop_blur_bg"),
            layout: &blur_bgl,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureView(&targets.scene_view),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::Sampler(&linear_sampler),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: backdrop_blur_buf.as_entire_binding(),
                },
            ],
        });

        let (down_steps, passthrough_bg) = Self::build_blur_chain(
            device,
            &blur_bgl,
            &linear_sampler,
            &passthrough_dummy_buf,
            &targets,
        );
        let luma_probe = luma_probe::LumaProbe::new(
            device,
            queue,
            &blur_bgl,
            &blur_pl,
            &linear_sampler,
            targets.scene_base_view(),
        );

        crate::boot::span("renderer.pipeline_blur_x3",_bt); let _bt=Instant::now();
        // --- Pass 3: Instanced Liquid Glass ---
        let glass_shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("liquid_glass_wgsl"),
            source: ShaderSource::Wgsl(include_str!("../shaders/liquid_glass.wgsl").into()),
        });
        let glass_bgl = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("glass_bgl"),
            entries: &[
                Self::tex_bgl_entry(0),
                Self::sampler_bgl_entry(1),
                Self::uniform_bgl_entry(2, false, size_of::<GlassGlobals>() as u64),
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

        let instance_layout = Self::glass_instance_layout();

        let ui_overlay_shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("ui_overlay_wgsl"),
            source: ShaderSource::Wgsl(include_str!("../shaders/ui_overlay.wgsl").into()),
        });
        let ui_overlay_pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("ui_overlay_pipeline"),
            layout: Some(&glass_pl),
            vertex: VertexState {
                module: &ui_overlay_shader,
                entry_point: Some("vs_overlay"),
                buffers: &[Some(instance_layout.clone())],
                compilation_options: PipelineCompilationOptions::default(),
            },
            fragment: Some(FragmentState {
                module: &ui_overlay_shader,
                entry_point: Some("fs_overlay"),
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
        let card_glass_shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("card_glass_wgsl"),
            source: ShaderSource::Wgsl(include_str!("../shaders/card_glass.wgsl").into()),
        });
        let card_glass_bgl = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("card_glass_bgl"),
            entries: &[Self::uniform_bgl_entry(
                0,
                false,
                size_of::<GlassGlobals>() as u64,
            )],
        });
        let card_glass_pl = device.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("card_glass_pl"),
            bind_group_layouts: &[Some(&card_glass_bgl)],
            immediate_size: 0,
        });
        let card_glass_pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("card_glass_pipeline"),
            layout: Some(&card_glass_pl),
            vertex: VertexState {
                module: &card_glass_shader,
                entry_point: Some("vs_card_glass"),
                compilation_options: Default::default(),
                buffers: &[Some(instance_layout.clone())],
            },
            fragment: Some(FragmentState {
                module: &card_glass_shader,
                entry_point: Some("fs_card_glass"),
                compilation_options: Default::default(),
                targets: &[Some(ColorTargetState {
                    format: target_format,
                    blend: Some(BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: ColorWrites::ALL,
                })],
            }),
            primitive: PrimitiveState {
                topology: PrimitiveTopology::TriangleList,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let card_glass_bg = device.create_bind_group(&BindGroupDescriptor {
            label: Some("card_glass_bg"),
            layout: &card_glass_bgl,
            entries: &[BindGroupEntry {
                binding: 0,
                resource: glass_globals_buf.as_entire_binding(),
            }],
        });
        crate::boot::span("renderer.pipeline_glass_ui_cardglass_pre_liquidrust",_bt); let _bt=Instant::now();
        // Boot step 1: liquid-rust is only used by the native theme in SDR.
        // Candy/HDR startup defers its (expensive) pipeline compilation to
        // the first frame that actually needs it.
        let liquid_engine = if initial_theme == GlassTheme::LiquidNative && !hdr_active {
            let engine = liquid_rust::Renderer::new(device, srgb_view_format(target_format));
            crate::boot::span("renderer.liquid_rust_new",_bt);
            Some(engine)
        } else {
            crate::boot::mark("renderer.liquid_rust_deferred");
            None
        };
        let _bt=Instant::now();
        let glass_pipeline = if tier0_wgsl_glass_chain {
            Some(device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("liquid_glass_pipeline"),
            layout: Some(&glass_pl),
            vertex: VertexState {
                module: &glass_shader,
                entry_point: Some("vs_glass"),
                buffers: &[Some(instance_layout.clone())],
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
            }))
        } else {
            crate::boot::mark("renderer.pipeline_glass_deferred");
            None
        };

        let glass_bg = Self::build_glass_bg(
            device,
            &glass_bgl,
            &linear_sampler,
            &glass_globals_buf,
            &targets,
        );

        crate::boot::span("renderer.pipeline_glass",_bt); let _bt=Instant::now();
        // Boot step 1: sweep + acrylic pipelines compile lazily on first
        // use (theme transition / native transparent Home). Only their
        // cheap uniform buffers are created up front. Note the acrylic
        // bridge *is* needed by the first native transparent Home frame,
        // so that launch path pays it in the first render instead of in
        // construction; video launches and Candy/HDR skip it entirely
        // until needed.
        let sweep_uniform_buf = device.create_buffer(&BufferDescriptor {
            label: Some("sweep_uniform_buf"),
            size: size_of::<SweepUniforms>() as u64,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let acrylic_bridge_buf = device.create_buffer(&BufferDescriptor {
            label: Some("acrylic_bridge_uniform_buf"),
            size: 16,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        crate::boot::mark("renderer.sweep_acrylic_deferred");
        crate::boot::span("renderer.lazy_pipeline_buffers",_bt); let _bt=Instant::now();
        // --- Pass 4: Glyphon GPU Typography ---
        // Boot step 2: load only the system UI font family now; the full
        // font library is scanned on a background thread and merged in
        // after the first frame (see font_boot.rs).
        let font_boot = font_boot::build_font_system(locale, font_wake.clone());
        crate::boot::span("renderer.font_system_targeted",_bt); let _bt=Instant::now();
        let font_system = font_boot.font_system;
        let cjk_family_name = font_boot.family_name;
        let font_ui_face = font_boot.ui_face;
        let font_backfill_rx = font_boot.backfill_rx;
        let font_backfill_deferred = font_boot.backfill_deferred;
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

        crate::boot::span("renderer.text_atlas_renderers",_bt); let _bt=Instant::now();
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
            card_pl,
            card_pipeline,
            card_uniform_buf,
            fallback_cover_tex,
            fallback_cover_bg,
            video_card_bg,
            zero_copy_card_bgs: None,
            cover_textures: HashMap::new(),
            blur_bgl,
            blur_pl,
            downsample_pipeline,
            passthrough_pipeline,
            backdrop_blur_pipeline,
            down_steps,
            passthrough_bg,
            passthrough_dummy_buf,
            backdrop_blur_buf,
            backdrop_blur_bg,
            luma_probe,
            glass_bgl,
            glass_pl,
            glass_pipeline,
            ui_overlay_pipeline,
            card_glass_pipeline,
            card_glass_bg,
            liquid_engine,
            glass_globals_buf,
            glass_instance_buf,
            glass_bg,
            acrylic_bridge_buf,
            acrylic: None,
            sweep_uniform_buf,
            sweep: None,
            target_format,
            deferred_rx: None,
            deferred_prewarm_started: false,
            font_system,
            swash_cache,
            glyphon_viewport,
            text_atlas,
            overlay_text_atlas,
            text_renderer,
            overlay_text_renderer,
            text_cache: HashMap::new(),
            overlay_text_cache: HashMap::new(),
            frame_counter: 0,
            cjk_family_name,
            font_ui_face,
            font_wake,
            font_backfill_deferred,
            font_backfill_rx,
            font_backfill_queue: VecDeque::new(),
            font_backfill_started: None,
        }
    }


    /// True while background font files are still being merged in; the app
    /// keeps redrawing so the merge progresses frame by frame.
    /// Scissor rect (x, y, w, h) clipping a live-video preview card to
    /// its own rect, intersected with the surface and the content clip.
    /// Without this the preview texture could bleed outside the card
    /// (tilt/scale overshoot) and read as an acrylic ghost on Home.
    pub(crate) fn preview_card_scissor(
        card: &CoverCard,
        sw_w: u32,
        sw_h: u32,
        clip_top: u32,
    ) -> Option<(u32, u32, u32, u32)> {
        let hw = card.size[0] * card.scale.max(0.01) * 0.5;
        let hh = card.size[1] * card.scale.max(0.01) * 0.5;
        let x0 = (card.center[0] - hw).floor().max(0.0) as u32;
        let y0 = ((card.center[1] - hh).floor().max(0.0) as u32).max(clip_top);
        let x1 = ((card.center[0] + hw).ceil().max(0.0) as u32).min(sw_w);
        let y1 = ((card.center[1] + hh).ceil().max(0.0) as u32).min(sw_h);
        if x1 <= x0 || y1 <= y0 {
            None
        } else {
            Some((x0, y0, x1 - x0, y1 - y0))
        }
    }

    pub fn font_backfill_active(&self) -> bool {
        !self.font_backfill_queue.is_empty()
    }

    /// True while the background scan or merge is still outstanding; the
    /// app uses this for a low-frequency wake-up tick as a safety net.
    pub fn font_backfill_pending(&self) -> bool {
        self.font_backfill_deferred
            || self.font_backfill_rx.is_some()
            || !self.font_backfill_queue.is_empty()
    }

    /// Start the deferred full font-library scan. Called by the app
    /// after the first video frame presents (primary trigger) or after
    /// a long Home idle; idempotent and a no-op in other scan modes.
    /// Until this runs, the main thread does zero font enumeration and
    /// holds no font lock on the first glass frame.
    pub fn start_font_backfill(&mut self, reason: &str) {
        if !self.font_backfill_deferred {
            return;
        }
        self.font_backfill_deferred = false;
        crate::boot::mark(&format!("renderer.font_backfill_trigger_{reason}"));
        log::info!("Font boot: starting deferred full scan ({reason})");
        self.font_backfill_rx = font_boot::spawn_backfill_scan(self.font_wake.clone());
    }

    /// Merge background-scanned font files into the live database, a few
    /// milliseconds per frame so first-frame text never hitches. Existing
    /// face IDs stay valid because files are appended, never replaced.
    fn poll_font_backfill(&mut self) {
        if self.font_backfill_deferred {
            return;
        }
        if let Some(rx) = &self.font_backfill_rx {
            match rx.try_recv() {
                Ok(paths) => {
                    let existing: HashSet<String> = self
                        .font_system
                        .db()
                        .faces()
                        .filter_map(|f| match &f.source {
                            glyphon::fontdb::Source::File(p) => {
                                Some(font_boot::normalize_path_key(p))
                            }
                            glyphon::fontdb::Source::SharedFile(p, _) => {
                                Some(font_boot::normalize_path_key(p))
                            }
                            glyphon::fontdb::Source::Binary(_) => None,
                        })
                        .collect();
                    self.font_backfill_queue = paths
                        .into_iter()
                        .filter(|p| !existing.contains(&font_boot::normalize_path_key(p)))
                        .collect();
                    self.font_backfill_rx = None;
                    self.font_backfill_started = Some(Instant::now());
                    log::info!(
                        "Font boot: merging {} background font file(s)",
                        self.font_backfill_queue.len()
                    );
                    if self.font_backfill_queue.is_empty() {
                        self.finish_font_backfill();
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.font_backfill_rx = None;
                }
            }
        }
        if self.font_backfill_queue.is_empty() {
            return;
        }
        let budget_start = Instant::now();
        while let Some(path) = self.font_backfill_queue.pop_front() {
            if let Err(e) = self.font_system.db_mut().load_font_file(&path) {
                log::warn!("Font boot: backfill load {} failed: {e}", path.display());
            }
            if budget_start.elapsed() >= Duration::from_millis(3) {
                break;
            }
        }
        if self.font_backfill_queue.is_empty() {
            self.finish_font_backfill();
        }
    }

    fn finish_font_backfill(&mut self) {
        if let Some(started) = self.font_backfill_started.take() {
            crate::boot::span("renderer.font_backfill_merge", started);
        }
        crate::boot::mark("renderer.font_backfill_complete");
        let family = font_boot::select_family(
            self.font_system.db(),
            self.font_ui_face.as_deref(),
        );
        if family != self.cjk_family_name {
            log::info!(
                "Font boot: family {:?} -> {:?} after backfill",
                self.cjk_family_name,
                family
            );
            self.cjk_family_name = family;
        }
        // Already-shaped labels may contain .notdef for glyphs that only
        // exist in the full library (rare CJK, emoji): force a re-shape.
        self.text_cache.clear();
        self.overlay_text_cache.clear();
        log::info!(
            "Font boot: full library merged, {} face(s) available",
            self.font_system.db().len()
        );
    }

    // ---- Boot step 1: lazy pipeline construction ----


    fn glass_instance_layout() -> VertexBufferLayout<'static> {
        static ATTRS: [VertexAttribute; 6] = [
            VertexAttribute { format: VertexFormat::Float32x4, offset: 0, shader_location: 0 },
            VertexAttribute { format: VertexFormat::Float32x4, offset: 16, shader_location: 1 },
            VertexAttribute { format: VertexFormat::Float32x4, offset: 32, shader_location: 2 },
            VertexAttribute { format: VertexFormat::Float32x4, offset: 48, shader_location: 3 },
            VertexAttribute { format: VertexFormat::Float32x4, offset: 64, shader_location: 4 },
            VertexAttribute { format: VertexFormat::Float32x4, offset: 80, shader_location: 5 },
        ];
        VertexBufferLayout {
            array_stride: size_of::<GlassPanelGpu>() as BufferAddress,
            step_mode: VertexStepMode::Instance,
            attributes: &ATTRS,
        }
    }

    fn compile_card_pipeline(device: &Device, pl: &PipelineLayout, format: TextureFormat) -> RenderPipeline {
        let shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("card_3d_wgsl"),
            source: ShaderSource::Wgsl(include_str!("../shaders/card_3d.wgsl").into()),
        });
        Self::make_fullscreen_pipeline(device, pl, &shader, "vs_card", "fs_card", format, Some(BlendState::ALPHA_BLENDING))
    }

    fn compile_blur_pipeline(device: &Device, pl: &PipelineLayout, format: TextureFormat, entry: &str) -> RenderPipeline {
        let shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("blur_wgsl"),
            source: ShaderSource::Wgsl(include_str!("../shaders/blur.wgsl").into()),
        });
        Self::make_fullscreen_pipeline(device, pl, &shader, "vs_fullscreen", entry, format, None)
    }

    fn compile_glass_pipeline(device: &Device, pl: &PipelineLayout, format: TextureFormat) -> RenderPipeline {
        let shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("liquid_glass_wgsl"),
            source: ShaderSource::Wgsl(include_str!("../shaders/liquid_glass.wgsl").into()),
        });
        device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("liquid_glass_pipeline"),
            layout: Some(pl),
            vertex: VertexState {
                module: &shader,
                entry_point: Some("vs_glass"),
                buffers: &[Some(Self::glass_instance_layout())],
                compilation_options: PipelineCompilationOptions::default(),
            },
            fragment: Some(FragmentState {
                module: &shader,
                entry_point: Some("fs_glass"),
                targets: &[Some(ColorTargetState {
                    format,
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
        })
    }

    fn ensure_card(&mut self, ctx: &GpuContext) {
        if self.card_pipeline.is_none() {
            let t = Instant::now();
            self.card_pipeline = Some(Self::compile_card_pipeline(&ctx.device, &self.card_pl, self.target_format));
            crate::boot::span("renderer.pipeline_card_lazy", t);
        }
    }
    fn ensure_downsample(&mut self, ctx: &GpuContext) {
        if self.downsample_pipeline.is_none() {
            let t = Instant::now();
            self.downsample_pipeline = Some(Self::compile_blur_pipeline(&ctx.device, &self.blur_pl, self.target_format, "fs_downsample"));
            crate::boot::span("renderer.pipeline_downsample_lazy", t);
        }
    }
    fn ensure_passthrough(&mut self, ctx: &GpuContext) {
        if self.passthrough_pipeline.is_none() {
            let t = Instant::now();
            self.passthrough_pipeline = Some(Self::compile_blur_pipeline(&ctx.device, &self.blur_pl, self.target_format, "fs_passthrough"));
            crate::boot::span("renderer.pipeline_passthrough_lazy", t);
        }
    }
    fn ensure_backdrop_blur(&mut self, ctx: &GpuContext) {
        if self.backdrop_blur_pipeline.is_none() {
            let t = Instant::now();
            self.backdrop_blur_pipeline = Some(Self::compile_blur_pipeline(&ctx.device, &self.blur_pl, self.target_format, "fs_backdrop_blur"));
            crate::boot::span("renderer.pipeline_backdrop_lazy", t);
        }
    }
    fn ensure_glass(&mut self, ctx: &GpuContext) {
        if self.glass_pipeline.is_none() {
            let t = Instant::now();
            self.glass_pipeline = Some(Self::compile_glass_pipeline(&ctx.device, &self.glass_pl, self.target_format));
            crate::boot::span("renderer.pipeline_glass_lazy", t);
        }
    }

    /// True while Tier-1 prewarm is still in flight (app tick safety net).
    pub fn deferred_prewarm_pending(&self) -> bool {
        self.deferred_rx.is_some()
    }

    /// Start Tier-1 pipeline prewarm on a below-normal-priority thread.
    /// Called after the first glass frame presents; idempotent. Anything
    /// needed before prewarm lands is compiled on demand by ensure_*.
    pub fn start_deferred_prewarm(&mut self, ctx: &GpuContext) {
        if self.deferred_prewarm_started {
            return;
        }
        self.deferred_prewarm_started = true;
        let need_card = self.card_pipeline.is_none();
        let need_down = self.downsample_pipeline.is_none();
        let need_pass = self.passthrough_pipeline.is_none();
        let need_backdrop = self.backdrop_blur_pipeline.is_none();
        let need_glass = self.glass_pipeline.is_none();
        let need_acrylic = self.acrylic.is_none() && ctx.transparent_active;
        let need_sweep = self.sweep.is_none();
        if !(need_card || need_down || need_pass || need_backdrop || need_glass || need_acrylic || need_sweep) {
            crate::boot::mark("renderer.deferred_prewarm_none_needed");
            return;
        }
        let device = ctx.device.clone();
        let card_pl = self.card_pl.clone();
        let blur_pl = self.blur_pl.clone();
        let glass_pl = self.glass_pl.clone();
        let format = self.target_format;
        let wake = self.font_wake.clone();
        let (tx, rx) = std::sync::mpsc::channel::<DeferredPipelines>();
        let spawned = std::thread::Builder::new()
            .name("pipeline-prewarm".into())
            .spawn(move || {
                #[cfg(target_os = "windows")]
                unsafe {
                    use windows::Win32::System::Threading::{
                        GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
                    };
                    let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
                }
                let started = Instant::now();
                crate::boot::mark("renderer.deferred_prewarm_start");
                let card = need_card.then(|| Self::compile_card_pipeline(&device, &card_pl, format));
                let downsample = need_down.then(|| Self::compile_blur_pipeline(&device, &blur_pl, format, "fs_downsample"));
                let passthrough = need_pass.then(|| Self::compile_blur_pipeline(&device, &blur_pl, format, "fs_passthrough"));
                let backdrop_blur = need_backdrop.then(|| Self::compile_blur_pipeline(&device, &blur_pl, format, "fs_backdrop_blur"));
                let glass = need_glass.then(|| Self::compile_glass_pipeline(&device, &glass_pl, format));
                let acrylic = need_acrylic.then(|| {
                    let prepare_shader = device.create_shader_module(ShaderModuleDescriptor {
                        label: Some("acrylic_prepare_wgsl"),
                        source: ShaderSource::Wgsl(include_str!("../shaders/acrylic_prepare.wgsl").into()),
                    });
                    let prepare_bgl = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
                        label: Some("acrylic_prepare_bgl"),
                        entries: &[Self::tex_bgl_entry(0), Self::uniform_bgl_entry(1, false, 16)],
                    });
                    let prepare_pl = device.create_pipeline_layout(&PipelineLayoutDescriptor {
                        label: Some("acrylic_prepare_pl"),
                        bind_group_layouts: &[Some(&prepare_bgl)],
                        immediate_size: 0,
                    });
                    let prepare_pipeline = Self::make_fullscreen_pipeline(&device, &prepare_pl, &prepare_shader, "vs_main", "fs_main", format, None);
                    let merge_shader = device.create_shader_module(ShaderModuleDescriptor {
                        label: Some("acrylic_merge_wgsl"),
                        source: ShaderSource::Wgsl(include_str!("../shaders/acrylic_merge.wgsl").into()),
                    });
                    let merge_bgl = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
                        label: Some("acrylic_merge_bgl"),
                        entries: &[Self::tex_bgl_entry(0), Self::tex_bgl_entry(1), Self::tex_bgl_entry(2), Self::uniform_bgl_entry(3, false, 16)],
                    });
                    let merge_pl = device.create_pipeline_layout(&PipelineLayoutDescriptor {
                        label: Some("acrylic_merge_pl"),
                        bind_group_layouts: &[Some(&merge_bgl)],
                        immediate_size: 0,
                    });
                    let merge_pipeline = Self::make_fullscreen_pipeline(&device, &merge_pl, &merge_shader, "vs_main", "fs_main", format, None);
                    (prepare_bgl, prepare_pipeline, merge_bgl, merge_pipeline)
                });
                let sweep = need_sweep.then(|| {
                    let shader = device.create_shader_module(ShaderModuleDescriptor {
                        label: Some("sweep_wgsl"),
                        source: ShaderSource::Wgsl(include_str!("../shaders/sweep.wgsl").into()),
                    });
                    let bgl = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
                        label: Some("sweep_bgl"),
                        entries: &[Self::tex_bgl_entry(0), Self::tex_bgl_entry(1), Self::sampler_bgl_entry(2), Self::uniform_bgl_entry(3, false, size_of::<SweepUniforms>() as u64)],
                    });
                    let pl = device.create_pipeline_layout(&PipelineLayoutDescriptor {
                        label: Some("sweep_pl"),
                        bind_group_layouts: &[Some(&bgl)],
                        immediate_size: 0,
                    });
                    let pipeline = Self::make_fullscreen_pipeline(&device, &pl, &shader, "vs_sweep", "fs_sweep", format, None);
                    (bgl, pipeline)
                });
                crate::boot::span("renderer.deferred_prewarm_compile", started);
                let _ = tx.send(DeferredPipelines { card, downsample, passthrough, backdrop_blur, glass, acrylic, sweep });
                if let Some(wake) = wake { wake(); }
            });
        match spawned {
            Ok(_) => self.deferred_rx = Some(rx),
            Err(e) => log::warn!("pipeline prewarm thread spawn failed: {e}"),
        }
    }

    fn poll_deferred_prewarm(&mut self, ctx: &GpuContext) {
        let Some(rx) = &self.deferred_rx else { return };
        match rx.try_recv() {
            Ok(d) => {
                self.deferred_rx = None;
                if self.card_pipeline.is_none() { self.card_pipeline = d.card; }
                if self.downsample_pipeline.is_none() { self.downsample_pipeline = d.downsample; }
                if self.passthrough_pipeline.is_none() { self.passthrough_pipeline = d.passthrough; }
                if self.backdrop_blur_pipeline.is_none() { self.backdrop_blur_pipeline = d.backdrop_blur; }
                if self.glass_pipeline.is_none() { self.glass_pipeline = d.glass; }
                if self.acrylic.is_none() {
                    if let Some((prepare_bgl, prepare_pipeline, merge_bgl, merge_pipeline)) = d.acrylic {
                        let prepare_bg = Self::build_acrylic_prepare_bg(&ctx.device, &prepare_bgl, &self.acrylic_bridge_buf, ctx);
                        let merge_bg = Self::build_acrylic_merge_bg(&ctx.device, &merge_bgl, &self.acrylic_bridge_buf, ctx);
                        self.acrylic = Some(AcrylicPipelines { prepare_bgl, prepare_pipeline, prepare_bg, merge_bgl, merge_pipeline, merge_bg });
                    }
                }
                if self.sweep.is_none() {
                    if let Some((bgl, pipeline)) = d.sweep {
                        let bg = Self::build_sweep_bg(&ctx.device, &bgl, &self.linear_sampler, &self.sweep_uniform_buf, &ctx.targets);
                        self.sweep = Some(SweepPipeline { bgl, pipeline, bg });
                    }
                }
                crate::boot::mark("renderer.deferred_prewarm_installed");
                log::info!("Tier-1 pipelines prewarmed and installed");
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
            Err(std::sync::mpsc::TryRecvError::Disconnected) => { self.deferred_rx = None; }
        }
    }

    fn ensure_liquid_engine(&mut self, ctx: &GpuContext) {
        if self.liquid_engine.is_none() {
            let started = Instant::now();
            self.liquid_engine = Some(liquid_rust::Renderer::new(
                &ctx.device,
                srgb_view_format(self.target_format),
            ));
            crate::boot::span("renderer.liquid_rust_lazy_new", started);
            log::info!("Liquid-rust engine compiled lazily on first native SDR frame");
        }
    }

    fn ensure_acrylic(&mut self, ctx: &GpuContext) {
        if self.acrylic.is_some() {
            return;
        }
        let started = Instant::now();
        let device = &ctx.device;
        let prepare_shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("acrylic_prepare_wgsl"),
            source: ShaderSource::Wgsl(include_str!("../shaders/acrylic_prepare.wgsl").into()),
        });
        let prepare_bgl = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("acrylic_prepare_bgl"),
            entries: &[Self::tex_bgl_entry(0), Self::uniform_bgl_entry(1, false, 16)],
        });
        let prepare_pl = device.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("acrylic_prepare_pl"),
            bind_group_layouts: &[Some(&prepare_bgl)],
            immediate_size: 0,
        });
        let prepare_pipeline = Self::make_fullscreen_pipeline(
            device,
            &prepare_pl,
            &prepare_shader,
            "vs_main",
            "fs_main",
            self.target_format,
            None,
        );
        let prepare_bg =
            Self::build_acrylic_prepare_bg(device, &prepare_bgl, &self.acrylic_bridge_buf, ctx);
        let merge_shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("acrylic_merge_wgsl"),
            source: ShaderSource::Wgsl(include_str!("../shaders/acrylic_merge.wgsl").into()),
        });
        let merge_bgl = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("acrylic_merge_bgl"),
            entries: &[
                Self::tex_bgl_entry(0),
                Self::tex_bgl_entry(1),
                Self::tex_bgl_entry(2),
                Self::uniform_bgl_entry(3, false, 16),
            ],
        });
        let merge_pl = device.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("acrylic_merge_pl"),
            bind_group_layouts: &[Some(&merge_bgl)],
            immediate_size: 0,
        });
        let merge_pipeline = Self::make_fullscreen_pipeline(
            device,
            &merge_pl,
            &merge_shader,
            "vs_main",
            "fs_main",
            self.target_format,
            None,
        );
        let merge_bg =
            Self::build_acrylic_merge_bg(device, &merge_bgl, &self.acrylic_bridge_buf, ctx);
        self.acrylic = Some(AcrylicPipelines {
            prepare_bgl,
            prepare_pipeline,
            prepare_bg,
            merge_bgl,
            merge_pipeline,
            merge_bg,
        });
        crate::boot::span("renderer.pipeline_acrylic_x2_lazy", started);
    }

    fn build_acrylic_prepare_bg(
        device: &Device,
        bgl: &BindGroupLayout,
        bridge_buf: &Buffer,
        ctx: &GpuContext,
    ) -> BindGroup {
        device.create_bind_group(&BindGroupDescriptor {
            label: Some("acrylic_prepare_bg"),
            layout: bgl,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureView(ctx.targets.scene_base_view()),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: bridge_buf.as_entire_binding(),
                },
            ],
        })
    }

    fn build_acrylic_merge_bg(
        device: &Device,
        bgl: &BindGroupLayout,
        bridge_buf: &Buffer,
        ctx: &GpuContext,
    ) -> BindGroup {
        device.create_bind_group(&BindGroupDescriptor {
            label: Some("acrylic_merge_bg"),
            layout: bgl,
            entries: &[
                BindGroupEntry {
                    binding: 3,
                    resource: bridge_buf.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureView(ctx.targets.scene_base_view()),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::TextureView(&ctx.targets.content_srgb_view),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: BindingResource::TextureView(&ctx.targets.glass_out_srgb_view),
                },
            ],
        })
    }

    fn ensure_sweep(&mut self, ctx: &GpuContext) {
        if self.sweep.is_some() {
            return;
        }
        let started = Instant::now();
        let device = &ctx.device;
        let shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("sweep_wgsl"),
            source: ShaderSource::Wgsl(include_str!("../shaders/sweep.wgsl").into()),
        });
        let bgl = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("sweep_bgl"),
            entries: &[
                Self::tex_bgl_entry(0),
                Self::tex_bgl_entry(1),
                Self::sampler_bgl_entry(2),
                Self::uniform_bgl_entry(3, false, size_of::<SweepUniforms>() as u64),
            ],
        });
        let pl = device.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("sweep_pl"),
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });
        let pipeline = Self::make_fullscreen_pipeline(
            device,
            &pl,
            &shader,
            "vs_sweep",
            "fs_sweep",
            self.target_format,
            None,
        );
        let bg = Self::build_sweep_bg(
            device,
            &bgl,
            &self.linear_sampler,
            &self.sweep_uniform_buf,
            &ctx.targets,
        );
        self.sweep = Some(SweepPipeline { bgl, pipeline, bg });
        crate::boot::span("renderer.pipeline_sweep_lazy", started);
    }

    pub fn notify_resized(&mut self, ctx: &GpuContext) {
        // Lazy pipelines only rebuild bind groups once they exist; if they
        // are created later they bind the then-current targets directly.
        if let Some(acrylic) = &mut self.acrylic {
            acrylic.prepare_bg = Self::build_acrylic_prepare_bg(
                &ctx.device,
                &acrylic.prepare_bgl,
                &self.acrylic_bridge_buf,
                ctx,
            );
            acrylic.merge_bg = Self::build_acrylic_merge_bg(
                &ctx.device,
                &acrylic.merge_bgl,
                &self.acrylic_bridge_buf,
                ctx,
            );
        }
        let (down_steps, passthrough_bg) = Self::build_blur_chain(
            &ctx.device,
            &self.blur_bgl,
            &self.linear_sampler,
            &self.passthrough_dummy_buf,
            &ctx.targets,
        );
        self.backdrop_blur_bg = ctx.device.create_bind_group(&BindGroupDescriptor {
            label: Some("backdrop_blur_bg"),
            layout: &self.blur_bgl,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureView(&ctx.targets.scene_view),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::Sampler(&self.linear_sampler),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: self.backdrop_blur_buf.as_entire_binding(),
                },
            ],
        });
        self.down_steps = down_steps;
        self.passthrough_bg = passthrough_bg;
        self.luma_probe.rebuild_bg(
            &ctx.device,
            &self.blur_bgl,
            &self.linear_sampler,
            ctx.targets.scene_base_view(),
        );
        self.glass_bg = Self::build_glass_bg(
            &ctx.device,
            &self.glass_bgl,
            &self.linear_sampler,
            &self.glass_globals_buf,
            &ctx.targets,
        );
        if let Some(sweep) = &mut self.sweep {
            sweep.bg = Self::build_sweep_bg(
                &ctx.device,
                &sweep.bgl,
                &self.linear_sampler,
                &self.sweep_uniform_buf,
                &ctx.targets,
            );
        }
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

    /// Drop every trace of the previous video: zero-copy ring AND the
    /// CPU-uploaded fallback texture (replaced with the 2x2 dark
    /// placeholder, bind groups rebuilt). Called on every return-Home
    /// path so the acrylic prepare/merge passes have no stale frame
    /// left to refract as a ghost image.
    pub fn clear_live_video(&mut self, ctx: &GpuContext) {
        self.clear_zero_copy_ring();
        self.luma_probe.clear();
        let (tex, view) = Self::create_rgba_texture(
            &ctx.device,
            &ctx.queue,
            2,
            2,
            &[16, 18, 26, 255, 16, 18, 26, 255, 16, 18, 26, 255, 16, 18, 26, 255],
            "video_frame_tex_cleared",
        );
        self.ambient_bg = ctx.device.create_bind_group(&BindGroupDescriptor {
            label: Some("ambient_bg_cleared"),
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
        self.video_dims = (2, 2);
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

    /// Returns `Ok(true)` when a frame was actually presented, `Ok(false)`
    /// when the surface was not ready (timeout/occluded/outdated) so the
    /// caller can keep the window hidden until the first real present.
    pub fn sample_video_luma(&self, rect: Rect, screen_w: f32, screen_h: f32) -> Option<f32> {
        self.luma_probe.sample_luma(rect, screen_w, screen_h)
    }

    pub fn live_video_palette(&self) -> Option<([f32; 3], [f32; 3])> {
        self.luma_probe.palette()
    }

    pub fn render_frame(&mut self, ctx: &mut GpuContext, scene: &FrameScene<'_>) -> Result<bool, String> {
        self.luma_probe.poll_readback(&ctx.device);
        if !scene.is_scrolling {
            self.poll_font_backfill();
        }
        self.poll_deferred_prewarm(ctx);
        let sw_w = ctx.config.width;
        let sw_h = ctx.config.height;
        if sw_w == 0 || sw_h == 0 {
            return Ok(false);
        }
        // Tier-1 on-demand ensure: only what this frame actually draws.
        // (Prewarm normally lands these first; this is the correctness
        // path for fast navigation / theme switch / menu open.)
        let use_liquid_rust_frame =
            scene.theme == GlassTheme::LiquidNative && !ctx.hdr_active;
        if !scene.cards.is_empty() {
            self.ensure_card(ctx);
        }
        if scene.backdrop_blur_strength > 0.01 {
            self.ensure_downsample(ctx);
            self.ensure_backdrop_blur(ctx);
        }
        if !use_liquid_rust_frame
            && !(scene.panels.is_empty() && scene.cards.is_empty() && scene.labels.is_empty())
        {
            // Candy/HDR composite always passthroughs the scene; the
            // blur mip chain + WGSL glass only run with panels present.
            self.ensure_passthrough(ctx);
            if !scene.panels.is_empty() {
                self.ensure_downsample(ctx);
                self.ensure_glass(ctx);
            }
        }

        let frame = match ctx.surface.get_current_texture() {
            CurrentSurfaceTexture::Success(f) | CurrentSurfaceTexture::Suboptimal(f) => f,
            CurrentSurfaceTexture::Timeout | CurrentSurfaceTexture::Occluded => return Ok(false),
            CurrentSurfaceTexture::Outdated | CurrentSurfaceTexture::Lost => {
                // Non-zero size only: a zero-size configure is a wgpu
                // validation error, and resize() already skips zeros.
                ctx.reconfigure_surface();
                return Ok(false);
            }
            CurrentSurfaceTexture::Validation => {
                return Err("Surface validation error".to_string());
            }
        };

        let screen_size = [sw_w as f32, sw_h as f32];

        // 1. Upload Ambient / Video uniforms
        let mode_val = if !scene.is_video_mode || !scene.has_live_video {
            // No live frame bound (Home, loading, just returned Home):
            // ambient aurora only, never the stale video texture.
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
            // extra.z = theme_mode (0 native blue-white flow, 1 candy flow)
            extra: [
                light_mode,
                if ctx.transparent_active { 1.0 } else { 0.0 },
                match scene.theme {
                    GlassTheme::LiquidNative => 0.0,
                    GlassTheme::Candy => 1.0,
                },
                0.0,
            ],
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
            hdr_mode: if ctx.hdr_active { 1.0 } else { 0.0 },
            sdr_white_scale: if ctx.hdr_active { 2.5 } else { 1.0 },
            glass_clarity: scene.glass_clarity,
            glass_opacity: scene.glass_opacity.clamp(0.0, 1.0),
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
                    &mut self.text_cache,
                    self.frame_counter,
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
                    &mut self.overlay_text_cache,
                    self.frame_counter,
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
        let active_amb_bg = if scene.zero_copy_video && scene.has_live_video {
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
        let use_liquid_rust = scene.theme == GlassTheme::LiquidNative && !ctx.hdr_active;
        let clip_y = scene.content_clip_y.min(sw_h.saturating_sub(1));
        let candy_defer_cards_to_2b = !use_liquid_rust
            && total_panel_count > 0
            && overlay_panel_count > 0
            && (content_panel_count > 0 || !content_labels.is_empty());
        let mut probe_slot: Option<usize> = None;

        if pure_video_fast_path {
            // Single-pass direct render to swapchain when HUD/controls are hidden (1 RenderPass total)
            let mut rpass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("pass1_direct_video"),
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: &swapchain_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: Operations {
                        load: LoadOp::Clear(Color::TRANSPARENT),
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
                            load: LoadOp::Clear(Color::TRANSPARENT),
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

                if use_liquid_rust && content_panel_count > 0 {
                    rpass.set_pipeline(&self.card_glass_pipeline);
                    rpass.set_bind_group(0, &self.card_glass_bg, &[]);
                    rpass.set_vertex_buffer(0, self.glass_instance_buf.slice(..));
                    rpass.draw(0..6, 0..(content_panel_count as u32));
                }
                if card_count > 0 && !candy_defer_cards_to_2b {
                    rpass.set_pipeline(self.card_pipeline.as_ref().expect("card_pipeline ensured"));
                    for (i, card) in scene.cards[..card_count].iter().enumerate() {
                        let dyn_offset = (i * size_of::<CardUniformsPadded>()) as u32;
                        let bg = if card.use_live_video && scene.has_live_video {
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
                        if card.use_live_video && scene.has_live_video {
                            if let Some((sx, sy, sw2, sh2)) =
                                Self::preview_card_scissor(card, sw_w, sw_h, clip_y)
                            {
                                rpass.set_scissor_rect(sx, sy, sw2, sh2);
                                rpass.draw(0..6, 0..1);
                                rpass.set_scissor_rect(0, 0, sw_w, sw_h);
                                continue;
                            }
                        }
                        rpass.draw(0..6, 0..1);
                    }
                }
            }

            // Tiny 32x18 GPU luminance probe right after pass1_scene for unified per-element contrast
            probe_slot = self.luma_probe.encode_capture_if_due(
                &mut encoder,
                scene.is_video_mode && scene.has_live_video,
            );

            // PASS 2 (Native Apple Liquid Glass via `liquid-rust` + decoupled crisp vector overlay)
            if use_liquid_rust {
                self.ensure_liquid_engine(ctx);
                if !scene.is_video_mode && ctx.transparent_active {
                    self.ensure_acrylic(ctx);
                }
                if !content_labels.is_empty() {
                    let mut rpass = encoder.begin_render_pass(&RenderPassDescriptor {
                        label: Some("pass1c_content_labels_for_liquid"),
                        color_attachments: &[Some(RenderPassColorAttachment {
                            view: ctx.targets.scene_base_view(),
                            depth_slice: None,
                            resolve_target: None,
                            ops: Operations {
                                load: LoadOp::Load,
                                store: StoreOp::Store,
                            },
                        })],
                        depth_stencil_attachment: None,
                        timestamp_writes: None,
                        occlusion_query_set: None,
                        multiview_mask: None,
                    });
                    if clip_y > 0 {
                        rpass.set_scissor_rect(0, clip_y, sw_w, sw_h - clip_y);
                    }
                    let _ = self.text_renderer.render(
                        &self.text_atlas,
                        &self.glyphon_viewport,
                        &mut rpass,
                    );
                }

                // Real-time Gaussian blur on everything beneath secondary menus (Settings / Playlist Drawer / Media Details)
                if scene.backdrop_blur_strength > 0.01 {
                    let blur_u = BlurUniforms {
                        texel_size: [1.0 / sw_w.max(1) as f32, 1.0 / sw_h.max(1) as f32],
                        offset: scene.backdrop_blur_strength.clamp(0.0, 1.0),
                        _pad: light_mode,
                    };
                    ctx.queue.write_buffer(
                        &self.backdrop_blur_buf,
                        0,
                        bytemuck::bytes_of(&blur_u),
                    );
                    for (idx, step) in self.down_steps.iter().enumerate() {
                        let target_view = &ctx.targets.scene_mip_views[idx + 1].0;
                        let mut rpass = encoder.begin_render_pass(&RenderPassDescriptor {
                            label: Some("pass1d_backdrop_mip_downsample"),
                            color_attachments: &[Some(RenderPassColorAttachment {
                                view: target_view,
                                depth_slice: None,
                                resolve_target: None,
                                ops: Operations {
                                    load: LoadOp::Clear(Color::TRANSPARENT),
                                    store: StoreOp::Store,
                                },
                            })],
                            depth_stencil_attachment: None,
                            timestamp_writes: None,
                            occlusion_query_set: None,
                            multiview_mask: None,
                        });
                        rpass.set_pipeline(self.downsample_pipeline.as_ref().expect("downsample_pipeline ensured"));
                        rpass.set_bind_group(0, &step.bind_group, &[]);
                        rpass.draw(0..3, 0..1);
                    }
                    {
                        let mut rpass = encoder.begin_render_pass(&RenderPassDescriptor {
                            label: Some("pass1d_secondary_backdrop_blur"),
                            color_attachments: &[Some(RenderPassColorAttachment {
                                view: &ctx.targets.content_view,
                                depth_slice: None,
                                resolve_target: None,
                                ops: Operations {
                                    load: LoadOp::Clear(Color::TRANSPARENT),
                                    store: StoreOp::Store,
                                },
                            })],
                            depth_stencil_attachment: None,
                            timestamp_writes: None,
                            occlusion_query_set: None,
                            multiview_mask: None,
                        });
                        rpass.set_pipeline(self.backdrop_blur_pipeline.as_ref().expect("backdrop_blur_pipeline ensured"));
                        rpass.set_bind_group(0, &self.backdrop_blur_bg, &[]);
                        rpass.draw(0..3, 0..1);
                    }
                    encoder.copy_texture_to_texture(
                        TexelCopyTextureInfo {
                            texture: &ctx.targets.content_tex,
                            mip_level: 0,
                            origin: Origin3d::ZERO,
                            aspect: TextureAspect::All,
                        },
                        TexelCopyTextureInfo {
                            texture: &ctx.targets.scene_tex,
                            mip_level: 0,
                            origin: Origin3d::ZERO,
                            aspect: TextureAspect::All,
                        },
                        Extent3d {
                            width: sw_w,
                            height: sw_h,
                            depth_or_array_layers: 1,
                        },
                    );
                }

                let swapchain_srgb_view = frame.texture.create_view(&TextureViewDescriptor {
                    label: Some("swapchain_srgb_view"),
                    format: Some(srgb_view_format(ctx.config.format)),
                    ..Default::default()
                });
                let target_srgb_view: &TextureView = if scene.capture_sweep_old {
                    &ctx.targets.sweep_old_srgb_view
                } else if scene.sweep.is_some() {
                    &ctx.targets.sweep_new_srgb_view
                } else {
                    &swapchain_srgb_view
                };
                let target_view: &TextureView = if scene.capture_sweep_old {
                    &ctx.targets.sweep_old_view
                } else if scene.sweep.is_some() {
                    &ctx.targets.sweep_new_view
                } else {
                    &swapchain_view
                };

                let lr_scene = liquid_bridge::build_liquid_scene(scene, scene.panels, [sw_w as f32, sw_h as f32]);
                if !scene.is_video_mode && ctx.transparent_active {
                    let is_light = if scene.color_scheme == ColorScheme::Light { 1.0_f32 } else { 0.0_f32 };
                    // bridge.w = is_home (1.0 on Home, 0.0 otherwise).
                    // Note: acrylic_prepare/merge only run for LiquidNative SDR.
                    let bridge_w = if scene.is_home { 1.0_f32 } else { 0.0_f32 };
                    let bridge_u: [f32; 4] = [is_light, scene.glass_opacity.clamp(0.0, 1.0), scene.time, bridge_w];
                    ctx.queue.write_buffer(&self.acrylic_bridge_buf, 0, bytemuck::bytes_of(&bridge_u));
                    {
                        let mut rpass = encoder.begin_render_pass(&RenderPassDescriptor {
                            label: Some("pass2a_acrylic_prepare"),
                            color_attachments: &[Some(RenderPassColorAttachment {
                                view: &ctx.targets.content_view,
                                depth_slice: None,
                                resolve_target: None,
                                ops: Operations {
                                    load: LoadOp::Clear(Color::TRANSPARENT),
                                    store: StoreOp::Store,
                                },
                            })],
                            depth_stencil_attachment: None,
                            timestamp_writes: None,
                            occlusion_query_set: None,
                            multiview_mask: None,
                        });
                        rpass.set_pipeline(&self.acrylic.as_ref().expect("acrylic ensured").prepare_pipeline);
                        rpass.set_bind_group(0, &self.acrylic.as_ref().expect("acrylic ensured").prepare_bg, &[]);
                        rpass.draw(0..3, 0..1);
                    }
                    self.liquid_engine.as_mut().expect("liquid engine ensured").render(
                        &ctx.device,
                        &ctx.queue,
                        &mut encoder,
                        &liquid_rust::Frame {
                            content: &ctx.targets.content_srgb_view,
                            target: &ctx.targets.glass_out_srgb_view,
                            size: (sw_w, sw_h),
                            scale: scene.dpi_scale.max(1.0),
                            content_changed: true,
                        },
                        &lr_scene,
                    );
                    {
                        let mut rpass = encoder.begin_render_pass(&RenderPassDescriptor {
                            label: Some("pass2b_acrylic_merge"),
                            color_attachments: &[Some(RenderPassColorAttachment {
                                view: target_view,
                                depth_slice: None,
                                resolve_target: None,
                                ops: Operations {
                                    load: LoadOp::Clear(Color::TRANSPARENT),
                                    store: StoreOp::Store,
                                },
                            })],
                            depth_stencil_attachment: None,
                            timestamp_writes: None,
                            occlusion_query_set: None,
                            multiview_mask: None,
                        });
                        rpass.set_pipeline(&self.acrylic.as_ref().expect("acrylic ensured").merge_pipeline);
                        rpass.set_bind_group(0, &self.acrylic.as_ref().expect("acrylic ensured").merge_bg, &[]);
                        rpass.draw(0..3, 0..1);
                    }
                } else {
                    self.liquid_engine.as_mut().expect("liquid engine ensured").render(
                        &ctx.device,
                        &ctx.queue,
                        &mut encoder,
                        &liquid_rust::Frame {
                            content: &ctx.targets.scene_srgb_view,
                            target: target_srgb_view,
                            size: (sw_w, sw_h),
                            scale: scene.dpi_scale.max(1.0),
                            content_changed: true,
                        },
                        &lr_scene,
                    );
                }

                if total_panel_count > 0 || !overlay_labels.is_empty() {
                    let mut rpass = encoder.begin_render_pass(&RenderPassDescriptor {
                        label: Some("pass3_liquid_overlay_icons_text"),
                        color_attachments: &[Some(RenderPassColorAttachment {
                            view: target_view,
                            depth_slice: None,
                            resolve_target: None,
                            ops: Operations {
                                load: LoadOp::Load,
                                store: StoreOp::Store,
                            },
                        })],
                        depth_stencil_attachment: None,
                        timestamp_writes: None,
                        occlusion_query_set: None,
                        multiview_mask: None,
                    });
                    if overlay_panel_count > 0 {
                        rpass.set_pipeline(&self.ui_overlay_pipeline);
                        rpass.set_bind_group(0, &self.glass_bg, &[]);
                        rpass.set_vertex_buffer(0, self.glass_instance_buf.slice(..));
                        rpass.draw(0..6, (content_panel_count as u32)..(total_panel_count as u32));
                    }
                    if !overlay_labels.is_empty() {
                        let _ = self.overlay_text_renderer.render(
                            &self.overlay_text_atlas,
                            &self.glyphon_viewport,
                            &mut rpass,
                        );
                    }
                }
            } else {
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
                                load: LoadOp::Clear(Color::TRANSPARENT),
                                store: StoreOp::Store,
                            },
                        })],
                        depth_stencil_attachment: None,
                        timestamp_writes: None,
                        occlusion_query_set: None,
                        multiview_mask: None,
                    });
                    rpass.set_pipeline(self.downsample_pipeline.as_ref().expect("downsample_pipeline ensured"));
                    rpass.set_bind_group(0, &step.bind_group, &[]);
                    rpass.draw(0..3, 0..1);
                }
            }

            // PASS 2B/2C: If Overlay glass sits above Content panels/labels, composite Content into
            // `content_tex`, copy back to `scene_tex` mip0, and refresh `mip1..mip4` so Overlay glass
            // refracts and blurs the live Content cards & text without read/write hazard.
            let has_content_layer = content_panel_count > 0 || !content_labels.is_empty();
            let need_overlay_backdrop_blur = need_blur && overlay_panel_count > 0 && has_content_layer;
            if need_overlay_backdrop_blur {
                {
                    let mut rpass = encoder.begin_render_pass(&RenderPassDescriptor {
                        label: Some("pass2b_content_composite"),
                        color_attachments: &[Some(RenderPassColorAttachment {
                            view: &ctx.targets.content_view,
                            depth_slice: None,
                            resolve_target: None,
                            ops: Operations {
                                load: LoadOp::Clear(Color::TRANSPARENT),
                                store: StoreOp::Store,
                            },
                        })],
                        depth_stencil_attachment: None,
                        timestamp_writes: None,
                        occlusion_query_set: None,
                        multiview_mask: None,
                    });

                    if clip_y > 0 {
                        rpass.set_scissor_rect(0, 0, sw_w, clip_y);
                        rpass.set_pipeline(&self.ambient_pipeline);
                        rpass.set_bind_group(0, active_amb_bg, &[]);
                        rpass.draw(0..3, 0..1);

                        rpass.set_scissor_rect(0, clip_y, sw_w, sw_h - clip_y);
                        rpass.set_pipeline(self.passthrough_pipeline.as_ref().expect("passthrough_pipeline ensured"));
                        rpass.set_bind_group(0, &self.passthrough_bg, &[]);
                        rpass.draw(0..3, 0..1);

                        rpass.set_scissor_rect(0, clip_y, sw_w, sw_h - clip_y);
                    } else {
                        rpass.set_pipeline(self.passthrough_pipeline.as_ref().expect("passthrough_pipeline ensured"));
                        rpass.set_bind_group(0, &self.passthrough_bg, &[]);
                        rpass.draw(0..3, 0..1);
                    }

                    if content_panel_count > 0 {
                        rpass.set_pipeline(self.glass_pipeline.as_ref().expect("glass_pipeline ensured"));
                        rpass.set_bind_group(0, &self.glass_bg, &[]);
                        rpass.set_vertex_buffer(0, self.glass_instance_buf.slice(..));
                        rpass.draw(0..6, 0..(content_panel_count as u32));
                    }
                    if card_count > 0 {
                        rpass.set_pipeline(self.card_pipeline.as_ref().expect("card_pipeline ensured"));
                        for (i, card) in scene.cards[..card_count].iter().enumerate() {
                            let dyn_offset = (i * size_of::<CardUniformsPadded>()) as u32;
                            let bg = if card.use_live_video && scene.has_live_video {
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
                            if card.use_live_video && scene.has_live_video {
                                if let Some((sx, sy, sw2, sh2)) =
                                    Self::preview_card_scissor(card, sw_w, sw_h, clip_y)
                                {
                                    rpass.set_scissor_rect(sx, sy, sw2, sh2);
                                    rpass.draw(0..6, 0..1);
                                    rpass.set_scissor_rect(0, clip_y, sw_w, sw_h - clip_y);
                                    continue;
                                }
                            }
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

                encoder.copy_texture_to_texture(
                    TexelCopyTextureInfo {
                        texture: &ctx.targets.content_tex,
                        mip_level: 0,
                        origin: Origin3d::ZERO,
                        aspect: TextureAspect::All,
                    },
                    TexelCopyTextureInfo {
                        texture: &ctx.targets.scene_tex,
                        mip_level: 0,
                        origin: Origin3d::ZERO,
                        aspect: TextureAspect::All,
                    },
                    Extent3d {
                        width: sw_w,
                        height: sw_h,
                        depth_or_array_layers: 1,
                    },
                );

                for (idx, step) in self.down_steps.iter().enumerate() {
                    let target_view = &ctx.targets.scene_mip_views[idx + 1].0;
                    let mut rpass = encoder.begin_render_pass(&RenderPassDescriptor {
                        label: Some("pass2c_overlay_mip_downsample"),
                        color_attachments: &[Some(RenderPassColorAttachment {
                            view: target_view,
                            depth_slice: None,
                            resolve_target: None,
                            ops: Operations {
                                load: LoadOp::Clear(Color::TRANSPARENT),
                                store: StoreOp::Store,
                            },
                        })],
                        depth_stencil_attachment: None,
                        timestamp_writes: None,
                        occlusion_query_set: None,
                        multiview_mask: None,
                    });
                    rpass.set_pipeline(self.downsample_pipeline.as_ref().expect("downsample_pipeline ensured"));
                    rpass.set_bind_group(0, &step.bind_group, &[]);
                    rpass.draw(0..3, 0..1);
                }
            }

            // Secondary-menu backdrop Gaussian blur for Candy / HDR mode (matches LiquidNative parity)
            if scene.backdrop_blur_strength > 0.01 {
                let blur_u = BlurUniforms {
                    texel_size: [1.0 / sw_w.max(1) as f32, 1.0 / sw_h.max(1) as f32],
                    offset: scene.backdrop_blur_strength.clamp(0.0, 1.0),
                    _pad: light_mode,
                };
                ctx.queue.write_buffer(
                    &self.backdrop_blur_buf,
                    0,
                    bytemuck::bytes_of(&blur_u),
                );
                {
                    let mut rpass = encoder.begin_render_pass(&RenderPassDescriptor {
                        label: Some("pass2d_candy_secondary_backdrop_blur"),
                        color_attachments: &[Some(RenderPassColorAttachment {
                            view: &ctx.targets.content_view,
                            depth_slice: None,
                            resolve_target: None,
                            ops: Operations {
                                load: LoadOp::Clear(Color::TRANSPARENT),
                                store: StoreOp::Store,
                            },
                        })],
                        depth_stencil_attachment: None,
                        timestamp_writes: None,
                        occlusion_query_set: None,
                        multiview_mask: None,
                    });
                    rpass.set_pipeline(self.backdrop_blur_pipeline.as_ref().expect("backdrop_blur_pipeline ensured"));
                    rpass.set_bind_group(0, &self.backdrop_blur_bg, &[]);
                    rpass.draw(0..3, 0..1);
                }
                encoder.copy_texture_to_texture(
                    TexelCopyTextureInfo {
                        texture: &ctx.targets.content_tex,
                        mip_level: 0,
                        origin: Origin3d::ZERO,
                        aspect: TextureAspect::All,
                    },
                    TexelCopyTextureInfo {
                        texture: &ctx.targets.scene_tex,
                        mip_level: 0,
                        origin: Origin3d::ZERO,
                        aspect: TextureAspect::All,
                    },
                    Extent3d {
                        width: sw_w,
                        height: sw_h,
                        depth_or_array_layers: 1,
                    },
                );
                for (idx, step) in self.down_steps.iter().enumerate() {
                    let target_view = &ctx.targets.scene_mip_views[idx + 1].0;
                    let mut rpass = encoder.begin_render_pass(&RenderPassDescriptor {
                        label: Some("pass2d_candy_blur_mip_refresh"),
                        color_attachments: &[Some(RenderPassColorAttachment {
                            view: target_view,
                            depth_slice: None,
                            resolve_target: None,
                            ops: Operations {
                                load: LoadOp::Clear(Color::TRANSPARENT),
                                store: StoreOp::Store,
                            },
                        })],
                        depth_stencil_attachment: None,
                        timestamp_writes: None,
                        occlusion_query_set: None,
                        multiview_mask: None,
                    });
                    rpass.set_pipeline(self.downsample_pipeline.as_ref().expect("downsample_pipeline ensured"));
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
                            load: LoadOp::Clear(Color::TRANSPARENT),
                            store: StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });

                if need_overlay_backdrop_blur || scene.backdrop_blur_strength > 0.01 {
                    // `scene_tex` mip0 already contains clipped Content cards, glass panels & text
                    rpass.set_pipeline(self.passthrough_pipeline.as_ref().expect("passthrough_pipeline ensured"));
                    rpass.set_bind_group(0, &self.passthrough_bg, &[]);
                    rpass.draw(0..3, 0..1);
                } else {
                    // Draw crisp background scene below top bar, and clean ambient above clip_y
                    if clip_y > 0 {
                        rpass.set_scissor_rect(0, 0, sw_w, clip_y);
                        rpass.set_pipeline(&self.ambient_pipeline);
                        rpass.set_bind_group(0, active_amb_bg, &[]);
                        rpass.draw(0..3, 0..1);

                        rpass.set_scissor_rect(0, clip_y, sw_w, sw_h - clip_y);
                        rpass.set_pipeline(self.passthrough_pipeline.as_ref().expect("passthrough_pipeline ensured"));
                        rpass.set_bind_group(0, &self.passthrough_bg, &[]);
                        rpass.draw(0..3, 0..1);

                        rpass.set_scissor_rect(0, 0, sw_w, sw_h);
                    } else {
                        rpass.set_pipeline(self.passthrough_pipeline.as_ref().expect("passthrough_pipeline ensured"));
                        rpass.set_bind_group(0, &self.passthrough_bg, &[]);
                        rpass.draw(0..3, 0..1);
                    }

                    // Layer 0 (Content): Scissored below top bar, drawn BEFORE Overlay glass so Overlay cleanly occludes it
                    if content_panel_count > 0 || card_count > 0 || !content_labels.is_empty() {
                        if clip_y > 0 {
                            rpass.set_scissor_rect(0, clip_y, sw_w, sw_h - clip_y);
                        }
                        if content_panel_count > 0 {
                            rpass.set_pipeline(self.glass_pipeline.as_ref().expect("glass_pipeline ensured"));
                            rpass.set_bind_group(0, &self.glass_bg, &[]);
                            rpass.set_vertex_buffer(0, self.glass_instance_buf.slice(..));
                            rpass.draw(0..6, 0..(content_panel_count as u32));
                        }
                        if card_count > 0 {
                            rpass.set_pipeline(self.card_pipeline.as_ref().expect("card_pipeline ensured"));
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
                }

                // Layer 1 (Overlay): Top bar, floating playback dock, slide-over drawer, HUD toasts
                if overlay_panel_count > 0 {
                    rpass.set_pipeline(self.glass_pipeline.as_ref().expect("glass_pipeline ensured"));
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

            }

            if use_sweep_target {
                self.ensure_sweep(ctx);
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
                            load: LoadOp::Clear(Color::TRANSPARENT),
                            store: StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                rpass.set_pipeline(&self.sweep.as_ref().expect("sweep ensured").pipeline);
                rpass.set_bind_group(0, &self.sweep.as_ref().expect("sweep ensured").bg, &[]);
                rpass.draw(0..3, 0..1);
            }
        }

        ctx.queue.submit(Some(encoder.finish()));
        self.luma_probe.arm_map_after_submit(probe_slot);
        ctx.queue.present(frame);
        self.frame_counter = self.frame_counter.wrapping_add(1);
        if self.frame_counter % 60 == 0 {
            let fc = self.frame_counter;
            self.text_cache.retain(|_, v| fc.saturating_sub(v.last_used_frame) <= 240);
            self.overlay_text_cache.retain(|_, v| fc.saturating_sub(v.last_used_frame) <= 240);
            self.text_atlas.trim();
            self.overlay_text_atlas.trim();
        }
        let _ = &self.fallback_cover_tex;
        Ok(true)
    }

}

#[cfg(test)]
mod scissor_tests {
    use super::LiquidRenderer;
    use crate::CoverCard;

    fn card(cx: f32, cy: f32) -> CoverCard {
        CoverCard {
            cover_id: None,
            center: [cx, cy],
            size: [200.0, 120.0],
            tilt_y_rad: 0.0,
            scale: 1.0,
            alpha: 1.0,
            corner_radius: 16.0,
            accent_rgb: [0.0; 3],
            vinyl_reveal: 0.0,
            reflection_alpha: 0.0,
            hover_glow: 0.0,
            progress_ratio: 0.0,
            spin_angle: 0.0,
            use_live_video: true,
        }
    }

    #[test]
    fn preview_scissor_clips_to_card_rect_and_surface() {
        assert_eq!(
            LiquidRenderer::preview_card_scissor(&card(300.0, 300.0), 1180, 720, 64),
            Some((200, 240, 200, 120))
        );
        // Card hanging off the left edge / under the top clip.
        assert_eq!(
            LiquidRenderer::preview_card_scissor(&card(40.0, 80.0), 1180, 720, 64),
            Some((0, 64, 140, 76))
        );
        // Fully under the clip: nothing to draw.
        assert_eq!(
            LiquidRenderer::preview_card_scissor(&card(300.0, 10.0), 1180, 720, 200),
            None
        );
    }
}
