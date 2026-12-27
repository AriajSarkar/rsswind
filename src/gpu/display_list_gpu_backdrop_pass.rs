//! Lazily allocated scratch textures and single-pass blur helpers for GPU `BackdropBlur`.
//!
//! Upstream bridge (`vello_gpu 0.5.0`): copies only the padded backdrop region before invoking
//! WGSL `LinearBlurPass` / `ColorFilterPass` and masked `BackdropReplacePass`. Remove alongside
//! `display_list_gpu_backdrop.rs`.

use vello_gpu::kurbo::Affine;
use vello_gpu::{
    ClearSettings, RenderOptions, RenderTarget, Scene, TargetInit, TextureBindings, TextureId,
};

use super::backdrop_replace_gpu::{BackdropMaskSpec, BackdropReplacePass, render_backdrop_mask};
use super::blend_gpu::BlendPass;
use super::blur_gpu::LinearBlurPass;
use super::color_filter_gpu::ColorFilterPass;
use super::luminance_mask_gpu::LuminanceMaskPass;
use super::renderer::GpuRenderer;
pub(super) use super::rt_pool::gpu_err;
use super::rt_pool::{
    RenderTargetPool, compute_backdrop_bounds, copy_tex_region, create_scratch_tex,
};
use super::subpixel_gpu::SubpixelTextPass;
use crate::error::Result;
use crate::ir::{Color, CornerRadii, FilterOps, Rect};

pub(super) const BACKDROP_TEXTURE_ID: TextureId = TextureId(u64::MAX - 1);

/// Lazily allocated offscreen textures reused across frames containing `BackdropBlur`,
/// color-matrix `FilterOps`, luminance masks, or nested transformed layers.
pub(crate) struct BackdropScratch {
    pub(super) width: u16,
    pub(super) height: u16,
    pub(super) format: wgpu::TextureFormat,
    pub(super) inter_tex: wgpu::Texture,
    pub(super) inter_view: wgpu::TextureView,
    pub(super) copy_tex: wgpu::Texture,
    pub(super) copy_view: wgpu::TextureView,
    pub(super) blit_bindings: TextureBindings,
    pub(super) color_filter: Option<ColorFilterPass>,
    pub(super) linear_blur: Option<LinearBlurPass>,
    pub(super) bd_replace: Option<BackdropReplacePass>,
    pub(super) luma_mask: Option<LuminanceMaskPass>,
    pub(super) subpixel: Option<SubpixelTextPass>,
    pub(super) subpixel_cache: super::subpixel_cache::GpuSubpixelCache,
    pub(super) blend: Option<BlendPass>,
    pub(super) rt_pool: RenderTargetPool,
}

impl BackdropScratch {
    pub(super) fn new(
        device: &wgpu::Device,
        width: u16,
        height: u16,
        format: wgpu::TextureFormat,
    ) -> Self {
        let u = wgpu::TextureUsages::TEXTURE_BINDING;
        let (inter_tex, inter_view) = create_scratch_tex(
            device,
            "rsswind-bd-inter",
            width,
            height,
            format,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC | u,
        );
        let (copy_tex, copy_view) = create_scratch_tex(
            device,
            "rsswind-bd-copy",
            width,
            height,
            format,
            wgpu::TextureUsages::COPY_DST | u,
        );
        let mut blit_bindings = TextureBindings::new();
        blit_bindings.insert(BACKDROP_TEXTURE_ID, inter_view.clone());
        Self {
            width,
            height,
            format,
            inter_tex,
            inter_view,
            copy_tex,
            copy_view,
            blit_bindings,
            color_filter: None,
            linear_blur: None,
            bd_replace: None,
            luma_mask: None,
            subpixel: None,
            subpixel_cache: super::subpixel_cache::GpuSubpixelCache::default(),
            blend: None,
            rt_pool: RenderTargetPool::new(width, height, format),
        }
    }
    pub(super) fn ensure_linear_blur(&mut self, device: &wgpu::Device) -> &mut LinearBlurPass {
        self.linear_blur.get_or_insert_with(|| {
            LinearBlurPass::new(device, self.width, self.height, self.format)
        })
    }
    pub(super) fn ensure_color_filter(&mut self, device: &wgpu::Device) -> &mut ColorFilterPass {
        self.color_filter.get_or_insert_with(|| {
            ColorFilterPass::new(device, self.width, self.height, self.format)
        })
    }
    pub(super) fn ensure_bd_replace(&mut self, device: &wgpu::Device) -> &mut BackdropReplacePass {
        self.bd_replace.get_or_insert_with(|| {
            BackdropReplacePass::new(device, self.width, self.height, self.format)
        })
    }
    pub(super) fn ensure_luma_mask(&mut self, device: &wgpu::Device) -> &mut LuminanceMaskPass {
        self.luma_mask.get_or_insert_with(|| {
            LuminanceMaskPass::new(device, self.width, self.height, self.format)
        })
    }
    pub(super) fn ensure_subpixel(&mut self, device: &wgpu::Device) -> &mut SubpixelTextPass {
        self.subpixel.get_or_insert_with(|| SubpixelTextPass::new(device, self.format))
    }
    pub(super) fn ensure_blend(&mut self, device: &wgpu::Device) -> &mut BlendPass {
        self.blend
            .get_or_insert_with(|| BlendPass::new(device, self.width, self.height, self.format))
    }
}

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
    if let Some(s) = gpu.backdrop.as_mut() {
        if has_matrix {
            s.ensure_color_filter(&gpu.device);
        }
        if sigma > 0.05 {
            s.ensure_linear_blur(&gpu.device);
        }
        s.ensure_bd_replace(&gpu.device);
    }
    let Some((copy_tex, copy_view, mask_view)) = gpu.backdrop.as_ref().and_then(|s| {
        s.bd_replace
            .as_ref()
            .map(|r| (s.copy_tex.clone(), s.copy_view.clone(), r.mask_view.clone()))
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
