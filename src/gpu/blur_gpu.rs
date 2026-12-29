//! Zero-`unsafe` separable 2-pass linear-light Gaussian blur & drop-shadow tint WGSL shader.
//!
//! Upstream gap (`vello_gpu 0.5.0`): `FilterFunction::Blur` blurs in sRGB space (darkening
//! high-contrast color seams such as red/blue or black/white). This pass converts sRGB -> linear
//! premultiplied RGBA, runs separable H + V Gaussian taps (radius clamped at `64` px to bound GPU
//! cost), optionally tints & shifts for `DropShadowOnly`, and converts back linear -> sRGB using
//! public `wgpu` APIs (zero fork, zero `unsafe`). Remove once `vello_gpu` supports linear blur.

use super::blur_wgsl::BLUR_WGSL;
use super::color_filter_gpu::{create_single_tex_and_uniform_bgl, make_scratch_view};

/// Lazily initialized separable linear-light Gaussian blur pipeline (`Rgba16Float` intermediate
/// preserves full linear-light precision between H and V passes with zero 8-bit banding).
pub(crate) struct LinearBlurPass {
    bgl: wgpu::BindGroupLayout,
    pipe_inter: wgpu::RenderPipeline,
    pipe_out: wgpu::RenderPipeline,
    uniform_h: wgpu::Buffer,
    uniform_v: wgpu::Buffer,
    mid_view: wgpu::TextureView,
    pub(super) out_view: wgpu::TextureView,
    out_format: wgpu::TextureFormat,
    width: u16,
    height: u16,
    pub(super) last_used: u64,
}

impl LinearBlurPass {
    pub(super) fn new(
        device: &wgpu::Device,
        width: u16,
        height: u16,
        out_format: wgpu::TextureFormat,
        cache: Option<&wgpu::PipelineCache>,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rsswind-linear-blur-wgsl"),
            source: wgpu::ShaderSource::Wgsl(BLUR_WGSL.into()),
        });
        let bgl = create_single_tex_and_uniform_bgl(device, "rsswind-linear-blur-bgl");
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("rsswind-linear-blur-layout"),
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });
        let pipe_inter =
            build_pipe(device, &layout, &shader, wgpu::TextureFormat::Rgba16Float, cache);
        let pipe_out = build_pipe(device, &layout, &shader, out_format, cache);
        let mk_ubuf = |label| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: 64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let f_mid = wgpu::TextureFormat::Rgba16Float;
        let mid_view = make_scratch_view(device, "rsswind-linear-blur-mid", width, height, f_mid);
        let out_view =
            make_scratch_view(device, "rsswind-linear-blur-out", width, height, out_format);
        Self {
            bgl,
            pipe_inter,
            pipe_out,
            uniform_h: mk_ubuf("rsswind-linear-blur-uh"),
            uniform_v: mk_ubuf("rsswind-linear-blur-uv"),
            mid_view,
            out_view,
            out_format,
            width,
            height,
            last_used: 0,
        }
    }

    pub(super) fn ensure_size(&mut self, device: &wgpu::Device, width: u16, height: u16) {
        if width > self.width || height > self.height {
            let (nw, nh) = (width.max(self.width), height.max(self.height));
            self.rebuild_views(device, nw, nh);
        }
    }

    #[cfg(test)]
    pub(super) fn scratch_bytes(&self) -> usize {
        usize::from(self.width) * usize::from(self.height) * 12
    }

    fn rebuild_views(&mut self, device: &wgpu::Device, width: u16, height: u16) {
        let f_mid = wgpu::TextureFormat::Rgba16Float;
        self.mid_view = make_scratch_view(device, "rsswind-linear-blur-mid", width, height, f_mid);
        self.out_view =
            make_scratch_view(device, "rsswind-linear-blur-out", width, height, self.out_format);
        self.width = width;
        self.height = height;
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn run_blur(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        enc: &mut wgpu::CommandEncoder,
        src_view: &wgpu::TextureView,
        dst_view: &wgpu::TextureView,
        sigma: f32,
        clamp_box: [u32; 4],
        scissor: [u32; 4],
        tint: Option<[f32; 4]>,
        offset: [f32; 2],
    ) {
        let r = calc_radius(sigma);
        let h_bytes = encode_params(1.0, 0.0, sigma, r, [0.0; 4], [0.0; 4], clamp_box);
        let v_bytes = encode_params(
            0.0,
            1.0,
            sigma,
            r,
            tint.unwrap_or([0.0; 4]),
            [1.0, 1.0, offset[0], offset[1]],
            clamp_box,
        );
        queue.write_buffer(&self.uniform_h, 0, &h_bytes);
        queue.write_buffer(&self.uniform_v, 0, &v_bytes);
        draw_blur_stage(
            device,
            enc,
            &self.bgl,
            &self.pipe_inter,
            src_view,
            &self.uniform_h,
            &self.mid_view,
            scissor,
        );
        draw_blur_stage(
            device,
            enc,
            &self.bgl,
            &self.pipe_out,
            &self.mid_view,
            &self.uniform_v,
            dst_view,
            scissor,
        );
    }
}

fn calc_radius(sigma: f32) -> i32 {
    if sigma <= 0.05 {
        return 0;
    }
    #[allow(clippy::cast_possible_truncation)]
    {
        (sigma * 3.0).ceil().clamp(1.0, 64.0) as i32
    }
}

fn build_pipe(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    format: wgpu::TextureFormat,
    cache: Option<&wgpu::PipelineCache>,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("rsswind-linear-blur-pipe"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[],
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: shader,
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
    })
}

#[allow(clippy::too_many_arguments)]
fn draw_blur_stage(
    device: &wgpu::Device,
    enc: &mut wgpu::CommandEncoder,
    bgl: &wgpu::BindGroupLayout,
    pipeline: &wgpu::RenderPipeline,
    src_view: &wgpu::TextureView,
    uniform: &wgpu::Buffer,
    dst_view: &wgpu::TextureView,
    scissor: [u32; 4],
) {
    let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("rsswind-linear-blur-bg"),
        layout: bgl,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(src_view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: uniform.as_entire_binding(),
            },
        ],
    });
    let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("rsswind-linear-blur-pass"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: dst_view,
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
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, &bg, &[]);
    pass.set_scissor_rect(scissor[0], scissor[1], scissor[2], scissor[3]);
    pass.draw(0..3, 0..1);
}

#[allow(clippy::too_many_arguments)]
fn encode_params(
    dx: f32,
    dy: f32,
    sigma: f32,
    radius: i32,
    tint: [f32; 4],
    meta: [f32; 4],
    clamp_box: [u32; 4],
) -> [u8; 64] {
    #[allow(clippy::cast_precision_loss)]
    let vals = [
        dx,
        dy,
        sigma,
        radius as f32,
        tint[0],
        tint[1],
        tint[2],
        tint[3],
        meta[0],
        meta[1],
        meta[2],
        meta[3],
        clamp_box[0] as f32,
        clamp_box[1] as f32,
        clamp_box[2].saturating_sub(1) as f32,
        clamp_box[3].saturating_sub(1) as f32,
    ];
    let mut out = [0_u8; 64];
    for (dst, v) in out.as_chunks_mut::<4>().0.iter_mut().zip(vals) {
        *dst = v.to_le_bytes();
    }
    out
}
