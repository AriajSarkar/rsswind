//! Zero-`unsafe` WGSL render pass for true 3× horizontal RGB subpixel glyph compositing.
//!
//! Upstream gap (`vello_gpu 0.5.0` / `wgpu 30`): `vello_gpu` does not emit per-channel LCD RGB
//! glyph coverage masks. This pass blends linear-light straight `fg` over a destination snapshot
//! using [`crate::paint::RgbSubpixelMask`] on public `wgpu` APIs (zero fork, zero `unsafe`, no
//! `Features::DUAL_SOURCE_BLENDING` requirement). Remove once `vello_gpu` adds LCD RGB glyphs.

use crate::ir::Color;
use crate::paint::RgbSubpixelMask;

const SUBPIXEL_WGSL: &str = r"
struct SubpixelUniform {
    fg_lin: vec4<f32>,   // linear RGB + alpha
    rect: vec4<f32>,     // ox, oy, mw, mh (mask size)
    inv_a: vec4<f32>,    // inv_xf cols: a, b, c, d
    inv_t: vec4<f32>,    // inv_xf tx, ty, is_transformed, 0
    bg_off: vec4<f32>,   // bg_ox, bg_oy, 0, 0 (copy_tex origin offset)
};

@group(0) @binding(0) var bg_tex: texture_2d<f32>;
@group(0) @binding(1) var mask_tex: texture_2d<f32>;
@group(0) @binding(2) var<uniform> u: SubpixelUniform;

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

@fragment fn fs_main(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let dst_xy = vec2<i32>(i32(pos.x), i32(pos.y));
    let bg_xy = dst_xy - vec2<i32>(i32(u.bg_off.x), i32(u.bg_off.y));
    let bg = textureLoad(bg_tex, bg_xy, 0);
    var mxy = dst_xy - vec2<i32>(i32(u.rect.x), i32(u.rect.y));
    if (u.inv_t.z > 0.5) {
        let lp = vec2<f32>(
            u.inv_a.x * pos.x + u.inv_a.z * pos.y + u.inv_t.x,
            u.inv_a.y * pos.x + u.inv_a.w * pos.y + u.inv_t.y,
        );
        mxy = vec2<i32>(i32(floor(lp.x)), i32(floor(lp.y)));
    }
    if (mxy.x < 0 || mxy.y < 0 || mxy.x >= i32(u.rect.z) || mxy.y >= i32(u.rect.w)) {
        return bg;
    }
    let m = textureLoad(mask_tex, mxy, 0);
    let cov = clamp(m.rgb * u.fg_lin.a, vec3<f32>(0.0), vec3<f32>(1.0));
    let bg_lin = srgb_to_linear(clamp(bg.rgb / max(bg.a, 1e-5), vec3<f32>(0.0), vec3<f32>(1.0)));
    let out_lin = bg_lin * (vec3<f32>(1.0) - cov) + u.fg_lin.rgb * cov;
    let out_a = clamp(bg.a + m.a * u.fg_lin.a * (1.0 - bg.a), 0.0, 1.0);
    return vec4<f32>(linear_to_srgb(out_lin) * out_a, out_a);
}
";

/// Lazily initialized WGSL pipeline compositing `RgbSubpixelMask` over a backdrop snapshot.
pub(crate) struct SubpixelTextPass {
    bgl: wgpu::BindGroupLayout,
    pipeline: wgpu::RenderPipeline,
    uniform_buf: wgpu::Buffer,
    pub(super) last_used: u64,
}

impl SubpixelTextPass {
    pub(super) fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        cache: Option<&wgpu::PipelineCache>,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rsswind-subpixel-wgsl"),
            source: wgpu::ShaderSource::Wgsl(SUBPIXEL_WGSL.into()),
        });
        let bgl = create_subpixel_bgl(device);
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("rsswind-subpixel-layout"),
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("rsswind-subpixel-pipe"),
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
            label: Some("rsswind-subpixel-uniform"),
            size: 80,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            bgl,
            pipeline,
            uniform_buf,
            last_used: 0,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn run(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        enc: &mut wgpu::CommandEncoder,
        bg_view: &wgpu::TextureView,
        dst_view: &wgpu::TextureView,
        mask_view: &wgpu::TextureView,
        mask_size: [u32; 2],
        ox: i32,
        oy: i32,
        fg: Color,
        inv_xf: Option<[f32; 6]>,
        scissor: [u32; 4],
    ) {
        if mask_size[0] == 0 || mask_size[1] == 0 || scissor[2] == 0 || scissor[3] == 0 {
            return;
        }
        queue.write_buffer(
            &self.uniform_buf,
            0,
            &encode_uniform(fg, ox, oy, mask_size, inv_xf, [scissor[0], scissor[1]]),
        );
        let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("rsswind-subpixel-bg"),
            layout: &self.bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(bg_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(mask_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: self.uniform_buf.as_entire_binding(),
                },
            ],
        });
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("rsswind-subpixel-pass"),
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
        pass.set_scissor_rect(scissor[0], scissor[1], scissor[2], scissor[3]);
        pass.draw(0..3, 0..1);
    }
}

fn create_subpixel_bgl(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let tex_entry = |binding| wgpu::BindGroupLayoutEntry {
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
        label: Some("rsswind-subpixel-bgl"),
        entries: &[
            tex_entry(0),
            tex_entry(1),
            wgpu::BindGroupLayoutEntry {
                binding: 2,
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

pub(super) fn upload_mask_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    mask: &RgbSubpixelMask,
) -> (wgpu::Texture, wgpu::TextureView) {
    let size = wgpu::Extent3d {
        width: mask.width,
        height: mask.height,
        depth_or_array_layers: 1,
    };
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("rsswind-subpixel-mask"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &mask.rgba,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(mask.width * 4),
            rows_per_image: Some(mask.height),
        },
        size,
    );
    let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
    (tex, view)
}

fn encode_uniform(
    fg: Color,
    ox: i32,
    oy: i32,
    mask_size: [u32; 2],
    inv_xf: Option<[f32; 6]>,
    bg_off: [u32; 2],
) -> [u8; 80] {
    let (a, b, c, d, tx, ty, flag) = match inv_xf {
        Some(m) => (m[0], m[1], m[2], m[3], m[4], m[5], 1.0),
        None => (1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0),
    };
    #[allow(clippy::cast_precision_loss)]
    let vals: [f32; 20] = [
        fg.r.clamp(0.0, 1.0),
        fg.g.clamp(0.0, 1.0),
        fg.b.clamp(0.0, 1.0),
        fg.a.clamp(0.0, 1.0),
        ox as f32,
        oy as f32,
        mask_size[0] as f32,
        mask_size[1] as f32,
        a,
        b,
        c,
        d,
        tx,
        ty,
        flag,
        0.0,
        bg_off[0] as f32,
        bg_off[1] as f32,
        0.0,
        0.0,
    ];
    let mut out = [0_u8; 80];
    for (i, v) in vals.iter().enumerate() {
        out[i * 4..(i + 1) * 4].copy_from_slice(&v.to_le_bytes());
    }
    out
}
