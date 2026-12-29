//! Lazily allocated scratch container and idle-eviction helpers for multi-pass GPU effects.

use vello_gpu::{TextureBindings, TextureId};

use super::backdrop_replace_gpu::BackdropReplacePass;
use super::blend_gpu::BlendPass;
use super::blur_gpu::LinearBlurPass;
use super::color_filter_gpu::ColorFilterPass;
use super::luminance_mask_gpu::LuminanceMaskPass;
use super::mask_geom_gpu::MaskGeomPass;
use super::perspective_gpu::PerspectivePass;
use super::rt_pool::{RenderTargetPool, bucket_dim, create_scratch_tex};
use super::subpixel_cache::GpuSubpixelCache;
use super::subpixel_gpu::SubpixelTextPass;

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
    copy_w: u16,
    copy_h: u16,
    copy_last_used: u64,
    pub(super) blit_bindings: TextureBindings,
    pub(super) color_filter: Option<ColorFilterPass>,
    pub(super) linear_blur: Option<LinearBlurPass>,
    pub(super) bd_replace: Option<BackdropReplacePass>,
    pub(super) luma_mask: Option<LuminanceMaskPass>,
    pub(super) mask_geom: Option<MaskGeomPass>,
    pub(super) perspective: Option<PerspectivePass>,
    pub(super) subpixel: Option<SubpixelTextPass>,
    pub(super) subpixel_cache: GpuSubpixelCache,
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
        let (copy_w, copy_h) = (bucket_dim(64, width), bucket_dim(64, height));
        let (copy_tex, copy_view) = create_scratch_tex(
            device,
            "rsswind-bd-copy",
            copy_w,
            copy_h,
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
            copy_w,
            copy_h,
            copy_last_used: 0,
            blit_bindings,
            color_filter: None,
            linear_blur: None,
            bd_replace: None,
            luma_mask: None,
            mask_geom: None,
            perspective: None,
            subpixel: None,
            subpixel_cache: GpuSubpixelCache::default(),
            blend: None,
            rt_pool: RenderTargetPool::new(width, height, format),
        }
    }

    pub(super) fn ensure_copy_size(
        &mut self,
        device: &wgpu::Device,
        req_w: u32,
        req_h: u32,
        frame_gen: u64,
    ) -> (wgpu::Texture, wgpu::TextureView) {
        let (bw, bh) = (bucket_dim(req_w, self.width), bucket_dim(req_h, self.height));
        if bw > self.copy_w || bh > self.copy_h {
            self.rebuild_copy(device, bw.max(self.copy_w), bh.max(self.copy_h));
        }
        self.copy_last_used = frame_gen;
        (self.copy_tex.clone(), self.copy_view.clone())
    }

    fn rebuild_copy(&mut self, device: &wgpu::Device, w: u16, h: u16) {
        let (tex, view) = create_scratch_tex(
            device,
            "rsswind-bd-copy",
            w,
            h,
            self.format,
            wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
        );
        self.copy_tex = tex;
        self.copy_view = view;
        self.copy_w = w;
        self.copy_h = h;
    }

    pub(super) fn trim_idle(
        &mut self,
        device: &wgpu::Device,
        frame_gen: u64,
        drop_frames: u64,
        shrink_frames: u64,
    ) {
        let stale = |last| frame_gen.saturating_sub(last) >= drop_frames;
        if self.color_filter.as_ref().is_some_and(|p| stale(p.last_used)) {
            self.color_filter = None;
        }
        if self.linear_blur.as_ref().is_some_and(|p| stale(p.last_used)) {
            self.linear_blur = None;
        }
        if self.bd_replace.as_ref().is_some_and(|p| stale(p.last_used)) {
            self.bd_replace = None;
        }
        if self.luma_mask.as_ref().is_some_and(|p| stale(p.last_used)) {
            self.luma_mask = None;
        }
        if self.mask_geom.as_ref().is_some_and(|p| stale(p.last_used)) {
            self.mask_geom = None;
        }
        if self.perspective.as_ref().is_some_and(|p| stale(p.last_used)) {
            self.perspective = None;
        }
        if self.subpixel.as_ref().is_some_and(|p| stale(p.last_used)) {
            self.subpixel = None;
        }
        if self.blend.as_ref().is_some_and(|p| stale(p.last_used)) {
            self.blend = None;
        }
        self.subpixel_cache.evict_idle(frame_gen, drop_frames);
        self.rt_pool.trim_idle(frame_gen, drop_frames);
        if frame_gen.saturating_sub(self.copy_last_used) >= shrink_frames {
            let (mw, mh) = (bucket_dim(64, self.width), bucket_dim(64, self.height));
            if self.copy_w > mw || self.copy_h > mh {
                self.rebuild_copy(device, mw, mh);
            }
        }
    }

    #[cfg(test)]
    pub(super) fn scratch_bytes(&self) -> usize {
        let base = usize::from(self.width) * usize::from(self.height) * 4
            + usize::from(self.copy_w) * usize::from(self.copy_h) * 4;
        base + self.color_filter.as_ref().map_or(0, ColorFilterPass::scratch_bytes)
            + self.linear_blur.as_ref().map_or(0, LinearBlurPass::scratch_bytes)
            + self.bd_replace.as_ref().map_or(0, BackdropReplacePass::scratch_bytes)
            + self.luma_mask.as_ref().map_or(0, LuminanceMaskPass::scratch_bytes)
            + self.rt_pool.scratch_bytes()
    }

    pub(super) fn ensure_linear_blur(
        &mut self,
        device: &wgpu::Device,
        req_w: u32,
        req_h: u32,
        cache: Option<&wgpu::PipelineCache>,
        frame_gen: u64,
    ) -> &mut LinearBlurPass {
        let (bw, bh) = (bucket_dim(req_w, self.width), bucket_dim(req_h, self.height));
        let format = self.format;
        let p = self
            .linear_blur
            .get_or_insert_with(|| LinearBlurPass::new(device, bw, bh, format, cache));
        p.ensure_size(device, bw, bh);
        p.last_used = frame_gen;
        p
    }

    pub(super) fn ensure_color_filter(
        &mut self,
        device: &wgpu::Device,
        req_w: u32,
        req_h: u32,
        cache: Option<&wgpu::PipelineCache>,
        frame_gen: u64,
    ) -> &mut ColorFilterPass {
        let (bw, bh) = (bucket_dim(req_w, self.width), bucket_dim(req_h, self.height));
        let format = self.format;
        let p = self
            .color_filter
            .get_or_insert_with(|| ColorFilterPass::new(device, bw, bh, format, cache));
        p.ensure_size(device, bw, bh);
        p.last_used = frame_gen;
        p
    }

    pub(super) fn ensure_bd_replace(
        &mut self,
        device: &wgpu::Device,
        cache: Option<&wgpu::PipelineCache>,
        frame_gen: u64,
    ) -> &mut BackdropReplacePass {
        let (w, h, fmt) = (self.width, self.height, self.format);
        let p = self
            .bd_replace
            .get_or_insert_with(|| BackdropReplacePass::new(device, w, h, fmt, cache));
        p.last_used = frame_gen;
        p
    }

    pub(super) fn ensure_luma_mask(
        &mut self,
        device: &wgpu::Device,
        cache: Option<&wgpu::PipelineCache>,
        frame_gen: u64,
    ) -> &mut LuminanceMaskPass {
        let (w, h, fmt) = (self.width, self.height, self.format);
        let p = self
            .luma_mask
            .get_or_insert_with(|| LuminanceMaskPass::new(device, w, h, fmt, cache));
        p.last_used = frame_gen;
        p
    }

    pub(super) fn ensure_mask_geom(
        &mut self,
        device: &wgpu::Device,
        cache: Option<&wgpu::PipelineCache>,
        frame_gen: u64,
    ) -> &mut MaskGeomPass {
        let (w, h, fmt) = (self.width, self.height, self.format);
        let p = self
            .mask_geom
            .get_or_insert_with(|| MaskGeomPass::new(device, w, h, fmt, cache));
        p.last_used = frame_gen;
        p
    }

    pub(super) fn ensure_perspective(
        &mut self,
        device: &wgpu::Device,
        cache: Option<&wgpu::PipelineCache>,
        frame_gen: u64,
    ) -> &mut PerspectivePass {
        let (w, h, fmt) = (self.width, self.height, self.format);
        let p = self
            .perspective
            .get_or_insert_with(|| PerspectivePass::new(device, w, h, fmt, cache));
        p.last_used = frame_gen;
        p
    }

    pub(super) fn ensure_subpixel(
        &mut self,
        device: &wgpu::Device,
        cache: Option<&wgpu::PipelineCache>,
        frame_gen: u64,
    ) -> &mut SubpixelTextPass {
        let fmt = self.format;
        let p = self.subpixel.get_or_insert_with(|| SubpixelTextPass::new(device, fmt, cache));
        p.last_used = frame_gen;
        p
    }

    pub(super) fn ensure_blend(
        &mut self,
        device: &wgpu::Device,
        cache: Option<&wgpu::PipelineCache>,
        frame_gen: u64,
    ) -> &mut BlendPass {
        let (w, h, fmt) = (self.width, self.height, self.format);
        let p = self.blend.get_or_insert_with(|| BlendPass::new(device, w, h, fmt, cache));
        p.last_used = frame_gen;
        p
    }
}
