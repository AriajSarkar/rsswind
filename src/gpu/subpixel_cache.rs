//! Bounded LRU cache of rasterized `RgbSubpixelMask` GPU textures for LCD subpixel text.

use std::collections::HashMap;

use super::subpixel_gpu::upload_mask_texture;
use super::text_cache::CachedLineSpan;
use crate::ir::{Rect, TextStyle};
use crate::paint::RgbSubpixelMask;

pub(super) const MAX_SUBPIXEL_CACHE_ENTRIES: usize = 256;

pub(super) struct CachedSubpixelMask {
    _tex: wgpu::Texture,
    pub(super) view: wgpu::TextureView,
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) manual_x: f32,
    pub(super) manual_y: f32,
    pub(super) spans: Vec<CachedLineSpan>,
    last_used: u64,
}

#[derive(Default)]
pub(super) struct GpuSubpixelCache {
    entries: HashMap<u64, CachedSubpixelMask>,
    tick: u64,
}

impl GpuSubpixelCache {
    pub(super) fn clear(&mut self) {
        self.entries.clear();
    }

    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.entries.len()
    }

    pub(super) fn get(&mut self, key: u64) -> Option<&CachedSubpixelMask> {
        self.tick = self.tick.saturating_add(1);
        let now = self.tick;
        let entry = self.entries.get_mut(&key)?;
        entry.last_used = now;
        Some(entry)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn insert_mask(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        key: u64,
        mask: &RgbSubpixelMask,
        manual_x: f32,
        manual_y: f32,
        spans: Vec<CachedLineSpan>,
    ) {
        let (tex, view) = upload_mask_texture(device, queue, mask);
        if self.entries.len() >= MAX_SUBPIXEL_CACHE_ENTRIES
            && let Some(victim) =
                self.entries.iter().min_by_key(|(_, v)| v.last_used).map(|(k, _)| *k)
        {
            self.entries.remove(&victim);
        }
        self.tick = self.tick.saturating_add(1);
        self.entries.insert(
            key,
            CachedSubpixelMask {
                _tex: tex,
                view,
                width: mask.width,
                height: mask.height,
                manual_x,
                manual_y,
                spans,
                last_used: self.tick,
            },
        );
    }
}

pub(super) fn subpixel_key(text: &str, style: &TextStyle, bounds: Rect, scale: f32) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (text, style.font_size.to_bits(), style.font_weight, style.italic, &style.font_family)
        .hash(&mut h);
    (
        style.font_stretch_pct.to_bits(),
        style.letter_spacing.to_bits(),
        style.line_height.map(f32::to_bits),
        style.text_align,
        style.white_space,
    )
        .hash(&mut h);
    (style.text_transform, bounds.width.to_bits(), bounds.height.to_bits(), scale.to_bits())
        .hash(&mut h);
    h.finish()
}
