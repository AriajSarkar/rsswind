//! `GpuRenderer` lifecycle helpers: idle trimming, reset/shrink, cache flush, and offscreen pool.

use vello_gpu::TextureBindings;

use super::readback::{OffscreenTarget, create_offscreen_target};
use super::renderer::GpuRenderer;
use crate::error::Result;

impl GpuRenderer {
    /// Releases scratch passes, pooled targets, and cached textures idle past frame thresholds.
    pub fn trim_idle(&mut self) {
        self.image_cache
            .evict_idle(self.frame_gen, super::image_cache::IMAGE_IDLE_EVICT_FRAMES);
        if self.image_cache.take_evicted() {
            self.cached_bindings = TextureBindings::new();
            self.bound_ids.clear();
        }
        if let Some(bd) = self.backdrop.as_mut() {
            bd.trim_idle(&self.device, self.frame_gen, 120, 300);
        }
    }

    /// Resets `vello_gpu` internal pools and drops idle scratch allocations to reclaim VRAM.
    pub fn reset_and_shrink(&mut self) {
        self.renderer.reset_and_shrink(&mut self.resources);
        self.scene = None;
        self.offscreen_target = None;
        self.backdrop = None;
        self.image_cache.evict_idle(self.frame_gen.saturating_add(1), 0);
        self.cached_bindings = TextureBindings::new();
        self.bound_ids.clear();
    }

    /// Persists the active `wgpu::PipelineCache` only when marked dirty.
    ///
    /// # Errors
    ///
    /// Returns [`crate::error::RsswindError::Gpu`] if saving fails.
    pub fn flush_pipeline_cache_if_dirty(&mut self) -> Result<()> {
        if self.pipeline_cache_dirty {
            self.save_pipeline_cache()?;
            self.pipeline_cache_dirty = false;
        }
        Ok(())
    }

    pub(crate) fn mark_pipeline_cache_dirty(&mut self) {
        self.pipeline_cache_dirty = true;
    }

    pub(crate) fn take_or_create_offscreen_target(
        &mut self,
        width: u32,
        height: u32,
    ) -> Result<OffscreenTarget> {
        if let Some(t) = self.offscreen_target.take()
            && t.size.width == width
            && t.size.height == height
        {
            return Ok(t);
        }
        create_offscreen_target(&self.device, width, height)
    }
}
