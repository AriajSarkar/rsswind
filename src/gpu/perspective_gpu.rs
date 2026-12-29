//! Zero-`unsafe` WGSL inverse-homography projective warp pass for CSS 3D transforms.
//!
//! Uses `crate::paint::{resolve_homography_3x3, invert_3x3}` so GPU matches CPU projective
//! warping (`perspective`, `rotateX`, `rotateY`, `translateZ`, `matrix3d`) with bilinear sampling.

use vello_gpu::kurbo::Affine;

use crate::ir::{Rect, Transform2D};
use crate::paint::{has_3d_transform, invert_3x3, resolve_homography_3x3};

const PERSPECTIVE_WGSL: &str = r"
struct PerspUniform {
    r0: vec4<f32>,      // inv_h row 0 (a, b, c, opacity)
    r1: vec4<f32>,      // inv_h row 1 (d, e, f, 0)
    r2: vec4<f32>,      // inv_h row 2 (g, h, i, 0)
    clip: vec4<f32>,    // min_x, min_y, max_x, max_y (active when w_flag > 0.5)
    flags: vec4<f32>,   // has_clip, src_w, src_h, 0
};
@group(0) @binding(0) var src_tex: texture_2d<f32>;
@group(0) @binding(1) var<uniform> u: PerspUniform;

@vertex fn vs_main(@builtin(vertex_index) idx: u32) -> @builtin(position) vec4<f32> {
    return vec4<f32>(f32(i32(idx & 1u) * 4 - 1), f32(i32(idx >> 1u) * 4 - 1), 0.0, 1.0);
}
fn load_tex(cx: i32, cy: i32, w: i32, h: i32) -> vec4<f32> {
    if (cx < 0 || cy < 0 || cx >= w || cy >= h) { return vec4<f32>(0.0); }
    return textureLoad(src_tex, vec2<i32>(cx, cy), 0);
}
fn sample_bilinear(p: vec2<f32>) -> vec4<f32> {
    let w = i32(u.flags.y);
    let h = i32(u.flags.z);
    if (p.x < -0.5 || p.y < -0.5 || p.x >= f32(w) - 0.5 || p.y >= f32(h) - 0.5) {
        return vec4<f32>(0.0);
    }
    let x0 = i32(floor(p.x));
    let y0 = i32(floor(p.y));
    let fx = p.x - f32(x0);
    let fy = p.y - f32(y0);
    let top = mix(load_tex(x0, y0, w, h), load_tex(x0 + 1, y0, w, h), fx);
    let bot = mix(load_tex(x0, y0 + 1, w, h), load_tex(x0 + 1, y0 + 1, w, h), fx);
    return mix(top, bot, fy);
}
@fragment fn fs_main(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    if (u.flags.x > 0.5 && (pos.x < u.clip.x || pos.y < u.clip.y || pos.x > u.clip.z || pos.y > u.clip.w)) {
        return vec4<f32>(0.0);
    }
    let den = u.r2.x * pos.x + u.r2.y * pos.y + u.r2.z;
    if (abs(den) <= 1e-6) { return vec4<f32>(0.0); }
    let sx = (u.r0.x * pos.x + u.r0.y * pos.y + u.r0.z) / den;
    let sy = (u.r1.x * pos.x + u.r1.y * pos.y + u.r1.z) / den;
    return sample_bilinear(vec2<f32>(sx - 0.5, sy - 0.5)) * u.r0.w;
}
";

pub(super) fn needs_perspective_warp(t: Transform2D) -> bool {
    has_3d_transform(t)
        && (t.matrix3d.is_some()
            || (t.perspective_px.is_finite()
                && t.perspective_px > 1.0
                && (t.rotate_x_deg.abs() > 1e-4 || t.rotate_y_deg.abs() > 1e-4)))
}

pub(crate) struct PerspectivePass {
    bgl: wgpu::BindGroupLayout,
    pipeline: wgpu::RenderPipeline,
    uniform_buf: wgpu::Buffer,
    width: u16,
    height: u16,
    pub(super) last_used: u64,
}

impl PerspectivePass {
    pub(super) fn new(
        device: &wgpu::Device,
        width: u16,
        height: u16,
        format: wgpu::TextureFormat,
        cache: Option<&wgpu::PipelineCache>,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rsswind-perspective-wgsl"),
            source: wgpu::ShaderSource::Wgsl(PERSPECTIVE_WGSL.into()),
        });
        let bgl = super::color_filter_gpu::create_single_tex_and_uniform_bgl(
            device,
            "rsswind-perspective-bgl",
        );
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("rsswind-perspective-layout"),
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("rsswind-perspective-pipe"),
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
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache,
        });
        let uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("rsswind-perspective-u"),
            size: 80,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            bgl,
            pipeline,
            uniform_buf,
            width,
            height,
            last_used: 0,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn run(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        enc: &mut wgpu::CommandEncoder,
        src_view: &wgpu::TextureView,
        dst_view: &wgpu::TextureView,
        transform: Transform2D,
        origin_rect: Rect,
        parent_xf: Affine,
        opacity: f32,
        clip_rect: Option<Rect>,
    ) -> bool {
        let Some(inv_h) = compute_inv_homography(transform, origin_rect, parent_xf) else {
            return false;
        };
        let bytes =
            encode_persp_uniform(inv_h, opacity, clip_rect, parent_xf, self.width, self.height);
        queue.write_buffer(&self.uniform_buf, 0, &bytes);
        let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("rsswind-perspective-bg"),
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
            label: Some("rsswind-perspective-pass"),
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
        pass.set_scissor_rect(0, 0, u32::from(self.width), u32::from(self.height));
        pass.draw(0..3, 0..1);
        true
    }
}

fn compute_inv_homography(t: Transform2D, rect: Rect, parent_xf: Affine) -> Option<[f32; 9]> {
    let c = parent_xf.as_coeffs();
    #[allow(clippy::cast_possible_truncation)]
    let p_h = [
        c[0] as f32,
        c[2] as f32,
        c[4] as f32,
        c[1] as f32,
        c[3] as f32,
        c[5] as f32,
        0.0,
        0.0,
        1.0,
    ];
    let p_inv = invert_3x3(p_h)?;
    let local_h = resolve_homography_3x3(t, rect);
    let combined = mul_3x3(p_h, mul_3x3(local_h, p_inv));
    invert_3x3(combined)
}

fn mul_3x3(a: [f32; 9], b: [f32; 9]) -> [f32; 9] {
    let mut o = [0.0_f32; 9];
    for r in 0..3 {
        for c in 0..3 {
            o[r * 3 + c] = a[r * 3] * b[c] + a[r * 3 + 1] * b[3 + c] + a[r * 3 + 2] * b[6 + c];
        }
    }
    o
}

fn encode_persp_uniform(
    h: [f32; 9],
    opacity: f32,
    clip: Option<Rect>,
    parent_xf: Affine,
    width: u16,
    height: u16,
) -> [u8; 80] {
    let (has_clip, cx0, cy0, cx1, cy1) = if let Some(cr) = clip {
        let p0 = parent_xf * vello_gpu::kurbo::Point::new(f64::from(cr.x), f64::from(cr.y));
        let p1 = parent_xf
            * vello_gpu::kurbo::Point::new(f64::from(cr.x + cr.width), f64::from(cr.y + cr.height));
        #[allow(clippy::cast_possible_truncation)]
        (
            1.0_f32,
            p0.x.min(p1.x) as f32,
            p0.y.min(p1.y) as f32,
            p0.x.max(p1.x) as f32,
            p0.y.max(p1.y) as f32,
        )
    } else {
        (0.0, 0.0, 0.0, f32::from(width), f32::from(height))
    };
    let vals = [
        h[0],
        h[1],
        h[2],
        opacity.clamp(0.0, 1.0),
        h[3],
        h[4],
        h[5],
        0.0,
        h[6],
        h[7],
        h[8],
        0.0,
        cx0,
        cy0,
        cx1,
        cy1,
        has_clip,
        f32::from(width),
        f32::from(height),
        0.0,
    ];
    let mut out = [0_u8; 80];
    for (dst, v) in out.as_chunks_mut::<4>().0.iter_mut().zip(vals) {
        *dst = v.to_le_bytes();
    }
    out
}
