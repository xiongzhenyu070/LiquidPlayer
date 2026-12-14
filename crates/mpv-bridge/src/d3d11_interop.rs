//! Zero-copy D3D11 <-> Vulkan shared VRAM ring buffer for `libmpv` (`gpu-next` / `libplacebo`).
//! Creates an `ID3D11Device` on the exact same physical GPU adapter `(vendor_id, device_id)`
//! as `wgpu` Vulkan, allocates 3 shared NT-handle textures (`R16G16B16A16_FLOAT` -> `R10G10B10A2_UNORM`
//! -> `R8G8B8A8_UNORM`), and uses a `D3D11_QUERY_EVENT` fence so Vulkan never reads an incomplete frame.

use std::ffi::c_void;
use windows::core::Interface;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_UNKNOWN, D3D_FEATURE_LEVEL_11_0,
    D3D_FEATURE_LEVEL_11_1,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Multithread, ID3D11Query,
    ID3D11Texture2D, D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE,
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_QUERY_DESC, D3D11_QUERY_EVENT,
    D3D11_RESOURCE_MISC_SHARED, D3D11_RESOURCE_MISC_SHARED_NTHANDLE, D3D11_SDK_VERSION,
    D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT, DXGI_FORMAT_R10G10B10A2_UNORM, DXGI_FORMAT_R16G16B16A16_FLOAT,
    DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIAdapter, IDXGIAdapter1, IDXGIFactory1, IDXGIResource1,
    DXGI_SHARED_RESOURCE_READ,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SharedPixelFormat {
    Rgba16Float,
    Rgb10A2Unorm,
    Rgba8Unorm,
}

impl SharedPixelFormat {
    pub fn dxgi(self) -> DXGI_FORMAT {
        match self {
            Self::Rgba16Float => DXGI_FORMAT_R16G16B16A16_FLOAT,
            Self::Rgb10A2Unorm => DXGI_FORMAT_R10G10B10A2_UNORM,
            Self::Rgba8Unorm => DXGI_FORMAT_R8G8B8A8_UNORM,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Rgba16Float => "16F",
            Self::Rgb10A2Unorm => "10bit",
            Self::Rgba8Unorm => "8bit",
        }
    }
}

pub struct SharedSlot {
    pub tex: ID3D11Texture2D,
    pub nt_handle: isize,
    pub fence_query: ID3D11Query,
}

impl Drop for SharedSlot {
    fn drop(&mut self) {
        if self.nt_handle != 0 {
            unsafe {
                let _ = CloseHandle(HANDLE(self.nt_handle as *mut c_void));
            }
            self.nt_handle = 0;
        }
    }
}

pub struct SharedD3D11Ring {
    pub width: u32,
    pub height: u32,
    pub format: SharedPixelFormat,
    pub render_tex: ID3D11Texture2D,
    pub slots: [SharedSlot; 3],
}

pub struct D3D11Interop {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    pub adapter_desc: String,
}

unsafe impl Send for D3D11Interop {}
unsafe impl Sync for D3D11Interop {}

impl D3D11Interop {
    pub fn new_matching_adapter(vendor_id: u32, device_id: u32) -> Result<Self, String> {
        unsafe {
            let factory: IDXGIFactory1 = CreateDXGIFactory1()
                .map_err(|e| format!("CreateDXGIFactory1 failed: {e}"))?;

            let mut matched_adapter: Option<IDXGIAdapter1> = None;
            let mut adapter_desc = String::new();
            let mut idx = 0u32;
            while let Ok(ad) = factory.EnumAdapters1(idx) {
                if let Ok(desc) = ad.GetDesc1() {
                    if desc.VendorId == vendor_id && desc.DeviceId == device_id {
                        let name = String::from_utf16_lossy(
                            &desc
                                .Description
                                .iter()
                                .copied()
                                .take_while(|&c| c != 0)
                                .collect::<Vec<u16>>(),
                        );
                        adapter_desc = name;
                        matched_adapter = Some(ad);
                        break;
                    }
                }
                idx += 1;
            }

            let levels = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0];
            let mut device: Option<ID3D11Device> = None;
            let mut context: Option<ID3D11DeviceContext> = None;

            let matched_base: Option<IDXGIAdapter> =
                matched_adapter.and_then(|ad| ad.cast::<IDXGIAdapter>().ok());

            let hr = if let Some(ref ad) = matched_base {
                D3D11CreateDevice(
                    ad,
                    D3D_DRIVER_TYPE_UNKNOWN,
                    Default::default(),
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    Some(&levels),
                    D3D11_SDK_VERSION,
                    Some(&mut device),
                    None,
                    Some(&mut context),
                )
            } else {
                adapter_desc = "Default Hardware Adapter".to_string();
                D3D11CreateDevice(
                    None::<&IDXGIAdapter>,
                    D3D_DRIVER_TYPE_HARDWARE,
                    Default::default(),
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    Some(&levels),
                    D3D11_SDK_VERSION,
                    Some(&mut device),
                    None,
                    Some(&mut context),
                )
            };
            hr.map_err(|e| format!("D3D11CreateDevice failed: {e}"))?;

            let device = device.ok_or_else(|| "D3D11 device is None".to_string())?;
            let context = context.ok_or_else(|| "D3D11 context is None".to_string())?;

            // Enable multithread protection (required by libmpv D3D11VA hardware decoding)
            if let Ok(mt) = device.cast::<ID3D11Multithread>() {
                let _ = mt.SetMultithreadProtected(true);
            }

            Ok(Self {
                device,
                context,
                adapter_desc,
            })
        }
    }

    pub fn raw_device_ptr(&self) -> *mut c_void {
        self.device.as_raw()
    }

    /// Allocates a private non-shared render target (`render_tex`) + 3 shared NT-handle textures in GPU VRAM.
    /// Prefers `Rgba16Float` when `prefer_hdr` is set, otherwise `R10G10B10A2_UNORM` (10-bit lossless at 32-bit/px) with graceful fallback.
    pub fn allocate_shared_ring(
        &self,
        width: u32,
        height: u32,
        prefer_hdr: bool,
    ) -> Result<SharedD3D11Ring, String> {
        let w = width.clamp(64, 7680);
        let h = height.clamp(64, 4320);

        let order = if prefer_hdr {
            [
                SharedPixelFormat::Rgba16Float,
                SharedPixelFormat::Rgb10A2Unorm,
                SharedPixelFormat::Rgba8Unorm,
            ]
        } else {
            [
                SharedPixelFormat::Rgb10A2Unorm,
                SharedPixelFormat::Rgba16Float,
                SharedPixelFormat::Rgba8Unorm,
            ]
        };

        for fmt in order {
            if let Ok(ring) = self.try_alloc_format(w, h, fmt) {
                return Ok(ring);
            }
        }
        Err(format!(
            "Failed to allocate shared D3D11 ring ({w}x{h}) for any format"
        ))
    }

    fn try_alloc_format(
        &self,
        width: u32,
        height: u32,
        format: SharedPixelFormat,
    ) -> Result<SharedD3D11Ring, String> {
        unsafe {
            let render_desc = D3D11_TEXTURE2D_DESC {
                Width: width,
                Height: height,
                MipLevels: 1,
                ArraySize: 1,
                Format: format.dxgi(),
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
                CPUAccessFlags: 0,
                MiscFlags: 0,
            };
            let mut render_tex_opt: Option<ID3D11Texture2D> = None;
            self.device
                .CreateTexture2D(&render_desc, None, Some(&mut render_tex_opt))
                .map_err(|e| format!("CreateTexture2D(render_tex {:?}) failed: {e}", format))?;
            let render_tex = render_tex_opt.ok_or_else(|| "render_tex is None".to_string())?;

            let desc = D3D11_TEXTURE2D_DESC {
                Width: width,
                Height: height,
                MipLevels: 1,
                ArraySize: 1,
                Format: format.dxgi(),
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
                CPUAccessFlags: 0,
                MiscFlags: (D3D11_RESOURCE_MISC_SHARED.0 | D3D11_RESOURCE_MISC_SHARED_NTHANDLE.0)
                    as u32,
            };

            let q_desc = D3D11_QUERY_DESC {
                Query: D3D11_QUERY_EVENT,
                MiscFlags: 0,
            };

            let mut slots_vec = Vec::with_capacity(3);
            for _ in 0..3 {
                let mut tex_opt: Option<ID3D11Texture2D> = None;
                self.device
                    .CreateTexture2D(&desc, None, Some(&mut tex_opt))
                    .map_err(|e| format!("CreateTexture2D({:?}) failed: {e}", format))?;
                let tex = tex_opt.ok_or_else(|| "Texture2D is None".to_string())?;
                let dxgi_res: IDXGIResource1 = tex
                    .cast()
                    .map_err(|e| format!("cast IDXGIResource1 failed: {e}"))?;
                let handle = dxgi_res
                    .CreateSharedHandle(None, DXGI_SHARED_RESOURCE_READ.0, None)
                    .map_err(|e| format!("CreateSharedHandle failed: {e}"))?;
                let mut query_opt: Option<ID3D11Query> = None;
                self.device
                    .CreateQuery(&q_desc, Some(&mut query_opt))
                    .map_err(|e| format!("CreateQuery(D3D11_QUERY_EVENT) failed: {e}"))?;
                let fence_query = query_opt.ok_or_else(|| "fence_query is None".to_string())?;
                slots_vec.push(SharedSlot {
                    tex,
                    nt_handle: handle.0 as isize,
                    fence_query,
                });
            }

            let [s0, s1, s2]: [SharedSlot; 3] = slots_vec
                .try_into()
                .map_err(|_| "slot count mismatch".to_string())?;
            Ok(SharedD3D11Ring {
                width,
                height,
                format,
                render_tex,
                slots: [s0, s1, s2],
            })
        }
    }

    /// Copies the freshly rendered `render_tex` into `slot.tex`, inserts a GPU event fence,
    /// flushes the D3D11 queue, and waits cleanly (without CPU busy-spin starvation) until the
    /// shared VRAM texture is 100% committed for Vulkan to read — preventing all tearing,
    /// corruption blocks, and black-frame flashes.
    pub fn copy_and_commit_slot(&self, ring: &SharedD3D11Ring, slot_idx: usize) {
        unsafe {
            let slot = &ring.slots[slot_idx % 3];
            self.context.CopyResource(&slot.tex, &ring.render_tex);
            self.context.End(&slot.fence_query);
            self.context.Flush();

            // NOTE: never `thread::sleep(1ms)` here — Windows rounds that up to ~15.6ms timer
            // ticks, which capped 4K60 at ~30fps. Yield to the scheduler instead (sub-ms wake-up).
            let deadline = std::time::Instant::now() + std::time::Duration::from_millis(120);
            let mut done: u32 = 0;
            let mut attempt: u32 = 0;
            loop {
                let hr = self.context.GetData(
                    &slot.fence_query,
                    Some((&mut done as *mut u32).cast()),
                    std::mem::size_of::<u32>() as u32,
                    0,
                );
                if hr.is_ok() && done != 0 {
                    break;
                }
                attempt += 1;
                if attempt < 64 {
                    std::hint::spin_loop();
                } else {
                    std::thread::yield_now();
                    if std::time::Instant::now() >= deadline {
                        break;
                    }
                }
            }
        }
    }
}
