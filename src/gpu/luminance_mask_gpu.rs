//! Zero-`unsafe` WGSL render pass converting a gradient/image alpha mask to luminance alpha.
//!
//! Upstream gap (`vello_common 0.5.0` / `vello_gpu 0.5.0`): `Scene::push_layer(..., Some(mask), ..)`
//! hits `unimplemented!("mask layers are currently not supported")`, and there is no built-in
//! luminance-to-alpha mask mode. This pass computes WCAG Rec. 709 luminance multiplied by alpha
//! in linear light using public `wgpu` APIs (zero fork, zero `unsafe`) so `Compose::DestIn`
//! applies CSS `mask-mode: luminance`. Remove once `vello_gpu` supports mask layers + modes.

use super::color_filter_gpu::{create_single_tex_bgl, make_scratch_view};

const LUMINANCE_MASK_WGSL: &str = r"
@group(0) @binding(0) var src_tex: texture_2d<f32>;

@vertex fn vs_main(@builtin(vertex_index) idx: u32) -> @builtin(position) vec4<f32> {
    return vec4<f32>(f32(i32(idx & 1u) * 4 - 1), f32(i32(idx >> 1u) * 4 - 1), 0.0, 1.0);
}

fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    return select(pow((c + 0.055) / 1.055, vec3<f32>(2.4)), c / 12.92, c <= vec3<f32>(0.04045));
}

@fragment fn fs_main(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let texel = textureLoad(src_tex, vec2<i32>(i32(pos.x), i32(pos.y)), 0);
    let a = texel.a;
    if (a <= 1e-5) {
        return vec4<f32>(0.0);
    }
    let rgb_lin = srgb_to_linear(clamp(texel.rgb / a, vec3<f32>(0.0), vec3<f32>(1.0)));
    let lum = clamp(dot(rgb_lin, vec3<f32>(0.2126, 0.7152, 0.0722)) * a, 0.0, 1.0);
    return vec4<f32>(lum, lum, lum, lum);
}
";

pub(crate) const MASK_SRC_TEX_ID: vello_gpu::TextureId = vello_gpu::TextureId(u64::MAX - 2);

/// Lazily initialized WGSL pipeline converting rendered mask RGB+A into luminance alpha.
pub(crate) struct LuminanceMaskPass {
    bgl: wgpu::BindGroupLayout,
    pipeline: wgpu::RenderPipeline,
    pub(super) src_view: wgpu::TextureView,
    pub(super) dst_view: wgpu::TextureView,
    width: u16,
    height: u16,
    pub(super) last_used: u64,
}

impl LuminanceMaskPass {
    pub(super) fn new(
        device: &wgpu::Device,
        width: u16,
        height: u16,
        format: wgpu::TextureFormat,
        cache: Option<&wgpu::PipelineCache>,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rsswind-luma-mask-wgsl"),
            source: wgpu::ShaderSource::Wgsl(LUMINANCE_MASK_WGSL.into()),
        });
        let bgl = create_single_tex_bgl(device, "rsswind-luma-mask-bgl");
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("rsswind-luma-mask-layout"),
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("rsswind-luma-mask-pipe"),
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
        let src_view = make_scratch_view(device, "rsswind-luma-mask-src", width, height, format);
        let dst_view = make_scratch_view(device, "rsswind-luma-mask-dst", width, height, format);
        Self {
            bgl,
            pipeline,
            src_view,
            dst_view,
            width,
            height,
            last_used: 0,
        }
    }

    #[cfg(test)]
    pub(super) fn scratch_bytes(&self) -> usize {
        usize::from(self.width) * usize::from(self.height) * 8
    }

    pub(super) fn run(&self, device: &wgpu::Device, enc: &mut wgpu::CommandEncoder) {
        let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("rsswind-luma-mask-bg"),
            layout: &self.bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&self.src_view),
            }],
        });
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("rsswind-luma-mask-pass"),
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
        pass.set_scissor_rect(0, 0, u32::from(self.width), u32::from(self.height));
        pass.draw(0..3, 0..1);
    }
}
