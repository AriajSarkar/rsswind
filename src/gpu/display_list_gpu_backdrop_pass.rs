//! Single-pass blur and chunk-flush helpers for GPU `BackdropBlur`.
//!
//! Upstream bridge (`vello_gpu 0.5.0`): copies only the padded backdrop region before invoking
//! WGSL `LinearBlurPass` / `ColorFilterPass` and masked `BackdropReplacePass`. Remove alongside
//! `display_list_gpu_backdrop.rs`.

use vello_gpu::kurbo::Affine;
use vello_gpu::{ClearSettings, RenderOptions, RenderTarget, Scene, TargetInit};

use super::backdrop_replace_gpu::{BackdropMaskSpec, render_backdrop_mask};
pub(super) use super::backdrop_scratch::{BACKDROP_TEXTURE_ID, BackdropScratch};
use super::color_filter_gpu::ColorFilterPass;
use super::renderer::GpuRenderer;
pub(super) use super::rt_pool::gpu_err;
use super::rt_pool::{compute_backdrop_bounds, copy_tex_region};
use crate::error::Result;
use crate::ir::{Color, CornerRadii, FilterOps, Rect};

pub(super) fn flush_chunk_to(
    gpu: &mut GpuRenderer,
    scene: &Scene,
    target_view: &wgpu::TextureView,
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
    let mut opts = RenderOptions::default();
    opts.target_init = init;
    gpu.renderer
        .render(
            scene,
            &mut gpu.resources,
            &mut enc,
            RenderTarget {
                view: target_view,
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
    filters: FilterOps,
    clip: Option<Rect>,
    dst: Option<(&wgpu::Texture, &wgpu::TextureView)>,
    current_xf: Affine,
) -> Result<()> {
    let sigma = blur_radius.max(filters.blur).max(0.0) * 0.5;
    let has_matrix = filters.has_color_matrix();
    if (sigma <= 0.05 && !has_matrix) || rect.width <= 0.0 || rect.height <= 0.0 {
        return Ok(());
    }
    let (w, h) = (u32::from(width), u32::from(height));
    let (dx0, dy0, dx1, dy1, pad) = compute_backdrop_bounds(rect, current_xf, sigma, scale, w, h);
    let (sx0, sy0, sx1, sy1) = (
        dx0.saturating_sub(pad).min(w),
        dy0.saturating_sub(pad).min(h),
        dx1.saturating_add(pad).min(w),
        dy1.saturating_add(pad).min(h),
    );
    let (sw, sh) = (sx1.saturating_sub(sx0), sy1.saturating_sub(sy0));
    if sw == 0 || sh == 0 {
        return Ok(());
    }
    let cache = gpu.pipeline_cache.as_ref();
    let frame_gen = gpu.frame_gen;
    let Some((copy_tex, copy_view, mask_view)) = gpu.backdrop.as_mut().map(|s| {
        if has_matrix {
            s.ensure_color_filter(&gpu.device, sw, sh, cache, frame_gen);
        }
        if sigma > 0.05 {
            s.ensure_linear_blur(&gpu.device, sw, sh, cache, frame_gen);
        }
        let (ct, cv) = s.ensure_copy_size(&gpu.device, sw, sh, frame_gen);
        let mv = s.ensure_bd_replace(&gpu.device, cache, frame_gen).mask_view.clone();
        (ct, cv, mv)
    }) else {
        return Ok(());
    };
    let (owned_tex, owned_view) = if let Some((t, v)) = dst {
        (t.clone(), v.clone())
    } else {
        let Some(s) = gpu.backdrop.as_ref() else {
            return Ok(());
        };
        (s.inter_tex.clone(), s.inter_view.clone())
    };
    let (target_tex, target_view) = (&owned_tex, &owned_view);
    let mut enc = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("rsswind-backdrop-copy"),
    });
    copy_tex_region(&mut enc, target_tex, &copy_tex, [sx0, sy0], [sw, sh]);
    if let Some(scratch) = gpu.backdrop.as_ref() {
        if let Some(cf) = scratch.color_filter.as_ref().filter(|_| has_matrix) {
            cf.run(&gpu.device, &gpu.queue, &mut enc, &copy_view, [sw, sh], filters);
        }
        if let Some(lb) = scratch.linear_blur.as_ref().filter(|_| sigma > 0.05) {
            let cf_src = scratch
                .color_filter
                .as_ref()
                .filter(|_| has_matrix)
                .map_or(&copy_view, ColorFilterPass::dst_view_ref);
            let box_sz = [0, 0, sw, sh];
            lb.run_blur(
                &gpu.device,
                &gpu.queue,
                &mut enc,
                cf_src,
                &lb.out_view,
                sigma,
                box_sz,
                box_sz,
                None,
                [0.0, 0.0],
            );
        }
    }
    render_backdrop_mask(
        gpu,
        &mut enc,
        &mask_view,
        BackdropMaskSpec {
            width,
            height,
            rect,
            radii,
            clip,
            current_xf,
        },
    )?;
    let Some(scratch) = gpu.backdrop.as_ref() else {
        return Ok(());
    };
    let filt_view = if sigma > 0.05 {
        scratch.linear_blur.as_ref().map(|lb| &lb.out_view)
    } else {
        scratch.color_filter.as_ref().map(ColorFilterPass::dst_view_ref)
    };
    if let (Some(rep), Some(fv)) = (scratch.bd_replace.as_ref(), filt_view) {
        rep.run(&gpu.device, &gpu.queue, &mut enc, &copy_view, fv, target_view, [sx0, sy0, sw, sh]);
    }
    gpu.queue.submit([enc.finish()]);
    Ok(())
}
