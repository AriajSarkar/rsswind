//! Pooled-layer execution applying outer color matrix, linear-light Gaussian blur, independent
//! tinted drop shadows, alpha/luminance masks, opacity, blend mode, and transform — even when
//! wrapping nested pooled `BackdropBlur` or color-matrix subtrees.

use vello_gpu::TextureBindings;
use vello_gpu::kurbo::Affine;

use super::display_list_gpu_backdrop_pass::{BACKDROP_TEXTURE_ID, gpu_err};
use super::display_list_gpu_helpers::transform_to_affine;
use super::luminance_mask_gpu::MASK_SRC_TEX_ID;
use super::mask_geom_gpu::MaskGeomParams;
use super::perspective_gpu::needs_perspective_warp;
use super::pooled_composite::{
    CompTarget, composite_pooled_target, draw_drop_shadows_into, render_luminance_mask,
    render_mask_geom_texture,
};
use super::pooled_pass::{PassCtx, render_slice_to};
use super::pooled_wrap::{render_simple_layer_to, wrap_inner_clip_or_alpha, wrap_inner_simple};
use super::renderer::GpuRenderer;
use crate::error::Result;
use crate::ir::{BlendMode, Color, FilterOps, MaskMode, MaskSpec};
use crate::paint::DrawCommand;

#[allow(clippy::too_many_lines)]
pub(super) fn render_pooled_layer(
    gpu: &mut GpuRenderer,
    ctx: &PassCtx,
    slice: &[DrawCommand],
    parent_view: &wgpu::TextureView,
    parent_xf: Affine,
    depth: usize,
) -> Result<()> {
    let Some(DrawCommand::BeginLayer {
        opacity,
        blur_radius,
        filters,
        blend_mode,
        mask,
        mask_mode,
        mask_rect,
        mask_size,
        mask_position,
        mask_repeat,
        mask_composite,
        drop_shadows,
        clip_rect,
        clip_radii,
        transform,
        ..
    }) = slice.first()
    else {
        return Ok(());
    };
    let (slot_tex, slot_view) = gpu
        .backdrop
        .as_mut()
        .ok_or_else(|| gpu_err("backdrop scratch missing"))?
        .rt_pool
        .ensure_slot(&gpu.device, depth, gpu.frame_gen)
        .ok_or_else(|| gpu_err("RT pool exhausted"))?;
    let persp = needs_perspective_warp(*transform);
    let mut inner_xf = parent_xf;
    if !transform.is_identity() && !persp {
        inner_xf *= transform_to_affine(*transform, *mask_rect);
    }
    let mask_geom = MaskGeomParams {
        mask_rect: *mask_rect,
        mask_size: *mask_size,
        mask_position: *mask_position,
        mask_repeat: *mask_repeat,
        mask_mode: *mask_mode,
        mask_composite: *mask_composite,
        scale: ctx.scale,
    };
    let use_mask_geom = !matches!(mask, MaskSpec::None) && mask_geom.is_non_default();
    let eff_mask = if use_mask_geom {
        &MaskSpec::None
    } else {
        mask
    };
    let inner = &slice[1..slice.len().saturating_sub(1)];
    let eff_blur = (*blur_radius).max(filters.blur);
    let inner_pooled = super::pooled_pass::needs_pooled_pass(inner);
    let has_blurred_shadow = drop_shadows.iter().any(|d| d.color.a > 0.0 && d.blur > 0.05);
    let apply_outer_shadows = inner_pooled || eff_blur > 0.05 || has_blurred_shadow;
    if inner_pooled {
        let wrapped =
            wrap_inner_clip_or_alpha(inner, eff_mask, *mask_mode, *mask_rect, *clip_radii);
        render_slice_to(
            gpu,
            ctx,
            &wrapped,
            &slot_tex,
            &slot_view,
            inner_xf,
            Color::TRANSPARENT,
            true,
            depth + 1,
        )?;
    } else {
        // Defer blur (and outer drop shadows when blurred) so sRGB blur is never used or doubled.
        let inner_shadows = if apply_outer_shadows {
            &[]
        } else {
            drop_shadows.as_slice()
        };
        let wrapped =
            wrap_inner_simple(inner, eff_mask, *mask_mode, *mask_rect, inner_shadows, *clip_radii);
        render_simple_layer_to(gpu, ctx, &wrapped, &slot_view, inner_xf)?;
    }
    if eff_blur > 0.05 {
        // H writes mid_view (Rgba16Float), V writes back to slot_view, keeping lb.out_view free.
        run_outer_linear_blur(gpu, ctx, &slot_view, eff_blur * 0.5 * ctx.scale)?;
    }
    let cur_view = if filters.has_color_matrix() {
        run_outer_color_filter(gpu, ctx, &slot_view, *filters)?
    } else {
        slot_view
    };
    let mut bindings = TextureBindings::new();
    bindings.insert(BACKDROP_TEXTURE_ID, cur_view.clone());
    let luma_grad = match (mask_mode, mask) {
        (
            MaskMode::Luminance,
            MaskSpec::LinearGradient(g) | MaskSpec::RadialGradient(g) | MaskSpec::ConicGradient(g),
        ) if !use_mask_geom => Some(g),
        _ => None,
    };
    let has_gpu_mask = if use_mask_geom {
        let mv = render_mask_geom_texture(gpu, ctx, mask, &mask_geom)?;
        bindings.insert(MASK_SRC_TEX_ID, mv);
        true
    } else if let Some(grad) = luma_grad {
        let luma_view = render_luminance_mask(gpu, ctx, grad, *mask_rect, inner_xf)?;
        bindings.insert(MASK_SRC_TEX_ID, luma_view);
        true
    } else {
        false
    };
    let comp_dst = CompTarget {
        parent_view,
        parent_xf,
        clip_rect: *clip_rect,
        opacity: *opacity,
        blend_mode: *blend_mode,
    };
    if apply_outer_shadows && !drop_shadows.is_empty() {
        draw_drop_shadows_into(gpu, ctx, &cur_view, &comp_dst, drop_shadows)?;
    }
    if persp && !has_gpu_mask && *blend_mode == BlendMode::Normal {
        let (cache, fg) = (gpu.pipeline_cache.as_ref(), gpu.frame_gen);
        let mut enc = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("rsswind-persp-layer"),
        });
        let p = gpu
            .backdrop
            .as_mut()
            .ok_or_else(|| gpu_err("backdrop scratch missing"))?
            .ensure_perspective(&gpu.device, cache, fg);
        let ok = p.run(
            &gpu.device,
            &gpu.queue,
            &mut enc,
            &cur_view,
            parent_view,
            *transform,
            *mask_rect,
            parent_xf,
            *opacity,
            *clip_rect,
        );
        gpu.queue.submit([enc.finish()]);
        if ok {
            return Ok(());
        }
    }
    composite_pooled_target(gpu, ctx, &comp_dst, has_gpu_mask, Some(&cur_view), &bindings)
}

pub(super) fn run_outer_linear_blur(
    gpu: &mut GpuRenderer,
    ctx: &PassCtx,
    slot_view: &wgpu::TextureView,
    sigma_px: f32,
) -> Result<()> {
    let full = [0, 0, u32::from(ctx.width), u32::from(ctx.height)];
    let (cache, frame_gen) = (gpu.pipeline_cache.as_ref(), gpu.frame_gen);
    gpu.backdrop
        .as_mut()
        .ok_or_else(|| gpu_err("backdrop scratch missing"))?
        .ensure_linear_blur(
            &gpu.device,
            u32::from(ctx.width),
            u32::from(ctx.height),
            cache,
            frame_gen,
        );
    let mut enc = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("rsswind-pooled-blur"),
    });
    let lb = gpu
        .backdrop
        .as_ref()
        .and_then(|s| s.linear_blur.as_ref())
        .ok_or_else(|| gpu_err("linear blur missing"))?;
    lb.run_blur(
        &gpu.device,
        &gpu.queue,
        &mut enc,
        slot_view,
        slot_view,
        sigma_px,
        full,
        full,
        None,
        [0.0, 0.0],
    );
    gpu.queue.submit([enc.finish()]);
    Ok(())
}

fn run_outer_color_filter(
    gpu: &mut GpuRenderer,
    ctx: &PassCtx,
    src_view: &wgpu::TextureView,
    filters: FilterOps,
) -> Result<wgpu::TextureView> {
    let mut enc = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("rsswind-pooled-cf"),
    });
    let (cache, frame_gen) = (gpu.pipeline_cache.as_ref(), gpu.frame_gen);
    let cf = gpu
        .backdrop
        .as_mut()
        .ok_or_else(|| gpu_err("backdrop scratch missing"))?
        .ensure_color_filter(
            &gpu.device,
            u32::from(ctx.width),
            u32::from(ctx.height),
            cache,
            frame_gen,
        );
    cf.run(
        &gpu.device,
        &gpu.queue,
        &mut enc,
        src_view,
        [u32::from(ctx.width), u32::from(ctx.height)],
        filters,
    );
    let out = cf.dst_view_ref().clone();
    gpu.queue.submit([enc.finish()]);
    Ok(out)
}
