//! Lazily allocated scratch textures and single-pass blur helpers for GPU `BackdropBlur`.

use vello_gpu::filter_effects::{Filter, FilterFunction};
use vello_gpu::kurbo::Affine;
use vello_gpu::peniko::{BlendMode, Compose, ImageQuality, ImageSampler, Mix};
use vello_gpu::{
    ClearSettings, Image, ImageSource, RectU16, RenderOptions, RenderTarget, Scene, TargetInit,
    TextureBindings, TextureId, TextureRegion,
};

use super::display_list_gpu_helpers::{rounded_path, to_kurbo_rect};
use super::renderer::GpuRenderer;
use crate::error::{Result, RsswindError};
use crate::ir::{Color, CornerRadii, Rect};

pub(super) const BACKDROP_TEXTURE_ID: TextureId = TextureId(u64::MAX - 1);

/// Lazily allocated offscreen textures reused across frames containing `BackdropBlur`.
pub(crate) struct BackdropScratch {
    pub(super) width: u16,
    pub(super) height: u16,
    pub(super) inter_tex: wgpu::Texture,
    pub(super) inter_view: wgpu::TextureView,
    pub(super) copy_tex: wgpu::Texture,
    pub(super) copy_bindings: TextureBindings,
    pub(super) blit_bindings: TextureBindings,
}

impl BackdropScratch {
    pub(super) fn new(device: &wgpu::Device, width: u16, height: u16) -> Self {
        let size = wgpu::Extent3d {
            width: u32::from(width),
            height: u32::from(height),
            depth_or_array_layers: 1,
        };
        let mk = |label, usage| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage,
                view_formats: &[],
            })
        };
        let u = wgpu::TextureUsages::TEXTURE_BINDING;
        let inter_tex = mk(
            "rsswind-bd-inter",
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC | u,
        );
        let copy_tex = mk("rsswind-bd-copy", wgpu::TextureUsages::COPY_DST | u);
        let inter_view = inter_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let copy_view = copy_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let (mut copy_bindings, mut blit_bindings) =
            (TextureBindings::new(), TextureBindings::new());
        copy_bindings.insert(BACKDROP_TEXTURE_ID, copy_view);
        blit_bindings.insert(BACKDROP_TEXTURE_ID, inter_view.clone());
        Self {
            width,
            height,
            inter_tex,
            inter_view,
            copy_tex,
            copy_bindings,
            blit_bindings,
        }
    }
}

pub(super) fn flush_chunk(
    gpu: &mut GpuRenderer,
    scene: &Scene,
    clear: Color,
    is_first: bool,
) -> Result<()> {
    let mut enc = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("rsswind-backdrop-chunk"),
    });
    let init = if is_first {
        let [r, g, b, a] = clear.to_rgba8_straight();
        TargetInit::Clear(ClearSettings::Viewport {
            color: vello_gpu::color::AlphaColor::from_rgba8(r, g, b, a),
        })
    } else {
        TargetInit::SrcOver
    };
    let view = &gpu
        .backdrop
        .as_ref()
        .ok_or_else(|| gpu_err("backdrop scratch missing"))?
        .inter_view;
    let mut opts = RenderOptions::default();
    opts.target_init = init;
    gpu.renderer
        .render(
            scene,
            &mut gpu.resources,
            &mut enc,
            RenderTarget {
                view,
                depth_view: None,
            },
            &gpu.cached_bindings,
            opts,
        )
        .map_err(|e| gpu_err(&format!("backdrop chunk failed: {e}")))?;
    gpu.queue.submit([enc.finish()]);
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn apply_blur_pass(
    gpu: &mut GpuRenderer,
    width: u16,
    height: u16,
    scale: f32,
    rect: Rect,
    radii: CornerRadii,
    blur_radius: f32,
    clip: Option<Rect>,
) -> Result<()> {
    let sigma = blur_radius.max(0.0) * 0.5;
    if sigma <= 0.05 || rect.width <= 0.0 || rect.height <= 0.0 {
        return Ok(());
    }
    let (w, h) = (u32::from(width), u32::from(height));
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let (dx0, dy0, dx1, dy1, pad) = (
        (rect.x * scale).floor().max(0.0) as u32,
        (rect.y * scale).floor().max(0.0) as u32,
        ((rect.x + rect.width) * scale).ceil().clamp(0.0, f32::from(width)) as u32,
        ((rect.y + rect.height) * scale).ceil().clamp(0.0, f32::from(height)) as u32,
        (sigma * scale * 3.0).ceil().clamp(1.0, 48.0) as u32,
    );
    let (sx0, sy0) = (dx0.saturating_sub(pad).min(w), dy0.saturating_sub(pad).min(h));
    let (sx1, sy1) = (dx1.saturating_add(pad).min(w), dy1.saturating_add(pad).min(h));
    let (sw, sh) = (sx1.saturating_sub(sx0), sy1.saturating_sub(sy0));
    let Some(scratch) = gpu.backdrop.as_ref().filter(|_| sw > 0 && sh > 0) else {
        return Ok(());
    };
    let mut enc = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("rsswind-backdrop-copy"),
    });
    let aspect = wgpu::TextureAspect::All;
    enc.copy_texture_to_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &scratch.inter_tex,
            mip_level: 0,
            origin: wgpu::Origin3d {
                x: sx0,
                y: sy0,
                z: 0,
            },
            aspect,
        },
        wgpu::TexelCopyTextureInfo {
            texture: &scratch.copy_tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect,
        },
        wgpu::Extent3d {
            width: sw,
            height: sh,
            depth_or_array_layers: 1,
        },
    );
    let blur =
        build_blur_scene(width, height, scale, rect, radii, sigma, clip, [sx0, sy0, sx1, sy1]);
    let mut opts = RenderOptions::default();
    opts.target_init = TargetInit::SrcOver;
    let target = RenderTarget {
        view: &scratch.inter_view,
        depth_view: None,
    };
    gpu.renderer
        .render(&blur, &mut gpu.resources, &mut enc, target, &scratch.copy_bindings, opts)
        .map_err(|e| gpu_err(&format!("backdrop blur failed: {e}")))?;
    gpu.queue.submit([enc.finish()]);
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn build_blur_scene(
    width: u16,
    height: u16,
    scale: f32,
    rect: Rect,
    radii: CornerRadii,
    sigma: f32,
    clip: Option<Rect>,
    [sx0, sy0, sx1, sy1]: [u32; 4],
) -> Scene {
    let (sw, sh) = (sx1 - sx0, sy1 - sy0);
    let mut scene = Scene::new(width, height);
    let inv = 1.0 / f64::from(scale);
    scene.set_transform(Affine::scale(f64::from(scale)));
    if let Some(cr) = clip {
        scene.push_clip_rect(&to_kurbo_rect(cr));
    }
    let path = rounded_path(rect, radii);
    let filter = Filter::from_function(FilterFunction::Blur {
        radius: sigma,
    });
    let mode = BlendMode::new(Mix::Normal, Compose::Copy);
    scene.push_layer(Some(&path), Some(mode), None, None, Some(filter));
    let reg = RectU16::new(
        0,
        0,
        u16::try_from(sw).unwrap_or(u16::MAX),
        u16::try_from(sh).unwrap_or(u16::MAX),
    );
    scene.set_paint(Image {
        image: ImageSource::external_texture(BACKDROP_TEXTURE_ID, TextureRegion::Rect(reg), true),
        sampler: ImageSampler::new().with_quality(ImageQuality::Low),
    });
    scene.set_paint_transform(
        Affine::translate((f64::from(sx0) * inv, f64::from(sy0) * inv)) * Affine::scale(inv),
    );
    scene.fill_rect(&vello_gpu::kurbo::Rect::new(
        f64::from(sx0) * inv,
        f64::from(sy0) * inv,
        f64::from(sx1) * inv,
        f64::from(sy1) * inv,
    ));
    scene.reset_paint_transform();
    scene.pop_layer();
    if clip.is_some() {
        scene.pop_clip();
    }
    scene
}

pub(super) fn gpu_err(message: &str) -> RsswindError {
    RsswindError::Gpu {
        message: message.to_owned(),
    }
}
