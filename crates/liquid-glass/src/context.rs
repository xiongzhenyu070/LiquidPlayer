//! GPU surface & offscreen framebuffer context with explicit Vulkan-first backend priority:
//! `Vulkan` -> `DirectX 12` -> `OpenGL / GLES` automatic graceful fallback.

use std::sync::Arc;
use wgpu::{
    AdapterInfo, Backends, CompositeAlphaMode, Device, DeviceDescriptor, Dx12Compiler,
    Dx12SwapchainKind,
    Extent3d, Instance,
    InstanceDescriptor, InstanceFlags, PowerPreference, PresentMode, Queue, RequestAdapterOptions,
    Surface, SurfaceColorSpace, SurfaceConfiguration, Texture, TextureDescriptor, TextureDimension,
    TextureFormat, TextureUsages, TextureView, TextureViewDescriptor,
};
use winit::{event_loop::ActiveEventLoop, window::Window};

#[derive(Clone)]
pub struct OffscreenTargets {
    pub scene_tex: Texture,
    /// Full mip-chain view (`0..mip_count`) for continuous trilinear `textureSampleLevel` in Pass 3
    pub scene_view: TextureView,
    /// Single-level mip views `[mip0 (1x), mip1 (1/2), ..., mip4 (1/16)]` for Pass 1 & Pass 2 downsample
    pub scene_mip_views: Vec<(TextureView, u32, u32)>,
    /// Dual textures for `glass-sweep` theme transition (used only during active transition)
    pub sweep_old_tex: Texture,
    pub sweep_old_view: TextureView,
    pub sweep_new_tex: Texture,
    pub sweep_new_view: TextureView,
    pub sweep_old_srgb_view: TextureView,
    pub sweep_new_srgb_view: TextureView,
    pub scene_srgb_view: TextureView,
    /// Single-mip offscreen target for Content layer compositing before copying into `scene_tex` mip0
    pub content_tex: Texture,
    pub content_view: TextureView,
    pub content_srgb_view: TextureView,
    pub glass_out_tex: Texture,
    pub glass_out_view: TextureView,
    pub glass_out_srgb_view: TextureView,
}

pub fn srgb_view_format(format: TextureFormat) -> TextureFormat {
    match format {
        TextureFormat::Bgra8Unorm => TextureFormat::Bgra8UnormSrgb,
        TextureFormat::Rgba8Unorm => TextureFormat::Rgba8UnormSrgb,
        other => other,
    }
}

pub fn srgb_view_formats_vec(format: TextureFormat) -> Vec<TextureFormat> {
    let srgb = srgb_view_format(format);
    if srgb != format { vec![srgb] } else { vec![] }
}

impl OffscreenTargets {
    pub fn new(device: &Device, width: u32, height: u32, format: TextureFormat) -> Self {
        let w = width.max(2);
        let h = height.max(2);
        // Only build <=5 mip levels (1x, 1/2, 1/4, 1/8, 1/16) — matches max sampled LOD ~2.2..4.0
        let max_dim = w.max(h);
        let mip_count = (max_dim.ilog2() + 1).min(5);

        let srgb_fmt = srgb_view_format(format);
        let extra_views = srgb_view_formats_vec(format);
        let scene_tex = device.create_texture(&TextureDescriptor {
            label: Some("liquid_scene_tex"),
            size: Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: mip_count,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format,
            usage: TextureUsages::RENDER_ATTACHMENT
                | TextureUsages::TEXTURE_BINDING
                | TextureUsages::COPY_DST,
            view_formats: &extra_views,
        });
        let scene_srgb_view = scene_tex.create_view(&TextureViewDescriptor {
            label: Some("liquid_scene_srgb_view"),
            format: Some(srgb_fmt),
            base_mip_level: 0,
            mip_level_count: Some(1),
            ..Default::default()
        });
        let scene_view = scene_tex.create_view(&TextureViewDescriptor {
            label: Some("liquid_scene_full_mip_view"),
            base_mip_level: 0,
            mip_level_count: Some(mip_count),
            ..Default::default()
        });

        let mut scene_mip_views = Vec::with_capacity(mip_count as usize);
        for lvl in 0..mip_count {
            let mw = (w >> lvl).max(1);
            let mh = (h >> lvl).max(1);
            let view = scene_tex.create_view(&TextureViewDescriptor {
                label: Some("liquid_scene_mip_view"),
                base_mip_level: lvl,
                mip_level_count: Some(1),
                ..Default::default()
            });
            scene_mip_views.push((view, mw, mh));
        }

        let mk_full = |label: &str| -> (Texture, TextureView) {
            let tex = device.create_texture(&TextureDescriptor {
                label: Some(label),
                size: Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format,
                usage: TextureUsages::RENDER_ATTACHMENT
                | TextureUsages::TEXTURE_BINDING
                | TextureUsages::COPY_DST,
                view_formats: &extra_views,
            });
            let view = tex.create_view(&TextureViewDescriptor::default());
            (tex, view)
        };
        let (sweep_old_tex, sweep_old_view) = mk_full("sweep_old_tex");
        let (sweep_new_tex, sweep_new_view) = mk_full("sweep_new_tex");
        let sweep_old_srgb_view = sweep_old_tex.create_view(&TextureViewDescriptor {
            label: Some("sweep_old_srgb_view"),
            format: Some(srgb_fmt),
            ..Default::default()
        });
        let sweep_new_srgb_view = sweep_new_tex.create_view(&TextureViewDescriptor {
            label: Some("sweep_new_srgb_view"),
            format: Some(srgb_fmt),
            ..Default::default()
        });

        let content_tex = device.create_texture(&TextureDescriptor {
            label: Some("liquid_content_tex"),
            size: Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_SRC,
            view_formats: &extra_views,
        });
        let content_view = content_tex.create_view(&TextureViewDescriptor::default());
        let content_srgb_view = content_tex.create_view(&TextureViewDescriptor {
            label: Some("liquid_content_srgb_view"),
            format: Some(srgb_fmt),
            ..Default::default()
        });
        let (glass_out_tex, glass_out_view) = mk_full("liquid_glass_out_tex");
        let glass_out_srgb_view = glass_out_tex.create_view(&TextureViewDescriptor {
            label: Some("liquid_glass_out_srgb_view"),
            format: Some(srgb_fmt),
            ..Default::default()
        });

        Self {
            scene_tex,
            scene_view,
            scene_mip_views,
            sweep_old_tex,
            sweep_old_view,
            sweep_new_tex,
            sweep_new_view,
            sweep_old_srgb_view,
            sweep_new_srgb_view,
            scene_srgb_view,
            content_tex,
            content_view,
            content_srgb_view,
            glass_out_tex,
            glass_out_view,
            glass_out_srgb_view,
        }
    }

    pub fn scene_base_view(&self) -> &TextureView {
        &self.scene_mip_views[0].0
    }
}

pub struct GpuContext {
    pub instance: Instance,
    pub surface: Surface<'static>,
    pub device: Device,
    pub queue: Queue,
    pub config: SurfaceConfiguration,
    pub adapter_info: AdapterInfo,
    pub backend_label: &'static str,
    pub zero_copy_capable: bool,
    /// True when DX12 pipelines compile through DXC (dynamic/static).
    /// Lets the app rebuild on FXC if DXC pipeline compilation fails.
    pub dxc_active: bool,
    pub hdr_active: bool,
    pub transparent_active: bool,
    pub targets: OffscreenTargets,
}

impl GpuContext {
    pub fn new(
        window: Arc<Window>,
        event_loop: &ActiveEventLoop,
        request_hdr: bool,
    ) -> Result<Self, String> {
        let size = window.inner_size();
        let width = size.width.max(64);
        let height = size.height.max(64);

        let candidates = [
            (Backends::DX12, "DirectX 12"),
            (Backends::VULKAN, "Vulkan"),
            (Backends::GL, "OpenGL"),
        ];

        crate::boot::mark("gpu.enter");
        let mut chosen = None;
        let mut dxc_active = false;
        for (backend_flag, label) in candidates {
            let mut inst_desc = InstanceDescriptor::new_with_display_handle(Box::new(
                event_loop.owned_display_handle(),
            ));
            inst_desc.backends = backend_flag;
            inst_desc.flags = InstanceFlags::empty();
            if backend_flag == Backends::DX12 {
                // DirectComposition (`DxgiFromVisual`) is required on Windows DX12 to expose
                // `CompositeAlphaMode::PreMultiplied` so native Win11 DWM Acrylic shows through.
                // Respects `WGPU_DX12_PRESENTATION_SYSTEM` override (e.g. `hwnd` for RenderDoc).
                inst_desc.backend_options.dx12.presentation_system =
                    Dx12SwapchainKind::DxgiFromVisual.with_env();
                // Boot step 1: DXC compiles WGSL->DXIL far faster than the
                // legacy FXC path. Probe for a side-by-side dxcompiler.dll
                // (next to the exe, then cwd); when present use it
                // explicitly, otherwise `Auto` lets wgpu try a
                // statically-linked DXC / PATH lookup and silently fall
                // back to FXC. `WGPU_DX12_COMPILER` still overrides.
                inst_desc.backend_options.dx12.shader_compiler =
                    probe_dx12_compiler().with_env();
                dxc_active = matches!(
                    inst_desc.backend_options.dx12.shader_compiler,
                    Dx12Compiler::DynamicDxc { .. } | Dx12Compiler::StaticDxc
                );
                log::info!(
                    "DX12 shader compiler final: {:?} (dxc_active={dxc_active})",
                    inst_desc.backend_options.dx12.shader_compiler
                );
            }

            let _bt=std::time::Instant::now();
            let instance = Instance::new(inst_desc);
            crate::boot::span(&format!("gpu.{label}.instance_new"),_bt); let _bt=std::time::Instant::now();
            let Ok(surface) = instance.create_surface(Arc::clone(&window)) else {
                continue;
            };

            crate::boot::span(&format!("gpu.{label}.create_surface"),_bt); let _bt=std::time::Instant::now();
            let adapter_res = pollster::block_on(instance.request_adapter(&RequestAdapterOptions {
                power_preference: PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
                ..Default::default()
            }));

            crate::boot::span(&format!("gpu.{label}.request_adapter"),_bt);
            if let Ok(adapter) = adapter_res {
                let _bt=std::time::Instant::now();
                let supported = adapter.features();
                let mut required_features = wgpu::Features::empty();
                if backend_flag == Backends::VULKAN
                    && supported.contains(wgpu::Features::VULKAN_EXTERNAL_MEMORY_WIN32)
                {
                    required_features |= wgpu::Features::VULKAN_EXTERNAL_MEMORY_WIN32;
                }

                let dev_desc = DeviceDescriptor {
                    label: Some("liquid_gpu_device"),
                    required_features,
                    ..Default::default()
                };

                let _dev_res = pollster::block_on(adapter.request_device(&dev_desc));
                crate::boot::span(&format!("gpu.{label}.request_device"),_bt);
                if let Ok((device, queue)) = _dev_res {
                    let info = adapter.get_info();
                    let zc = backend_flag == Backends::DX12
                        || device
                            .features()
                            .contains(wgpu::Features::VULKAN_EXTERNAL_MEMORY_WIN32);
                    log::info!(
                        "Initialized GPU backend [{}] on adapter: {} (vendor=0x{:04x}, device=0x{:04x}, {:?}, zero_copy_win32={})",
                        label,
                        info.name,
                        info.vendor,
                        info.device,
                        info.device_type,
                        zc
                    );
                    chosen = Some((instance, surface, adapter, device, queue, info, label, zc, backend_flag == Backends::DX12 && dxc_active));
                    break;
                }
            }
        }

        let (
            instance,
            surface,
            adapter,
            device,
            queue,
            adapter_info,
            backend_label,
            zero_copy_capable,
            dxc_active,
        ) = chosen.ok_or_else(|| {
            "No compatible Vulkan, DX12, or OpenGL graphics adapter found".to_string()
        })?;

        let _bt=std::time::Instant::now();
        let caps = surface.get_capabilities(&adapter);
        crate::boot::span("gpu.surface_capabilities",_bt); let _bt=std::time::Instant::now();
        let mut hdr_active = false;
        // Non-sRGB surface format so glass optics operate directly on sRGB-encoded values
        // matching bilalgursen/liquid-glass (WebGL2 premultiplied sRGB pipeline), unless scRGB HDR is requested and supported.
        let format = if request_hdr && caps.formats.contains(&TextureFormat::Rgba16Float) {
            hdr_active = true;
            log::info!("HDR output active: using Rgba16Float scRGB swapchain");
            TextureFormat::Rgba16Float
        } else {
            if request_hdr {
                log::warn!("Requested HDR output, but Rgba16Float surface is unavailable; falling back to SDR");
            }
            caps.formats
                .iter()
                .copied()
                .find(|f| matches!(f, TextureFormat::Bgra8Unorm | TextureFormat::Rgba8Unorm))
                .unwrap_or_else(|| {
                    caps.formats
                        .first()
                        .copied()
                        .unwrap_or(TextureFormat::Bgra8Unorm)
                })
        };

        // Pick AutoVsync / Fifo so 120Hz panels run locked at smooth 120fps without tearing
        let present_mode = if caps.present_modes.contains(&PresentMode::AutoVsync) {
            PresentMode::AutoVsync
        } else {
            PresentMode::Fifo
        };

        let alpha_mode = [
            CompositeAlphaMode::PreMultiplied,
            CompositeAlphaMode::PostMultiplied,
            CompositeAlphaMode::Inherit,
        ]
        .into_iter()
        .find(|m| caps.alpha_modes.contains(m))
        .unwrap_or_else(|| {
            caps.alpha_modes
                .first()
                .copied()
                .unwrap_or(CompositeAlphaMode::Opaque)
        });
        let monitor_hz = window.current_monitor().and_then(|m| m.refresh_rate_millihertz()).map(|mhz| mhz as f32 / 1000.0);
        let transparent_active = alpha_mode != CompositeAlphaMode::Opaque;
        log::info!(
            "GPU backend={backend_label}, format={format:?}, present_mode={present_mode:?}, alpha_mode={alpha_mode:?}, transparent_active={transparent_active}, hdr_active={hdr_active}, monitor_hz={monitor_hz:?}"
        );

        let config = SurfaceConfiguration {
            usage: TextureUsages::RENDER_ATTACHMENT,
            format,
            width,
            height,
            present_mode,
            alpha_mode,
            view_formats: srgb_view_formats_vec(format),
            desired_maximum_frame_latency: 2,
            color_space: SurfaceColorSpace::Auto,
        };
        debug_assert!(should_configure_surface(config.width, config.height));
        surface.configure(&device, &config);
        crate::boot::span("gpu.surface_configure_and_caps_select",_bt); let _bt=std::time::Instant::now();

        let targets = OffscreenTargets::new(&device, width, height, format);
        crate::boot::span("gpu.offscreen_targets",_bt);

        Ok(Self {
            instance,
            surface,
            device,
            queue,
            config,
            adapter_info,
            backend_label,
            zero_copy_capable,
            dxc_active,
            hdr_active,
            transparent_active,
            targets,
        })
    }

    /// Imports a Windows DXGI / D3D11 shared NT handle directly into Vulkan VRAM with ZERO CPU copies.
    ///
    /// # Safety
    /// `nt_handle` must be a valid Win32 shared NT handle for a 2D D3D11 texture matching `(width, height, format)`.
    pub unsafe fn import_d3d11_shared_texture(
        &self,
        nt_handle: isize,
        width: u32,
        height: u32,
        format: TextureFormat,
    ) -> Result<Texture, String> {
        if !self.zero_copy_capable {
            return Err("Zero-copy D3D11 interop not enabled on this adapter".to_string());
        }

        let size = Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let win_handle = windows::Win32::Foundation::HANDLE(nt_handle as *mut core::ffi::c_void);
        let wgpu_desc = TextureDescriptor {
            label: Some("mpv_d3d11_zero_copy_tex"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format,
            usage: TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        };

        // Native DX12 zero-copy path: ID3D12Device::OpenSharedHandle directly on the D3D11 NT handle
        if let Some(hal_dev) = unsafe { self.device.as_hal::<wgpu::hal::api::Dx12>() } {
            let mut raw_res: Option<windows::Win32::Graphics::Direct3D12::ID3D12Resource> = None;
            unsafe {
                hal_dev
                    .raw_device()
                    .OpenSharedHandle(win_handle, &mut raw_res)
                    .map_err(|e| format!("DX12 OpenSharedHandle failed: {e}"))?;
            }
            let resource =
                raw_res.ok_or_else(|| "DX12 OpenSharedHandle returned null resource".to_string())?;
            let hal_tex = unsafe {
                wgpu::hal::dx12::Device::texture_from_raw(
                    resource,
                    format,
                    TextureDimension::D2,
                    size,
                    1,
                    1,
                )
            };
            return Ok(unsafe {
                self.device.create_texture_from_hal::<wgpu::hal::api::Dx12>(
                    hal_tex,
                    &wgpu_desc,
                    wgpu::TextureUses::RESOURCE,
                )
            });
        }

        // Vulkan zero-copy path: VK_KHR_external_memory_win32
        let hal_dev = unsafe { self.device.as_hal::<wgpu::hal::api::Vulkan>() }
            .ok_or_else(|| "Active wgpu device is neither DX12 nor Vulkan".to_string())?;
        let hal_desc = wgpu::hal::TextureDescriptor {
            label: Some("mpv_d3d11_zero_copy_hal_tex"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format,
            usage: wgpu::TextureUses::RESOURCE,
            memory_flags: wgpu::hal::MemoryFlags::empty(),
            view_formats: vec![],
        };
        let hal_tex = unsafe { hal_dev.texture_from_d3d11_shared_handle(win_handle, &hal_desc) }
            .map_err(|e| format!("texture_from_d3d11_shared_handle failed: {e:?}"))?;

        Ok(unsafe {
            self.device.create_texture_from_hal::<wgpu::hal::api::Vulkan>(
                hal_tex,
                &wgpu_desc,
                wgpu::TextureUses::RESOURCE,
            )
        })
    }

    /// Present a single zero-pipeline transparent clear frame immediately after
    /// creating the swapchain so DirectComposition reveals native DWM Acrylic
    /// right away (no white flash) while Tier-0 pipelines compile off-thread.
    pub fn present_initial_transparent_frame(&mut self) {
        if !should_configure_surface(self.config.width, self.config.height) {
            return;
        }
        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f)
            | wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
            _ => return,
        };
        let view = frame.texture.create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("initial_transparent_clear"),
            });
        {
            let _rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("initial_transparent_clear_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
        }
        self.queue.submit(std::iter::once(encoder.finish()));
        self.queue.present(frame);
    }

    /// Reconfigure the surface at its current size (Outdated/Lost
    /// recovery). Zero-size configures are a wgpu validation error and
    /// are always skipped; returns whether configure actually ran.
    pub fn reconfigure_surface(&mut self) -> bool {
        if !should_configure_surface(self.config.width, self.config.height) {
            log::warn!(
                "surface reconfigure skipped: zero size {}x{}",
                self.config.width,
                self.config.height
            );
            return false;
        }
        self.surface.configure(&self.device, &self.config);
        true
    }

    /// Resize to a non-zero size; zero (minimized) and same-size events
    /// are skipped without touching the surface or offscreen targets.
    /// Returns whether the size actually changed.
    pub fn resize(&mut self, new_width: u32, new_height: u32) -> bool {
        if !should_configure_surface(new_width, new_height) {
            return false;
        }
        if self.config.width == new_width && self.config.height == new_height {
            return false;
        }
        self.config.width = new_width;
        self.config.height = new_height;
        self.surface.configure(&self.device, &self.config);
        self.targets =
            OffscreenTargets::new(&self.device, new_width, new_height, self.config.format);
        true
    }
}

/// A surface may only be configured at a non-zero size.
pub fn should_configure_surface(width: u32, height: u32) -> bool {
    width > 0 && height > 0
}

/// Find a side-by-side `dxcompiler.dll` in the given directories.
/// Returns the full path to the first one found.
fn find_dxcompiler_in(dirs: &[std::path::PathBuf]) -> Option<std::path::PathBuf> {
    dirs.iter()
        .map(|dir| dir.join("dxcompiler.dll"))
        .find(|candidate| candidate.is_file())
}

/// Choose the DX12 shader compiler: explicit dynamic DXC when a
/// `dxcompiler.dll` ships next to the executable (or in the working
/// directory, which covers dev runs), otherwise wgpu's `Auto` chain
/// (static DXC -> PATH -> FXC fallback). Never fails: a missing DLL simply
/// means the FXC path, exactly as before.
fn probe_dx12_compiler() -> Dx12Compiler {
    let mut dirs: Vec<std::path::PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            dirs.push(dir.to_path_buf());
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        if !dirs.contains(&cwd) {
            dirs.push(cwd);
        }
    }
    match find_dxcompiler_in(&dirs) {
        Some(path) => {
            let has_dxil = path
                .parent()
                .map(|dir| dir.join("dxil.dll").is_file())
                .unwrap_or(false);
            log::info!(
                "DX12 shader compiler: dynamic DXC at {} (dxil.dll {})",
                path.display(),
                if has_dxil { "present" } else { "missing, DXC may still work" }
            );
            Dx12Compiler::DynamicDxc {
                dxc_path: path.to_string_lossy().into_owned(),
            }
        }
        None => {
            log::info!(
                "DX12 shader compiler: no side-by-side dxcompiler.dll, using Auto (FXC fallback)"
            );
            Dx12Compiler::Auto
        }
    }
}

#[cfg(test)]
mod dxc_probe_tests {
    use super::{find_dxcompiler_in, should_configure_surface};

    #[test]
    fn zero_size_surface_is_never_configured() {
        assert!(!should_configure_surface(0, 720));
        assert!(!should_configure_surface(1180, 0));
        assert!(!should_configure_surface(0, 0));
        assert!(should_configure_surface(1180, 720));
    }

    #[test]
    fn finds_side_by_side_dxcompiler() {
        let dir = std::env::temp_dir().join(format!(
            "liquid-dxc-probe-{}",
            std::process::id()
        ));
        let _ = std::fs::create_dir_all(&dir);
        assert!(find_dxcompiler_in(std::slice::from_ref(&dir)).is_none());
        let dll = dir.join("dxcompiler.dll");
        std::fs::write(&dll, b"stub").unwrap();
        assert_eq!(find_dxcompiler_in(std::slice::from_ref(&dir)), Some(dll.clone()));
        let _ = std::fs::remove_file(&dll);
        let _ = std::fs::remove_dir(&dir);
    }
}
