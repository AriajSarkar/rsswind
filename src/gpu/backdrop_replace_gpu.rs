//! Zero-`unsafe` WGSL masked-replacement composite pass for GPU `BackdropBlur`.
//!
//! Upstream gap (`vello_gpu 0.5.0`): the root render pass always uses
//! `BlendState::PREMULTIPLIED_ALPHA_BLENDING` (`SrcOver`), so `Compose::Copy` inside a scene layer
//! only composites against the scene's transparent root and cannot replace destination alpha on
//! `target_view` (breaking `backdrop-filter: opacity(< 1)` and translucent backdrop blurs).
//! This pass renders the clipped/transformed coverage mask with `vello_gpu` into a lazily
//! allocated texture and writes `mix(orig, filt, cov)` with `blend: None`.

use vello_gpu::color::{AlphaColor, Srgb};
use vello_gpu::kurbo::Affine;
use vello_gpu::{ClearSettings, RenderOptions, RenderTarget, Scene, TargetInit, TextureBindings};

use super::color_filter_gpu::make_scratch_view;
use super::display_list_gpu_helpers::{rounded_path, to_kurbo_rect};
use super::renderer::GpuRenderer;
use super::rt_pool::gpu_err;
use crate::error::Result;
use crate::ir::{CornerRadii, Rect};

const BACKDROP_REPLACE_WGSL: &str = r"
struct Offset { v: vec4<i32> };
@group(0) @binding(0) var orig_tex: texture_2d<f32>;
@group(0) @binding(1) var filt_tex: texture_2d<f32>;
@group(0) @binding(2) var mask_tex: texture_2d<f32>;
@group(0) @binding(3) var<uniform> u: Offset;
@vertex fn vs_main(@builtin(vertex_index) idx: u32) -> @builtin(position) vec4<f32> {
    return vec4<f32>(f32(i32(idx & 1u) * 4 - 1), f32(i32(idx >> 1u) * 4 - 1), 0.0, 1.0);
}
@fragment fn fs_main(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let xy = vec2<i32>(i32(pos.x), i32(pos.y));
    let local = xy - u.v.xy;
    let orig = textureLoad(orig_tex, local, 0);
    let cov = textureLoad(mask_tex, xy, 0).a;
    if (cov <= 1e-5) { return orig; }
    let filt = textureLoad(filt_tex, local, 0);
    if (cov >= 0.999) { return filt; }
    return mix(orig, filt, cov);
}
";

/// Lazily initialized WGSL pipeline replacing a masked backdrop region without `SrcOver` blending.
pub(crate) struct BackdropReplacePass {
    bgl: wgpu::BindGroupLayout,
    pipeline: wgpu::RenderPipeline,
    uniform_buf: wgpu::Buffer,
    pub(super) mask_view: wgpu::TextureView,
    width: u16,
    height: u16,
    pub(super) last_used: u64,
}

impl BackdropReplacePass {
    pub(super) fn new(
        device: &wgpu::Device,
        width: u16,
        height: u16,
        format: wgpu::TextureFormat,
        cache: Option<&wgpu::PipelineCache>,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rsswind-bd-replace-wgsl"),
            source: wgpu::ShaderSource::Wgsl(BACKDROP_REPLACE_WGSL.into()),
        });
        let bgl = create_replace_bgl(device);
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("rsswind-bd-replace-layout"),
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("rsswind-bd-replace-pipe"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache,
        });
        let uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("rsswind-bd-replace-u"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mask_view = make_scratch_view(device, "rsswind-bd-replace-mask", width, height, format);
        Self {
            bgl,
            pipeline,
            uniform_buf,
            mask_view,
            width,
            height,
            last_used: 0,
        }
    }

    #[cfg(test)]
    pub(super) fn scratch_bytes(&self) -> usize {
        usize::from(self.width) * usize::from(self.height) * 4
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn run(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        enc: &mut wgpu::CommandEncoder,
        orig_view: &wgpu::TextureView,
        filt_view: &wgpu::TextureView,
        dst_view: &wgpu::TextureView,
        [sx0, sy0, sw, sh]: [u32; 4],
    ) {
        let mut bytes = [0_u8; 16];
        bytes[0..4].copy_from_slice(&sx0.cast_signed().to_le_bytes());
        bytes[4..8].copy_from_slice(&sy0.cast_signed().to_le_bytes());
        queue.write_buffer(&self.uniform_buf, 0, &bytes);
        let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("rsswind-bd-replace-bg"),
            layout: &self.bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(orig_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(filt_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&self.mask_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: self.uniform_buf.as_entire_binding(),
                },
            ],
        });
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("rsswind-bd-replace-pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: dst_view,
                resolve_target: None,
                depth_slice: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &bg, &[]);
        pass.set_scissor_rect(
            sx0.min(u32::from(self.width)),
            sy0.min(u32::from(self.height)),
            sw.min(u32::from(self.width).saturating_sub(sx0)),
            sh.min(u32::from(self.height).saturating_sub(sy0)),
        );
        pass.draw(0..3, 0..1);
    }
}

#[derive(Clone, Copy)]
pub(super) struct BackdropMaskSpec {
    pub(super) width: u16,
    pub(super) height: u16,
    pub(super) rect: Rect,
    pub(super) radii: CornerRadii,
    pub(super) clip: Option<Rect>,
    pub(super) current_xf: Affine,
}

pub(super) fn render_backdrop_mask(
    gpu: &mut GpuRenderer,
    enc: &mut wgpu::CommandEncoder,
    mask_view: &wgpu::TextureView,
    spec: BackdropMaskSpec,
) -> Result<()> {
    let mut scene = Scene::new(spec.width, spec.height);
    scene.set_transform(spec.current_xf);
    if let Some(cr) = spec.clip {
        scene.push_clip_rect(&to_kurbo_rect(cr));
    }
    scene.set_paint(AlphaColor::<Srgb>::WHITE);
    scene.fill_path(&rounded_path(spec.rect, spec.radii));
    if spec.clip.is_some() {
        scene.pop_clip();
    }
    let mut opts = RenderOptions::default();
    opts.target_init = TargetInit::Clear(ClearSettings::Viewport {
        color: AlphaColor::from_rgba8(0, 0, 0, 0),
    });
    gpu.renderer
        .render(
            &scene,
            &mut gpu.resources,
            enc,
            RenderTarget {
                view: mask_view,
                depth_view: None,
            },
            &TextureBindings::new(),
            opts,
        )
        .map_err(|e| gpu_err(&format!("backdrop mask render failed: {e}")))
}

fn create_replace_bgl(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let tex = |binding| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float {
                filterable: false,
            },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    };
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("rsswind-bd-replace-bgl"),
        entries: &[
            tex(0),
            tex(1),
            tex(2),
            wgpu::BindGroupLayoutEntry {
                binding: 3,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
        ],
    })
}
