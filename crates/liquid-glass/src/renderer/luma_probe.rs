//! Non-blocking 32x18 GPU luminance & perimeter color probe for zero-copy video playback.
//! Gives CPU-side text labels unified per-element black/white contrast and live ambient colors
//! without stalling the swapchain or requiring CPU video frame readbacks.

use super::types::BlurUniforms;
use crate::Rect;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use wgpu::*;

const PROBE_W: u32 = 32;
const PROBE_H: u32 = 18;
const PADDED_BPR: u32 = 256; // wgpu::COPY_BYTES_PER_ROW_ALIGNMENT
const BUF_SIZE: u64 = (PADDED_BPR * PROBE_H) as u64; // 4608 bytes
const CAPTURE_INTERVAL: Duration = Duration::from_millis(32); // ~30Hz

enum ProbeSlotState {
    Idle,
    PendingMap,
    Mapping(Arc<AtomicU8>),
}

struct StagingSlot {
    buf: Buffer,
    state: ProbeSlotState,
}

pub(super) struct LumaProbe {
    tex: Texture,
    view: TextureView,
    pipeline: RenderPipeline,
    uniform_buf: Buffer,
    bg: BindGroup,
    slots: [StagingSlot; 2],
    grid_luma: [f32; (PROBE_W * PROBE_H) as usize],
    has_valid_grid: bool,
    perimeter_colors: Option<([f32; 3], [f32; 3])>,
    last_capture_at: Option<Instant>,
}

impl LumaProbe {
    pub(super) fn new(
        device: &Device,
        queue: &Queue,
        blur_bgl: &BindGroupLayout,
        blur_pl: &PipelineLayout,
        sampler: &Sampler,
        scene_base_view: &TextureView,
    ) -> Self {
        let shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("luma_probe_wgsl"),
            source: ShaderSource::Wgsl(include_str!("../shaders/blur.wgsl").into()),
        });
        let pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("luma_probe_pipeline"),
            layout: Some(blur_pl),
            vertex: VertexState {
                module: &shader,
                entry_point: Some("vs_fullscreen"),
                buffers: &[],
                compilation_options: PipelineCompilationOptions::default(),
            },
            fragment: Some(FragmentState {
                module: &shader,
                entry_point: Some("fs_luma_probe"),
                targets: &[Some(ColorTargetState {
                    format: TextureFormat::Rgba8Unorm,
                    blend: None,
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

        let tex = device.create_texture(&TextureDescriptor {
            label: Some("luma_probe_tex"),
            size: Extent3d {
                width: PROBE_W,
                height: PROBE_H,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba8Unorm,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = tex.create_view(&TextureViewDescriptor::default());

        let uniform_buf = device.create_buffer(&BufferDescriptor {
            label: Some("luma_probe_ubuf"),
            size: size_of::<BlurUniforms>() as u64,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let init_u = BlurUniforms {
            texel_size: [1.0 / (PROBE_W as f32), 1.0 / (PROBE_H as f32)],
            offset: 0.0,
            _pad: 0.0,
        };
        queue.write_buffer(&uniform_buf, 0, bytemuck::bytes_of(&init_u));

        let bg = Self::build_bg(device, blur_bgl, sampler, &uniform_buf, scene_base_view);
        let mk_slot = |label: &str| StagingSlot {
            buf: device.create_buffer(&BufferDescriptor {
                label: Some(label),
                size: BUF_SIZE,
                usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            state: ProbeSlotState::Idle,
        };

        Self {
            tex,
            view,
            pipeline,
            uniform_buf,
            bg,
            slots: [mk_slot("luma_probe_staging_0"), mk_slot("luma_probe_staging_1")],
            grid_luma: [0.15; (PROBE_W * PROBE_H) as usize],
            has_valid_grid: false,
            perimeter_colors: None,
            last_capture_at: None,
        }
    }

    fn build_bg(
        device: &Device,
        blur_bgl: &BindGroupLayout,
        sampler: &Sampler,
        uniform_buf: &Buffer,
        scene_base_view: &TextureView,
    ) -> BindGroup {
        device.create_bind_group(&BindGroupDescriptor {
            label: Some("luma_probe_bg"),
            layout: blur_bgl,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureView(scene_base_view),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::Sampler(sampler),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: uniform_buf.as_entire_binding(),
                },
            ],
        })
    }

    pub(super) fn rebuild_bg(
        &mut self,
        device: &Device,
        blur_bgl: &BindGroupLayout,
        sampler: &Sampler,
        scene_base_view: &TextureView,
    ) {
        self.bg = Self::build_bg(device, blur_bgl, sampler, &self.uniform_buf, scene_base_view);
    }

    pub(super) fn clear(&mut self) {
        self.has_valid_grid = false;
        self.perimeter_colors = None;
        self.last_capture_at = None;
    }

    pub(super) fn poll_readback(&mut self, device: &Device) {
        let any_mapping = self
            .slots
            .iter()
            .any(|s| matches!(s.state, ProbeSlotState::Mapping(_)));
        if !any_mapping {
            return;
        }
        let _ = device.poll(PollType::Poll);

        for slot in &mut self.slots {
            let status = match &slot.state {
                ProbeSlotState::Mapping(flag) => flag.load(Ordering::Acquire),
                _ => continue,
            };
            if status == 0 {
                continue;
            }
            if status == 1 {
                if let Ok(data) = slot.buf.slice(..).get_mapped_range() {
                    let mut upper = [0.0_f32; 3];
                    let mut lower = [0.0_f32; 3];
                    let mut u_cnt = 0.0_f32;
                    let mut l_cnt = 0.0_f32;

                    for y in 0..PROBE_H {
                        let row_off = (y * PADDED_BPR) as usize;
                        for x in 0..PROBE_W {
                            let idx = row_off + (x * 4) as usize;
                            let r = data[idx] as f32 / 255.0;
                            let g = data[idx + 1] as f32 / 255.0;
                            let b = data[idx + 2] as f32 / 255.0;
                            let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
                            self.grid_luma[(y * PROBE_W + x) as usize] = luma;

                            let max_c = r.max(g).max(b);
                            let min_c = r.min(g).min(b);
                            let sat_w = 0.35 + (max_c - min_c) * 1.65;
                            if y < PROBE_H / 2 {
                                upper[0] += r * sat_w;
                                upper[1] += g * sat_w;
                                upper[2] += b * sat_w;
                                u_cnt += sat_w;
                            } else {
                                lower[0] += r * sat_w;
                                lower[1] += g * sat_w;
                                lower[2] += b * sat_w;
                                l_cnt += sat_w;
                            }
                        }
                    }
                    drop(data);
                    self.has_valid_grid = true;

                    let norm = |mut c: [f32; 3], denom: f32| -> [f32; 3] {
                        if denom > 0.001 {
                            c[0] /= denom;
                            c[1] /= denom;
                            c[2] /= denom;
                        }
                        c
                    };
                    self.perimeter_colors = Some((norm(upper, u_cnt), norm(lower, l_cnt)));
                }
                slot.buf.unmap();
                slot.state = ProbeSlotState::Idle;
            } else {
                slot.buf.unmap();
                slot.state = ProbeSlotState::Idle;
            }
        }
    }

    pub(super) fn encode_capture_if_due(
        &mut self,
        encoder: &mut CommandEncoder,
        should_capture: bool,
    ) -> Option<usize> {
        if !should_capture {
            return None;
        }
        let now = Instant::now();
        if let Some(last) = self.last_capture_at {
            if now.duration_since(last) < CAPTURE_INTERVAL {
                return None;
            }
        }
        let slot_idx = self
            .slots
            .iter()
            .position(|s| matches!(s.state, ProbeSlotState::Idle))?;

        {
            let mut rpass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("pass1b_luma_probe"),
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: &self.view,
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
            rpass.set_pipeline(&self.pipeline);
            rpass.set_bind_group(0, &self.bg, &[]);
            rpass.draw(0..3, 0..1);
        }

        encoder.copy_texture_to_buffer(
            TexelCopyTextureInfo {
                texture: &self.tex,
                mip_level: 0,
                origin: Origin3d::ZERO,
                aspect: TextureAspect::All,
            },
            TexelCopyBufferInfo {
                buffer: &self.slots[slot_idx].buf,
                layout: TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(PADDED_BPR),
                    rows_per_image: Some(PROBE_H),
                },
            },
            Extent3d {
                width: PROBE_W,
                height: PROBE_H,
                depth_or_array_layers: 1,
            },
        );
        self.slots[slot_idx].state = ProbeSlotState::PendingMap;
        self.last_capture_at = Some(now);
        Some(slot_idx)
    }

    pub(super) fn arm_map_after_submit(&mut self, slot_idx: Option<usize>) {
        let Some(idx) = slot_idx else {
            return;
        };
        if !matches!(self.slots[idx].state, ProbeSlotState::PendingMap) {
            return;
        }
        let flag = Arc::new(AtomicU8::new(0));
        let flag_cb = Arc::clone(&flag);
        self.slots[idx].state = ProbeSlotState::Mapping(flag);
        self.slots[idx]
            .buf
            .slice(..)
            .map_async(MapMode::Read, move |res| {
                flag_cb.store(if res.is_ok() { 1 } else { 2 }, Ordering::Release);
            });
    }

    pub(super) fn sample_luma(&self, rect: Rect, screen_w: f32, screen_h: f32) -> Option<f32> {
        if !self.has_valid_grid || screen_w <= 1.0 || screen_h <= 1.0 {
            return None;
        }
        let u0 = (rect.x / screen_w).clamp(0.0, 1.0) * (PROBE_W as f32);
        let u1 = ((rect.x + rect.w) / screen_w).clamp(0.0, 1.0) * (PROBE_W as f32);
        let v0 = (rect.y / screen_h).clamp(0.0, 1.0) * (PROBE_H as f32);
        let v1 = ((rect.y + rect.h) / screen_h).clamp(0.0, 1.0) * (PROBE_H as f32);

        let x0 = (u0.floor() as u32).min(PROBE_W - 1);
        let x1 = ((u1.ceil() as u32).max(x0 + 1)).min(PROBE_W);
        let y0 = (v0.floor() as u32).min(PROBE_H - 1);
        let y1 = ((v1.ceil() as u32).max(y0 + 1)).min(PROBE_H);

        let mut acc = 0.0_f32;
        let mut count = 0.0_f32;
        for y in y0..y1 {
            for x in x0..x1 {
                acc += self.grid_luma[(y * PROBE_W + x) as usize];
                count += 1.0;
            }
        }
        if count > 0.0 {
            Some(acc / count)
        } else {
            None
        }
    }

    pub(super) fn palette(&self) -> Option<([f32; 3], [f32; 3])> {
        self.perimeter_colors
    }
}
