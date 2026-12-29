//! Composite helpers for pooled layers: linear-light blur, independent tinted drop shadows,
//! alpha/luminance masking, opacity, and blend modes.

use vello_gpu::kurbo::Affine;
use vello_gpu::peniko::{BlendMode as PenikoBlendMode, Compose, ImageQuality, ImageSampler, Mix};
use vello_gpu::{
    ClearSettings, Image, ImageSource, RenderOptions, RenderTarget, Scene, TargetInit,
    TextureBindings, TextureRegion,
};

use super::display_list_gpu_backdrop_pass::{BACKDROP_TEXTURE_ID, gpu_err};
use super::display_list_gpu_gradient::to_peniko_gradient;
use super::display_list_gpu_helpers::{to_kurbo_rect, to_peniko_blend};
use super::luminance_mask_gpu::MASK_SRC_TEX_ID;
use super::pooled_pass::PassCtx;
use super::renderer::GpuRenderer;
use crate::error::Result;
use crate::ir::{BlendMode, DropShadow, Gradient, Rect};

pub(super) struct CompTarget<'a> {
    pub(super) parent_view: &'a wgpu::TextureView,
    pub(super) parent_xf: Affine,
    pub(super) clip_rect: Option<Rect>,
    pub(super) opacity: f32,
    pub(super) blend_mode: BlendMode,
}

pub(super) fn draw_drop_shadows_into(
    gpu: &mut GpuRenderer,
    ctx: &PassCtx,
    src_view: &wgpu::TextureView,
    dst: &CompTarget<'_>,
    drop_shadows: &[DropShadow],
) -> Result<()> {
    if !drop_shadows.iter().any(|d| d.color.a > 0.0) {
        return Ok(());
    }
    let full_box = [0, 0, u32::from(ctx.width), u32::from(ctx.height)];
    let (cache, frame_gen) = (gpu.pipeline_cache.as_ref(), gpu.frame_gen);
    let s = gpu.backdrop.as_mut().ok_or_else(|| gpu_err("backdrop scratch missing"))?;
    let lb = s.ensure_linear_blur(
        &gpu.device,
        u32::from(ctx.width),
        u32::from(ctx.height),
        cache,
        frame_gen,
    );
    let out_view = lb.out_view.clone();
    let mut bindings = TextureBindings::new();
    bindings.insert(BACKDROP_TEXTURE_ID, out_view.clone());
    for ds in drop_shadows {
        if ds.color.a <= 0.0 {
            continue;
        }
        let mut enc = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("rsswind-pooled-ds"),
        });
        let lb_ref = gpu
            .backdrop
            .as_ref()
            .and_then(|s| s.linear_blur.as_ref())
            .ok_or_else(|| gpu_err("linear blur missing"))?;
        let tint = [ds.color.r, ds.color.g, ds.color.b, ds.color.a];
        let offset = [ds.offset_x * ctx.scale, ds.offset_y * ctx.scale];
        lb_ref.run_blur(
            &gpu.device,
            &gpu.queue,
            &mut enc,
            src_view,
            &out_view,
            ds.blur.max(0.0) * 0.5 * ctx.scale,
            full_box,
            full_box,
            Some(tint),
            offset,
        );
        gpu.queue.submit([enc.finish()]);
        composite_pooled_target(gpu, ctx, dst, false, Some(&out_view), &bindings)?;
    }
    Ok(())
}

pub(super) fn composite_pooled_target(
    gpu: &mut GpuRenderer,
    ctx: &PassCtx,
    dst: &CompTarget<'_>,
    has_luma_mask: bool,
    direct_src_view: Option<&wgpu::TextureView>,
    bindings: &TextureBindings,
) -> Result<()> {
    if super::display_list_gpu_helpers::is_wgsl_blend_mode(dst.blend_mode)
        && !has_luma_mask
        && let Some(src_view) = direct_src_view
    {
        let parent_tex = dst.parent_view.texture().clone();
        let (cache, frame_gen) = (gpu.pipeline_cache.as_ref(), gpu.frame_gen);
        let (copy_tex, copy_view) = {
            let s = gpu.backdrop.as_mut().ok_or_else(|| gpu_err("backdrop scratch missing"))?;
            s.ensure_blend(&gpu.device, cache, frame_gen);
            s.ensure_copy_size(&gpu.device, u32::from(ctx.width), u32::from(ctx.height), frame_gen)
        };
        let mut enc = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("rsswind-wgsl-blend"),
        });
        super::rt_pool::copy_tex_region(
            &mut enc,
            &parent_tex,
            &copy_tex,
            [0, 0],
            [u32::from(ctx.width), u32::from(ctx.height)],
        );
        let Some(s) = gpu.backdrop.as_ref() else {
            return Ok(());
        };
        let Some(bp) = s.blend.as_ref() else {
            return Ok(());
        };
        bp.run(
            &gpu.device,
            &gpu.queue,
            &mut enc,
            &copy_view,
            src_view,
            dst.parent_view,
            dst.blend_mode,
            dst.opacity,
        );
        gpu.queue.submit([enc.finish()]);
        return Ok(());
    }
    let mut comp = Scene::new(ctx.width, ctx.height);
    if let Some(cr) = dst.clip_rect {
        comp.set_transform(dst.parent_xf);
        comp.push_clip_rect(&to_kurbo_rect(cr));
    }
    comp.set_transform(Affine::IDENTITY);
    let op = (dst.opacity < 0.999).then_some(dst.opacity.clamp(0.0, 1.0));
    let blend = to_peniko_blend(dst.blend_mode);
    let push = op.is_some() || blend.is_some();
    if push {
        comp.push_layer(None, blend, op, None, None);
    }
    let full = vello_gpu::kurbo::Rect::new(0.0, 0.0, f64::from(ctx.width), f64::from(ctx.height));
    let draw_img = |s: &mut Scene, id| {
        s.set_paint(Image {
            image: ImageSource::external_texture(id, TextureRegion::Full, true),
            sampler: ImageSampler::new().with_quality(ImageQuality::Low),
        });
        s.fill_rect(&full);
    };
    if has_luma_mask {
        comp.push_layer(None, None, None, None, None);
        draw_img(&mut comp, BACKDROP_TEXTURE_ID);
        comp.push_blend_layer(PenikoBlendMode::new(Mix::Normal, Compose::DestIn));
        draw_img(&mut comp, MASK_SRC_TEX_ID);
        comp.pop_layer();
        comp.pop_layer();
    } else {
        draw_img(&mut comp, BACKDROP_TEXTURE_ID);
    }
    if push {
        comp.pop_layer();
    }
    if dst.clip_rect.is_some() {
        comp.pop_clip();
    }
    let mut enc = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("rsswind-pooled-comp"),
    });
    let mut opts = RenderOptions::default();
    opts.target_init = TargetInit::SrcOver;
    let target = RenderTarget {
        view: dst.parent_view,
        depth_view: None,
    };
    gpu.renderer
        .render(&comp, &mut gpu.resources, &mut enc, target, bindings, opts)
        .map_err(|e| gpu_err(&format!("pooled layer composite failed: {e}")))?;
    gpu.queue.submit([enc.finish()]);
    Ok(())
}

pub(super) fn render_luminance_mask(
    gpu: &mut GpuRenderer,
    ctx: &PassCtx,
    grad: &Gradient,
    mask_rect: Rect,
    mask_xf: Affine,
) -> Result<wgpu::TextureView> {
    let (cache, frame_gen) = (gpu.pipeline_cache.as_ref(), gpu.frame_gen);
    let lm = gpu
        .backdrop
        .as_mut()
        .ok_or_else(|| gpu_err("backdrop scratch missing"))?
        .ensure_luma_mask(&gpu.device, cache, frame_gen);
    let (src_view, dst_view) = (lm.src_view.clone(), lm.dst_view.clone());
    let (peniko_grad, grad_xf) = to_peniko_gradient(mask_rect, grad);
    let mut mask_scene = Scene::new(ctx.width, ctx.height);
    mask_scene.set_transform(mask_xf);
    mask_scene.set_paint(peniko_grad);
    mask_scene.set_paint_transform(grad_xf);
    mask_scene.fill_rect(&to_kurbo_rect(mask_rect));
    mask_scene.reset_paint_transform();
    let mut enc = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("rsswind-luma-mask"),
    });
    let mut opts = RenderOptions::default();
    opts.target_init = TargetInit::Clear(ClearSettings::Viewport {
        color: vello_gpu::color::AlphaColor::from_rgba8(0, 0, 0, 0),
    });
    let target = RenderTarget {
        view: &src_view,
        depth_view: None,
    };
    gpu.renderer
        .render(&mask_scene, &mut gpu.resources, &mut enc, target, &TextureBindings::new(), opts)
        .map_err(|e| gpu_err(&format!("luma mask render failed: {e}")))?;
    let mask_ref = gpu.backdrop.as_ref().and_then(|s| s.luma_mask.as_ref());
    mask_ref.ok_or_else(|| gpu_err("luma pass missing"))?.run(&gpu.device, &mut enc);
    gpu.queue.submit([enc.finish()]);
    Ok(dst_view)
}

pub(super) fn render_mask_geom_texture(
    gpu: &mut GpuRenderer,
    ctx: &PassCtx,
    mask: &crate::ir::MaskSpec,
    params: &super::mask_geom_gpu::MaskGeomParams,
) -> Result<wgpu::TextureView> {
    let (cache, fg) = (gpu.pipeline_cache.as_ref(), gpu.frame_gen);
    let (tile_view, out_view) = {
        let s = gpu.backdrop.as_mut().ok_or_else(|| gpu_err("backdrop scratch missing"))?;
        let lm = s.ensure_luma_mask(&gpu.device, cache, fg);
        let pair = (lm.src_view.clone(), lm.dst_view.clone());
        s.ensure_mask_geom(&gpu.device, cache, fg);
        pair
    };
    let (tw, th) = params.tile_size_px();
    let tile_rect = Rect {
        x: 0.0,
        y: 0.0,
        width: tw,
        height: th,
    };
    let mut tile_scene = Scene::new(ctx.width, ctx.height);
    match mask {
        crate::ir::MaskSpec::LinearGradient(g)
        | crate::ir::MaskSpec::RadialGradient(g)
        | crate::ir::MaskSpec::ConicGradient(g) => {
            let (pg, gxf) = to_peniko_gradient(tile_rect, g);
            tile_scene.set_paint(pg);
            tile_scene.set_paint_transform(gxf);
            tile_scene.fill_rect(&to_kurbo_rect(tile_rect));
            tile_scene.reset_paint_transform();
        }
        crate::ir::MaskSpec::RoundedRect(r) => {
            let scaled = crate::ir::CornerRadii {
                top_left: r.top_left * ctx.scale,
                top_right: r.top_right * ctx.scale,
                bottom_right: r.bottom_right * ctx.scale,
                bottom_left: r.bottom_left * ctx.scale,
            };
            tile_scene.set_paint(vello_gpu::color::AlphaColor::<vello_gpu::color::Srgb>::WHITE);
            tile_scene.fill_path(&super::display_list_gpu_helpers::rounded_path(tile_rect, scaled));
        }
        crate::ir::MaskSpec::None => {}
    }
    let mut enc = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("rsswind-mask-geom"),
    });
    let mut opts = RenderOptions::default();
    opts.target_init = TargetInit::Clear(ClearSettings::Viewport {
        color: vello_gpu::color::AlphaColor::from_rgba8(0, 0, 0, 0),
    });
    gpu.renderer
        .render(
            &tile_scene,
            &mut gpu.resources,
            &mut enc,
            RenderTarget {
                view: &tile_view,
                depth_view: None,
            },
            &TextureBindings::new(),
            opts,
        )
        .map_err(|e| gpu_err(&format!("mask tile render failed: {e}")))?;
    let mg = gpu.backdrop.as_ref().and_then(|s| s.mask_geom.as_ref());
    mg.ok_or_else(|| gpu_err("mask geom pass missing"))?.run(
        &gpu.device,
        &gpu.queue,
        &mut enc,
        &tile_view,
        &out_view,
        params,
    );
    gpu.queue.submit([enc.finish()]);
    Ok(out_view)
}
