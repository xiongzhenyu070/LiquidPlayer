//! GPU surface & offscreen framebuffer context with explicit Vulkan-first backend priority:
//! `Vulkan` -> `DirectX 12` -> `OpenGL / GLES` automatic graceful fallback.

use std::sync::Arc;
use wgpu::{
    AdapterInfo, Backends, CompositeAlphaMode, Device, DeviceDescriptor, Extent3d, Instance,
    InstanceDescriptor, InstanceFlags, PowerPreference, PresentMode, Queue, RequestAdapterOptions,
    Surface, SurfaceColorSpace, SurfaceConfiguration, Texture, TextureDescriptor, TextureDimension,
    TextureFormat, TextureUsages, TextureView, TextureViewDescriptor,
};
use winit::{event_loop::ActiveEventLoop, window::Window};

pub struct OffscreenTargets {
    pub scene_tex: Texture,
    pub scene_view: TextureView,
    /// 4-level Dual-Kawase pyramid: [1/2, 1/4, 1/8, 1/16] + upsample scratch [1/8, 1/4, 1/2]
    pub down_views: Vec<(Texture, TextureView, u32, u32)>,
    pub up_views: Vec<(Texture, TextureView, u32, u32)>,
}

impl OffscreenTargets {
    pub fn new(device: &Device, width: u32, height: u32, format: TextureFormat) -> Self {
        let w = width.max(2);
        let h = height.max(2);
        let mk_tex = |label: &str, tw: u32, th: u32| -> (Texture, TextureView, u32, u32) {
            let cw = tw.max(1);
            let ch = th.max(1);
            let tex = device.create_texture(&TextureDescriptor {
                label: Some(label),
                size: Extent3d {
                    width: cw,
                    height: ch,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format,
                usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            let view = tex.create_view(&TextureViewDescriptor::default());
            (tex, view, cw, ch)
        };

        let (scene_tex, scene_view, _, _) = mk_tex("liquid_scene_tex", w, h);

        let mut down_views = Vec::with_capacity(4);
        for lvl in 1..=4 {
            let dw = (w >> lvl).max(1);
            let dh = (h >> lvl).max(1);
            down_views.push(mk_tex("kawase_down", dw, dh));
        }

        // Upsample chain back from 1/16 -> 1/8 -> 1/4 -> 1/2 (final index 2 is creamy 1/2 blur_tex)
        let mut up_views = Vec::with_capacity(3);
        for &lvl in &[3u32, 2u32, 1u32] {
            let uw = (w >> lvl).max(1);
            let uh = (h >> lvl).max(1);
            up_views.push(mk_tex("kawase_up", uw, uh));
        }

        Self {
            scene_tex,
            scene_view,
            down_views,
            up_views,
        }
    }

    pub fn final_blur_view(&self) -> &TextureView {
        &self.up_views[2].1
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
    pub targets: OffscreenTargets,
}

impl GpuContext {
    pub fn new(window: Arc<Window>, event_loop: &ActiveEventLoop) -> Result<Self, String> {
        let size = window.inner_size();
        let width = size.width.max(64);
        let height = size.height.max(64);

        let candidates = [
            (Backends::VULKAN, "Vulkan"),
            (Backends::DX12, "DirectX 12"),
            (Backends::GL, "OpenGL"),
        ];

        let mut chosen = None;
        for (backend_flag, label) in candidates {
            let mut inst_desc = InstanceDescriptor::new_with_display_handle(Box::new(
                event_loop.owned_display_handle(),
            ));
            inst_desc.backends = backend_flag;
            inst_desc.flags = InstanceFlags::empty();

            let instance = Instance::new(inst_desc);
            let Ok(surface) = instance.create_surface(Arc::clone(&window)) else {
                continue;
            };

            let adapter_res = pollster::block_on(instance.request_adapter(&RequestAdapterOptions {
                power_preference: PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
                ..Default::default()
            }));

            if let Ok(adapter) = adapter_res {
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

                if let Ok((device, queue)) = pollster::block_on(adapter.request_device(&dev_desc)) {
                    let info = adapter.get_info();
                    let zc = device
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
                    chosen = Some((instance, surface, adapter, device, queue, info, label, zc));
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
        ) = chosen.ok_or_else(|| {
            "No compatible Vulkan, DX12, or OpenGL graphics adapter found".to_string()
        })?;

        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| {
                matches!(
                    f,
                    TextureFormat::Bgra8UnormSrgb | TextureFormat::Rgba8UnormSrgb
                )
            })
            .unwrap_or_else(|| {
                caps.formats
                    .first()
                    .copied()
                    .unwrap_or(TextureFormat::Bgra8UnormSrgb)
            });

        // Pick AutoVsync / Fifo so 120Hz panels run locked at smooth 120fps without tearing
        let present_mode = if caps.present_modes.contains(&PresentMode::AutoVsync) {
            PresentMode::AutoVsync
        } else {
            PresentMode::Fifo
        };

        let alpha_mode = caps
            .alpha_modes
            .first()
            .copied()
            .unwrap_or(CompositeAlphaMode::Opaque);

        let config = SurfaceConfiguration {
            usage: TextureUsages::RENDER_ATTACHMENT,
            format,
            width,
            height,
            present_mode,
            alpha_mode,
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
            color_space: SurfaceColorSpace::Auto,
        };
        surface.configure(&device, &config);

        let targets = OffscreenTargets::new(&device, width, height, format);

        Ok(Self {
            instance,
            surface,
            device,
            queue,
            config,
            adapter_info,
            backend_label,
            zero_copy_capable,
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
            return Err("VULKAN_EXTERNAL_MEMORY_WIN32 not enabled on this adapter".to_string());
        }
        let hal_dev = unsafe { self.device.as_hal::<wgpu::hal::api::Vulkan>() }
            .ok_or_else(|| "Active wgpu device is not Vulkan".to_string())?;

        let size = Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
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

        let win_handle = windows::Win32::Foundation::HANDLE(nt_handle as *mut core::ffi::c_void);
        let hal_tex = unsafe { hal_dev.texture_from_d3d11_shared_handle(win_handle, &hal_desc) }
            .map_err(|e| format!("texture_from_d3d11_shared_handle failed: {e:?}"))?;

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

        Ok(unsafe {
            self.device.create_texture_from_hal::<wgpu::hal::api::Vulkan>(
                hal_tex,
                &wgpu_desc,
                wgpu::TextureUses::RESOURCE,
            )
        })
    }

    pub fn resize(&mut self, new_width: u32, new_height: u32) {
        if new_width == 0 || new_height == 0 {
            return;
        }
        if self.config.width == new_width && self.config.height == new_height {
            return;
        }
        self.config.width = new_width;
        self.config.height = new_height;
        self.surface.configure(&self.device, &self.config);
        self.targets =
            OffscreenTargets::new(&self.device, new_width, new_height, self.config.format);
    }
}
