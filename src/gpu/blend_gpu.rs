//! Zero-`unsafe` WGSL non-separable W3C Compositing L2 blend pass (`Hue`, `Saturation`, `Color`,
//! `Luminosity`, `PlusDarker`, `PlusLighter`) over a destination backdrop snapshot.
//!
//! Ensures exact parity with `src/paint/blend.rs` in linear light regardless of backend blending
//! support on `vello_gpu 0.5.0` / `wgpu 30`.

const BLEND_WGSL: &str = r"
struct BlendParams {
    mode_op: vec4<f32>, // mode_id (0..5), opacity, 0, 0
};
@group(0) @binding(0) var dst_tex: texture_2d<f32>;
@group(0) @binding(1) var src_tex: texture_2d<f32>;
@group(0) @binding(2) var<uniform> u: BlendParams;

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
fn lum(c: vec3<f32>) -> f32 { return dot(c, vec3<f32>(0.3, 0.59, 0.11)); }
fn sat(c: vec3<f32>) -> f32 { return max(c.r, max(c.g, c.b)) - min(c.r, min(c.g, c.b)); }
fn clip_color(c_in: vec3<f32>) -> vec3<f32> {
    var c = c_in;
    let l = lum(c);
    let n = min(c.r, min(c.g, c.b));
    let x = max(c.r, max(c.g, c.b));
    if (n < 0.0) { c = l + (((c - l) * l) / max(l - n, 1e-6)); }
    if (x > 1.0) { c = l + (((c - l) * (1.0 - l)) / max(x - l, 1e-6)); }
    return clamp(c, vec3<f32>(0.0), vec3<f32>(1.0));
}
fn set_lum(c: vec3<f32>, l: f32) -> vec3<f32> { return clip_color(c + vec3<f32>(l - lum(c))); }
fn set_sat(c_in: vec3<f32>, s: f32) -> vec3<f32> {
    var c = c_in;
    var lo = 0; var mid = 1; var hi = 2;
    var v = array<f32, 3>(c.r, c.g, c.b);
    if (v[lo] > v[mid]) { let t = lo; lo = mid; mid = t; }
    if (v[mid] > v[hi]) { let t = mid; mid = hi; hi = t; }
    if (v[lo] > v[mid]) { let t = lo; lo = mid; mid = t; }
    if (v[hi] > v[lo]) {
        v[mid] = ((v[mid] - v[lo]) * s) / (v[hi] - v[lo]);
        v[hi] = s;
    } else {
        v[mid] = 0.0; v[hi] = 0.0;
    }
    v[lo] = 0.0;
    return vec3<f32>(v[0], v[1], v[2]);
}
@fragment fn fs_main(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let xy = vec2<i32>(i32(pos.x), i32(pos.y));
    let dst = textureLoad(dst_tex, xy, 0);
    let src_raw = textureLoad(src_tex, xy, 0);
    let sa = clamp(src_raw.a * u.mode_op.y, 0.0, 1.0);
    let da = clamp(dst.a, 0.0, 1.0);
    if (sa <= 1e-5) { return dst; }
    let s_rgb = select(vec3<f32>(0.0), srgb_to_linear(clamp(src_raw.rgb / max(src_raw.a, 1e-5), vec3<f32>(0.0), vec3<f32>(1.0))), src_raw.a > 1e-5);
    let d_rgb = select(vec3<f32>(0.0), srgb_to_linear(clamp(dst.rgb / max(dst.a, 1e-5), vec3<f32>(0.0), vec3<f32>(1.0))), da > 1e-5);
    let m = i32(round(u.mode_op.x));
    if (m == 4) { // PlusDarker
        let out_a = clamp(sa + da, 0.0, 1.0);
        let out_l = clamp(s_rgb * sa + d_rgb * da - vec3<f32>(1.0 - out_a), vec3<f32>(0.0), vec3<f32>(1.0));
        if (out_a <= 1e-5) { return vec4<f32>(0.0); }
        return vec4<f32>(linear_to_srgb(clamp(out_l / out_a, vec3<f32>(0.0), vec3<f32>(1.0))) * out_a, out_a);
    }
    if (m == 5) { // PlusLighter
        let out_a = clamp(sa + da, 0.0, 1.0);
        let out_l = clamp(s_rgb * sa + d_rgb * da, vec3<f32>(0.0), vec3<f32>(1.0));
        if (out_a <= 1e-5) { return vec4<f32>(0.0); }
        return vec4<f32>(linear_to_srgb(clamp(out_l / out_a, vec3<f32>(0.0), vec3<f32>(1.0))) * out_a, out_a);
    }
    var b = s_rgb;
    if (m == 0) { b = set_lum(set_sat(s_rgb, sat(d_rgb)), lum(d_rgb)); }
    else if (m == 1) { b = set_lum(set_sat(d_rgb, sat(s_rgb)), lum(d_rgb)); }
    else if (m == 2) { b = set_lum(s_rgb, lum(d_rgb)); }
    else if (m == 3) { b = set_lum(d_rgb, lum(s_rgb)); }
    let out_a = clamp(sa + da * (1.0 - sa), 0.0, 1.0);
    if (out_a <= 1e-5) { return vec4<f32>(0.0); }
    let out_pre = s_rgb * sa * (1.0 - da) + d_rgb * da * (1.0 - sa) + b * sa * da;
    return vec4<f32>(linear_to_srgb(clamp(out_pre / out_a, vec3<f32>(0.0), vec3<f32>(1.0))) * out_a, out_a);
}
";

pub(crate) struct BlendPass {
    bgl: wgpu::BindGroupLayout,
    pipeline: wgpu::RenderPipeline,
    uniform_buf: wgpu::Buffer,
    width: u16,
    height: u16,
    pub(super) last_used: u64,
}

impl BlendPass {
    pub(super) fn new(
        device: &wgpu::Device,
        width: u16,
        height: u16,
        format: wgpu::TextureFormat,
        cache: Option<&wgpu::PipelineCache>,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rsswind-blend-wgsl"),
            source: wgpu::ShaderSource::Wgsl(BLEND_WGSL.into()),
        });
        let bgl = create_blend_bgl(device);
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("rsswind-blend-layout"),
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("rsswind-blend-pipe"),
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
            label: Some("rsswind-blend-u"),
            size: 16,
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
        dst_snap: &wgpu::TextureView,
        src_view: &wgpu::TextureView,
        out_view: &wgpu::TextureView,
        mode: crate::ir::BlendMode,
        opacity: f32,
    ) {
        let mode_id = match mode {
            crate::ir::BlendMode::Hue => 0.0_f32,
            crate::ir::BlendMode::Saturation => 1.0,
            crate::ir::BlendMode::Color => 2.0,
            crate::ir::BlendMode::Luminosity => 3.0,
            crate::ir::BlendMode::PlusDarker => 4.0,
            crate::ir::BlendMode::PlusLighter => 5.0,
            _ => return,
        };
        let mut bytes = [0_u8; 16];
        bytes[0..4].copy_from_slice(&mode_id.to_le_bytes());
        bytes[4..8].copy_from_slice(&opacity.clamp(0.0, 1.0).to_le_bytes());
        queue.write_buffer(&self.uniform_buf, 0, &bytes);
        let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("rsswind-blend-bg"),
            layout: &self.bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(dst_snap),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(src_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: self.uniform_buf.as_entire_binding(),
                },
            ],
        });
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("rsswind-blend-pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: out_view,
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
    }
}

fn create_blend_bgl(device: &wgpu::Device) -> wgpu::BindGroupLayout {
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
        label: Some("rsswind-blend-bgl"),
        entries: &[
            tex(0),
            tex(1),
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
