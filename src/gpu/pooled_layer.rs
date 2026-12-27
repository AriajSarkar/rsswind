//! Pooled-layer execution applying outer color matrix, linear-light Gaussian blur, independent
//! tinted drop shadows, alpha/luminance masks, opacity, blend mode, and transform — even when
//! wrapping nested pooled `BackdropBlur` or color-matrix subtrees.

use vello_gpu::Scene;
use vello_gpu::TextureBindings;
use vello_gpu::kurbo::Affine;

use super::display_list_gpu_backdrop_pass::{BACKDROP_TEXTURE_ID, flush_chunk_to, gpu_err};
use super::display_list_gpu_helpers::transform_to_affine;
use super::luminance_mask_gpu::MASK_SRC_TEX_ID;
use super::pooled_composite::{
    CompTarget, composite_pooled_target, draw_drop_shadows_into, render_luminance_mask,
};
use super::pooled_pass::{PassCtx, render_slice_to};
use super::renderer::GpuRenderer;
use crate::error::Result;
use crate::ir::{
    BlendMode, Color, CornerRadii, DropShadow, FilterOps, MaskMode, MaskSpec, Rect, Transform2D,
};
use crate::paint::DrawCommand;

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
        .ensure_slot(&gpu.device, depth)
        .ok_or_else(|| gpu_err("RT pool exhausted"))?;
    let mut inner_xf = parent_xf;
    if !transform.is_identity() {
        inner_xf *= transform_to_affine(*transform, *mask_rect);
    }
    let inner = &slice[1..slice.len().saturating_sub(1)];
    let eff_blur = (*blur_radius).max(filters.blur);
    let inner_pooled = super::pooled_pass::needs_pooled_pass(inner);
    let has_blurred_shadow = drop_shadows.iter().any(|d| d.color.a > 0.0 && d.blur > 0.05);
    let apply_outer_shadows = inner_pooled || eff_blur > 0.05 || has_blurred_shadow;
    if inner_pooled {
        let wrapped = wrap_inner_clip_or_alpha(inner, mask, *mask_mode, *mask_rect, *clip_radii);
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
            wrap_inner_simple(inner, mask, *mask_mode, *mask_rect, inner_shadows, *clip_radii);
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
        ) => Some(g),
        _ => None,
    };
    if let Some(grad) = luma_grad {
        let luma_view = render_luminance_mask(gpu, ctx, grad, *mask_rect, inner_xf)?;
        bindings.insert(MASK_SRC_TEX_ID, luma_view);
    }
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
    composite_pooled_target(gpu, ctx, &comp_dst, luma_grad.is_some(), Some(&cur_view), &bindings)
}

pub(super) fn run_outer_linear_blur(
    gpu: &mut GpuRenderer,
    ctx: &PassCtx,
    slot_view: &wgpu::TextureView,
    sigma_px: f32,
) -> Result<()> {
    let full = [0, 0, u32::from(ctx.width), u32::from(ctx.height)];
    gpu.backdrop
        .as_mut()
        .ok_or_else(|| gpu_err("backdrop scratch missing"))?
        .ensure_linear_blur(&gpu.device);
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
    let cf = gpu
        .backdrop
        .as_mut()
        .ok_or_else(|| gpu_err("backdrop scratch missing"))?
        .ensure_color_filter(&gpu.device);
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

fn render_simple_layer_to(
    gpu: &mut GpuRenderer,
    ctx: &PassCtx,
    cmds: &[DrawCommand],
    dst_view: &wgpu::TextureView,
    initial_xf: Affine,
) -> Result<()> {
    let mut scene = Scene::new(ctx.width, ctx.height);
    let mut xf = initial_xf;
    scene.set_transform(xf);
    let mut clear = Color::TRANSPARENT;
    let mut stack = Vec::new();
    super::display_list_gpu_encode::encode_commands(
        gpu,
        cmds,
        ctx.scale,
        ctx.vp,
        ctx.fallback_clear,
        &mut scene,
        &mut clear,
        &mut xf,
        &mut stack,
    );
    while let Some(frame) = stack.pop() {
        for _ in 0..frame.pushed_layers {
            scene.pop_layer();
        }
        for _ in 0..frame.pushed_clips {
            scene.pop_clip();
        }
    }
    flush_chunk_to(gpu, &scene, dst_view, clear, true)
}

fn wrap_inner_clip_or_alpha(
    inner: &[DrawCommand],
    mask: &MaskSpec,
    mask_mode: MaskMode,
    mask_rect: Rect,
    clip_radii: Option<(Rect, CornerRadii)>,
) -> Vec<DrawCommand> {
    let apply_alpha = mask_mode == MaskMode::Alpha && !matches!(mask, MaskSpec::None);
    if !apply_alpha && clip_radii.is_none() {
        return inner.to_vec();
    }
    wrap_inner_simple(inner, mask, mask_mode, mask_rect, &[], clip_radii)
}

fn wrap_inner_simple(
    inner: &[DrawCommand],
    mask: &MaskSpec,
    mask_mode: MaskMode,
    mask_rect: Rect,
    drop_shadows: &[DropShadow],
    clip_radii: Option<(Rect, CornerRadii)>,
) -> Vec<DrawCommand> {
    let apply_alpha = mask_mode == MaskMode::Alpha && !matches!(mask, MaskSpec::None);
    if drop_shadows.is_empty() && clip_radii.is_none() && !apply_alpha {
        return inner.to_vec();
    }
    let mut out = Vec::with_capacity(inner.len() + 2);
    out.push(DrawCommand::BeginLayer {
        opacity: 1.0,
        blur_radius: 0.0,
        filters: FilterOps::default(),
        blend_mode: BlendMode::Normal,
        mask: if apply_alpha {
            mask.clone()
        } else {
            MaskSpec::None
        },
        mask_mode: MaskMode::Alpha,
        mask_rect,
        drop_shadows: drop_shadows.to_vec(),
        mask_size: crate::ir::BgSize::Auto,
        mask_position: [0.5, 0.5],
        mask_repeat: crate::ir::BgRepeat::NoRepeat,
        mask_composite: crate::ir::MaskComposite::Add,
        clip_rect: None,
        clip_radii,
        transform: Transform2D::IDENTITY,
    });
    out.extend_from_slice(inner);
    out.push(DrawCommand::EndLayer);
    out
}
