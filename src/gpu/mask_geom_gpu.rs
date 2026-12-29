//! Zero-`unsafe` WGSL pass implementing CSS `mask-{size,position,repeat,mode,composite}` on GPU.
//!
//! Renders one mask tile (`Linear`/`Radial`/`Conic` gradient or `RoundedRect`) via `vello_gpu`,
//! then tiles, converts `Alpha`/`Luminance`, and applies `MaskComposite` matching `paint::mask`.

use crate::ir::{BgRepeat, BgSize, MaskComposite, MaskMode, Rect};
use crate::paint::resolve_bg_tile_size;

const MASK_GEOM_WGSL: &str = r"
struct MaskUniform {
    box_rect: vec4<f32>, // x, y, w, h
    tile_pos: vec4<f32>, // tw, th, pos_x, pos_y
    modes: vec4<f32>,    // repeat_id, is_luma, invert_comp, 0
};
@group(0) @binding(0) var tile_tex: texture_2d<f32>;
@group(0) @binding(1) var<uniform> u: MaskUniform;

@vertex fn vs_main(@builtin(vertex_index) idx: u32) -> @builtin(position) vec4<f32> {
    return vec4<f32>(f32(i32(idx & 1u) * 4 - 1), f32(i32(idx >> 1u) * 4 - 1), 0.0, 1.0);
}
fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    return select(pow((c + 0.055) / 1.055, vec3<f32>(2.4)), c / 12.92, c <= vec3<f32>(0.04045));
}
fn sample_axis(coord: f32, origin: f32, cont: f32, pos_f: f32, tile: f32, rep: i32, is_x: bool) -> f32 {
    let t = max(tile, 1e-4);
    let offset = (cont - t) * clamp(pos_f, 0.0, 1.0);
    let local = coord - origin;
    let axis_rep = (rep == 0) || (rep == 4) || (rep == 5) || (rep == 2 && is_x) || (rep == 3 && !is_x);
    if (!axis_rep) {
        let uv = (local - offset) / t;
        if (uv < 0.0 || uv > 1.0) { return -1.0; }
        return uv;
    }
    if (rep == 5) {
        let count = max(round(cont / t), 1.0);
        let adj = cont / count;
        let q = (local - offset) / adj;
        return q - floor(q);
    }
    if (rep == 4) {
        let count = max(floor(cont / t), 1.0);
        if (count <= 1.0) {
            let uv = (local - offset) / t;
            if (uv < 0.0 || uv > 1.0) { return -1.0; }
            return uv;
        }
        let stride = t + max((cont - count * t) / (count - 1.0), 0.0);
        let slot = local - floor(local / stride) * stride;
        if (slot > t) { return -1.0; }
        return clamp(slot / t, 0.0, 1.0);
    }
    let q = (local - offset) / t;
    return q - floor(q);
}
@fragment fn fs_main(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let rep = i32(round(u.modes.x));
    let ux = sample_axis(pos.x, u.box_rect.x, u.box_rect.z, u.tile_pos.z, u.tile_pos.x, rep, true);
    let vy = sample_axis(pos.y, u.box_rect.y, u.box_rect.w, u.tile_pos.w, u.tile_pos.y, rep, false);
    var raw = 0.0;
    if (ux >= 0.0 && vy >= 0.0) {
        let tx = clamp(i32(floor(ux * u.tile_pos.x)), 0, max(i32(ceil(u.tile_pos.x)) - 1, 0));
        let ty = clamp(i32(floor(vy * u.tile_pos.y)), 0, max(i32(ceil(u.tile_pos.y)) - 1, 0));
        let t = textureLoad(tile_tex, vec2<i32>(tx, ty), 0);
        if (u.modes.y > 0.5 && t.a > 1e-5) {
            let lin = srgb_to_linear(clamp(t.rgb / t.a, vec3<f32>(0.0), vec3<f32>(1.0)));
            raw = clamp(dot(lin, vec3<f32>(0.2126, 0.7152, 0.0722)) * t.a, 0.0, 1.0);
        } else {
            raw = clamp(t.a, 0.0, 1.0);
        }
    }
    let out_a = select(raw, 1.0 - raw, u.modes.z > 0.5);
    return vec4<f32>(out_a, out_a, out_a, out_a);
}
";

pub(super) struct MaskGeomParams {
    pub(super) mask_rect: Rect,
    pub(super) mask_size: BgSize,
    pub(super) mask_position: [f32; 2],
    pub(super) mask_repeat: BgRepeat,
    pub(super) mask_mode: MaskMode,
    pub(super) mask_composite: MaskComposite,
    pub(super) scale: f32,
}

pub(super) fn mask_geom_is_non_default(
    size: BgSize,
    position: [f32; 2],
    repeat: BgRepeat,
    composite: MaskComposite,
) -> bool {
    !matches!(size, BgSize::Auto)
        || !matches!(repeat, BgRepeat::NoRepeat)
        || !matches!(composite, MaskComposite::Add | MaskComposite::Intersect)
        || (position[0] - 0.5).abs() > 1e-3
        || (position[1] - 0.5).abs() > 1e-3
}

impl MaskGeomParams {
    pub(super) fn is_non_default(&self) -> bool {
        mask_geom_is_non_default(
            self.mask_size,
            self.mask_position,
            self.mask_repeat,
            self.mask_composite,
        )
    }

    pub(super) fn tile_size_px(&self) -> (f32, f32) {
        let (tw, th) =
            resolve_bg_tile_size(self.mask_size, self.mask_rect.width, self.mask_rect.height, None);
        ((tw * self.scale).max(1.0), (th * self.scale).max(1.0))
    }
}

pub(crate) struct MaskGeomPass {
    bgl: wgpu::BindGroupLayout,
    pipeline: wgpu::RenderPipeline,
    uniform_buf: wgpu::Buffer,
    width: u16,
    height: u16,
    pub(super) last_used: u64,
}

impl MaskGeomPass {
    pub(super) fn new(
        device: &wgpu::Device,
        width: u16,
        height: u16,
        format: wgpu::TextureFormat,
        cache: Option<&wgpu::PipelineCache>,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rsswind-mask-geom-wgsl"),
            source: wgpu::ShaderSource::Wgsl(MASK_GEOM_WGSL.into()),
        });
        let bgl = super::color_filter_gpu::create_single_tex_and_uniform_bgl(
            device,
            "rsswind-mask-geom-bgl",
        );
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("rsswind-mask-geom-layout"),
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("rsswind-mask-geom-pipe"),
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
            label: Some("rsswind-mask-geom-u"),
            size: 48,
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

    pub(super) fn run(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        enc: &mut wgpu::CommandEncoder,
        tile_view: &wgpu::TextureView,
        dst_view: &wgpu::TextureView,
        params: &MaskGeomParams,
    ) {
        let (tw, th) = params.tile_size_px();
        let rep_id = match params.mask_repeat {
            BgRepeat::Repeat => 0.0_f32,
            BgRepeat::NoRepeat => 1.0,
            BgRepeat::RepeatX => 2.0,
            BgRepeat::RepeatY => 3.0,
            BgRepeat::Space => 4.0,
            BgRepeat::Round => 5.0,
        };
        let is_luma = if params.mask_mode == MaskMode::Luminance {
            1.0_f32
        } else {
            0.0
        };
        let inv =
            if matches!(params.mask_composite, MaskComposite::Subtract | MaskComposite::Exclude) {
                1.0_f32
            } else {
                0.0
            };
        let vals = [
            params.mask_rect.x * params.scale,
            params.mask_rect.y * params.scale,
            params.mask_rect.width * params.scale,
            params.mask_rect.height * params.scale,
            tw,
            th,
            params.mask_position[0],
            params.mask_position[1],
            rep_id,
            is_luma,
            inv,
            0.0,
        ];
        let mut bytes = [0_u8; 48];
        for (dst, v) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(vals) {
            *dst = v.to_le_bytes();
        }
        queue.write_buffer(&self.uniform_buf, 0, &bytes);
        let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("rsswind-mask-geom-bg"),
            layout: &self.bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(tile_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: self.uniform_buf.as_entire_binding(),
                },
            ],
        });
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("rsswind-mask-geom-pass"),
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
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &bg, &[]);
        pass.set_scissor_rect(0, 0, u32::from(self.width), u32::from(self.height));
        pass.draw(0..3, 0..1);
    }
}
