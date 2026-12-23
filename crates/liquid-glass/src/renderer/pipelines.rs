use super::types::{BlurStepBind, BlurUniforms, CardUniformsPadded};
use super::LiquidRenderer;
use crate::context::OffscreenTargets;
use wgpu::util::DeviceExt;
use wgpu::*;

impl LiquidRenderer {
    pub(super) fn build_blur_chain(
        device: &Device,
        blur_bgl: &BindGroupLayout,
        sampler: &Sampler,
        passthrough_buf: &Buffer,
        targets: &OffscreenTargets,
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

        let mip_views = &targets.scene_mip_views;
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
                    resource: BindingResource::TextureView(targets.scene_base_view()),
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

    pub(super) fn build_glass_bg(
        device: &Device,
        glass_bgl: &BindGroupLayout,
        sampler: &Sampler,
        globals_buf: &Buffer,
        targets: &OffscreenTargets,
    ) -> BindGroup {
        device.create_bind_group(&BindGroupDescriptor {
            label: Some("glass_bg"),
            layout: glass_bgl,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureView(&targets.scene_view),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::Sampler(sampler),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: globals_buf.as_entire_binding(),
                },
            ],
        })
    }

    pub(super) fn build_sweep_bg(
        device: &Device,
        sweep_bgl: &BindGroupLayout,
        sampler: &Sampler,
        sweep_buf: &Buffer,
        targets: &OffscreenTargets,
    ) -> BindGroup {
        device.create_bind_group(&BindGroupDescriptor {
            label: Some("sweep_bg"),
            layout: sweep_bgl,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureView(&targets.sweep_old_view),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::TextureView(&targets.sweep_new_view),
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

    pub(super) fn make_card_bg(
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

    pub(super) fn create_rgba_texture(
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

    pub(super) fn make_fullscreen_pipeline(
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

    pub(super) const fn tex_bgl_entry(binding: u32) -> BindGroupLayoutEntry {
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

    pub(super) const fn sampler_bgl_entry(binding: u32) -> BindGroupLayoutEntry {
        BindGroupLayoutEntry {
            binding,
            visibility: ShaderStages::FRAGMENT,
            ty: BindingType::Sampler(SamplerBindingType::Filtering),
            count: None,
        }
    }

    pub(super) const fn uniform_bgl_entry(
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
