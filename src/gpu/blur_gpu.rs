//! Zero-`unsafe` separable 2-pass linear-light Gaussian blur & drop-shadow tint WGSL shader.
//!
//! Upstream gap (`vello_gpu 0.5.0`): `FilterFunction::Blur` blurs in sRGB space (darkening
//! high-contrast color seams such as red/blue or black/white). This pass converts sRGB -> linear
//! premultiplied RGBA, runs separable H + V Gaussian taps (radius clamped at `64` px to bound GPU
//! cost), optionally tints & shifts for `DropShadowOnly`, and converts back linear -> sRGB using
//! public `wgpu` APIs (zero fork, zero `unsafe`). Remove once `vello_gpu` supports linear blur.

use super::color_filter_gpu::{create_single_tex_and_uniform_bgl, make_scratch_view};

const BLUR_WGSL: &str = r"
struct BlurParams {
    dir_sigma: vec4<f32>,   // dir_x, dir_y, sigma, radius_f
    tint_dxdy: vec4<f32>,   // tint_r, tint_g, tint_b, tint_a
    flags_off: vec4<f32>,   // use_linear_in, use_linear_out, offset_x, offset_y
    clamp_rect: vec4<f32>,  // min_x, min_y, max_x, max_y (inclusive texels)
};
@group(0) @binding(0) var src_tex: texture_2d<f32>;
@group(0) @binding(1) var<uniform> u: BlurParams;

@vertex fn vs_main(@builtin(vertex_index) idx: u32) -> @builtin(position) vec4<f32> {
    return vec4<f32>(f32(i32(idx & 1u) * 4 - 1), f32(i32(idx >> 1u) * 4 - 1), 0.0, 1.0);
}
fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    return select(pow((c + 0.055) / 1.055, vec3<f32>(2.4)), c / 12.92, c <= vec3<f32>(0.04045));
}
fn linear_to_srgb(c: vec3<f32>) -> vec3<f32> {
    let cl = clamp(c, vec3<f32>(0.0), vec3<f32>(1.0));
    return select(1.055 * pow(cl, vec3<f32>(1.0 / 2.4)) - 0.055, cl * 12.92, cl <= vec3<f32>(0.0031308));
}
fn load_premul_lin(coord: vec2<i32>) -> vec4<f32> {
    let lo = vec2<i32>(i32(u.clamp_rect.x), i32(u.clamp_rect.y));
    let hi = vec2<i32>(i32(u.clamp_rect.z), i32(u.clamp_rect.w));
    let c = clamp(coord, lo, hi);
    let t = textureLoad(src_tex, c, 0);
    if (u.flags_off.x > 0.5) { return t; }
    let a = t.a;
    if (a <= 1e-5) { return vec4<f32>(0.0); }
    return vec4<f32>(srgb_to_linear(clamp(t.rgb / a, vec3<f32>(0.0), vec3<f32>(1.0))) * a, a);
}
@fragment fn fs_main(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let base = vec2<i32>(i32(pos.x - u.flags_off.z), i32(pos.y - u.flags_off.w));
    let sigma = max(u.dir_sigma.z, 0.001);
    let rad = i32(u.dir_sigma.w);
    let dir = vec2<i32>(i32(u.dir_sigma.x), i32(u.dir_sigma.y));
    let inv2s2 = -0.5 / (sigma * sigma);
    var acc = vec4<f32>(0.0);
    var wsum = 0.0;
    for (var k = -rad; k <= rad; k = k + 1) {
        let w = exp(f32(k * k) * inv2s2);
        acc = acc + load_premul_lin(base + dir * k) * w;
        wsum = wsum + w;
    }
    let avg = acc / max(wsum, 1e-6);
    if (u.flags_off.y < 0.5) {
        return avg;
    }
    let out_a = clamp(avg.a, 0.0, 1.0);
    if (out_a <= 1e-5) { return vec4<f32>(0.0); }
    if (u.tint_dxdy.a > 0.0) {
        let sa = clamp(out_a * u.tint_dxdy.a, 0.0, 1.0);
        return vec4<f32>(linear_to_srgb(u.tint_dxdy.rgb) * sa, sa);
    }
    return vec4<f32>(linear_to_srgb(avg.rgb / out_a) * out_a, out_a);
}
";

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
}

impl LinearBlurPass {
    pub(super) fn new(
        device: &wgpu::Device,
        width: u16,
        height: u16,
        out_format: wgpu::TextureFormat,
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
        let pipe_inter = build_pipe(device, &layout, &shader, wgpu::TextureFormat::Rgba16Float);
        let pipe_out = build_pipe(device, &layout, &shader, out_format);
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
        }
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
        cache: None,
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
