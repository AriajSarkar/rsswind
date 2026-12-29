//! Zero-`unsafe` WGSL render pass implementing CSS Filter Effects 1 color transforms on GPU.
//!
//! Upstream gap (`vello_common 0.5.0` / `vello_gpu 0.5.0`): `Filter::from_function` hits
//! `unimplemented!` for every `FilterFunction` except `Blur` (`Brightness`, `Contrast`,
//! `Grayscale`, `Saturate`, `Invert`, `Sepia`, `HueRotate`). Implemented here strictly on public
//! `wgpu` APIs (zero fork, zero `unsafe`) matching `paint::filter.rs` in linear light.
//! Remove once `vello_gpu` supports color-matrix `FilterFunction` variants natively.

use super::color_filter_wgsl::COLOR_FILTER_WGSL;
use crate::ir::FilterOps;

/// Lazily initialized WGSL color-matrix pipeline and bucket-sized scratch texture.
pub(crate) struct ColorFilterPass {
    bgl: wgpu::BindGroupLayout,
    pipeline: wgpu::RenderPipeline,
    uniform_buf: wgpu::Buffer,
    dst_view: wgpu::TextureView,
    format: wgpu::TextureFormat,
    width: u16,
    height: u16,
    pub(super) last_used: u64,
}

impl ColorFilterPass {
    pub(super) fn new(
        device: &wgpu::Device,
        width: u16,
        height: u16,
        format: wgpu::TextureFormat,
        cache: Option<&wgpu::PipelineCache>,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rsswind-color-filter-wgsl"),
            source: wgpu::ShaderSource::Wgsl(COLOR_FILTER_WGSL.into()),
        });
        let bgl = create_bgl(device);
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("rsswind-color-filter-layout"),
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("rsswind-color-filter-pipe"),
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
            label: Some("rsswind-color-filter-uniform"),
            size: 48,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let dst_view = make_scratch_view(device, "rsswind-color-filter-dst", width, height, format);
        Self {
            bgl,
            pipeline,
            uniform_buf,
            dst_view,
            format,
            width,
            height,
            last_used: 0,
        }
    }

    pub(super) fn ensure_size(&mut self, device: &wgpu::Device, width: u16, height: u16) {
        if width > self.width || height > self.height {
            let (nw, nh) = (width.max(self.width), height.max(self.height));
            self.dst_view =
                make_scratch_view(device, "rsswind-color-filter-dst", nw, nh, self.format);
            self.width = nw;
            self.height = nh;
        }
    }

    #[cfg(test)]
    pub(super) fn scratch_bytes(&self) -> usize {
        usize::from(self.width) * usize::from(self.height) * 4
    }

    pub(super) fn dst_view_ref(&self) -> &wgpu::TextureView {
        &self.dst_view
    }

    pub(super) fn run(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        enc: &mut wgpu::CommandEncoder,
        src_view: &wgpu::TextureView,
        region_size: [u32; 2],
        ops: FilterOps,
    ) {
        queue.write_buffer(&self.uniform_buf, 0, &encode_uniform_bytes(ops));
        let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("rsswind-color-filter-bg"),
            layout: &self.bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(src_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: self.uniform_buf.as_entire_binding(),
                },
            ],
        });
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("rsswind-color-filter-pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &self.dst_view,
                resolve_target: None,
                depth_slice: None,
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
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &bg, &[]);
        pass.set_scissor_rect(
            0,
            0,
            region_size[0].min(u32::from(self.width)),
            region_size[1].min(u32::from(self.height)),
        );
        pass.draw(0..3, 0..1);
    }
}

pub(super) fn create_single_tex_and_uniform_bgl(
    device: &wgpu::Device,
    label: &str,
) -> wgpu::BindGroupLayout {
    let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty,
        count: None,
    };
    let tex = wgpu::BindingType::Texture {
        sample_type: wgpu::TextureSampleType::Float {
            filterable: false,
        },
        view_dimension: wgpu::TextureViewDimension::D2,
        multisampled: false,
    };
    let buf = wgpu::BindingType::Buffer {
        ty: wgpu::BufferBindingType::Uniform,
        has_dynamic_offset: false,
        min_binding_size: None,
    };
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some(label),
        entries: &[entry(0, tex), entry(1, buf)],
    })
}

fn create_bgl(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    create_single_tex_and_uniform_bgl(device, "rsswind-color-filter-bgl")
}

pub(super) fn create_single_tex_bgl(device: &wgpu::Device, label: &str) -> wgpu::BindGroupLayout {
    let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty,
        count: None,
    };
    let tex = wgpu::BindingType::Texture {
        sample_type: wgpu::TextureSampleType::Float {
            filterable: false,
        },
        view_dimension: wgpu::TextureViewDimension::D2,
        multisampled: false,
    };
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some(label),
        entries: &[entry(0, tex)],
    })
}

pub(super) fn make_scratch_view(
    device: &wgpu::Device,
    label: &str,
    width: u16,
    height: u16,
    format: wgpu::TextureFormat,
) -> wgpu::TextureView {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: u32::from(width),
            height: u32::from(height),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    tex.create_view(&wgpu::TextureViewDescriptor::default())
}

fn encode_uniform_bytes(ops: FilterOps) -> [u8; 48] {
    let (hue_sin, hue_cos) = ops.hue_rotate_deg.to_radians().sin_cos();
    let has_hue = if ops.hue_rotate_deg.abs() > 1e-4 {
        1.0
    } else {
        0.0
    };
    let floats = [
        ops.brightness.max(0.0),
        ops.contrast.max(0.0),
        ops.grayscale.clamp(0.0, 1.0),
        ops.saturate.max(0.0),
        ops.invert.clamp(0.0, 1.0),
        ops.sepia.clamp(0.0, 1.0),
        hue_cos,
        hue_sin,
        has_hue,
        ops.opacity.clamp(0.0, 1.0),
        0.0,
        0.0,
    ];
    let mut bytes = [0_u8; 48];
    for (dst, val) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(floats) {
        *dst = val.to_le_bytes();
    }
    bytes
}
