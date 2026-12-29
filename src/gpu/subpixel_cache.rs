//! Byte- and count-bounded LRU cache of rasterized `RgbSubpixelMask` GPU textures.

use std::collections::HashMap;

use super::subpixel_gpu::upload_mask_texture;
use super::text_cache::CachedLineSpan;
use crate::ir::{Rect, TextAlign, TextStyle, TextTransform, WhiteSpace};
use crate::paint::RgbSubpixelMask;

pub(super) const MAX_SUBPIXEL_CACHE_ENTRIES: usize = 256;
pub(super) const MAX_SUBPIXEL_CACHE_BYTES: usize = 4 * 1024 * 1024;
pub(super) const MAX_SUBPIXEL_ENTRY_BYTES: usize = 1024 * 1024;

/// Collision-safe cache key capturing exact text, font styling, bounds, and scale.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) struct SubpixelCacheKey {
    text: String,
    font_family: Option<String>,
    font_size_bits: u32,
    font_weight: u16,
    italic: bool,
    stretch_bits: u32,
    letter_spacing_bits: u32,
    line_height_bits: Option<u32>,
    text_align: TextAlign,
    white_space: WhiteSpace,
    text_transform: TextTransform,
    bounds_w_bits: u32,
    bounds_h_bits: u32,
    scale_bits: u32,
}

impl SubpixelCacheKey {
    pub(super) fn new(text: &str, style: &TextStyle, bounds: Rect, scale: f32) -> Self {
        Self {
            text: text.to_owned(),
            font_family: style.font_family.clone(),
            font_size_bits: style.font_size.to_bits(),
            font_weight: style.font_weight,
            italic: style.italic,
            stretch_bits: style.font_stretch_pct.to_bits(),
            letter_spacing_bits: style.letter_spacing.to_bits(),
            line_height_bits: style.line_height.map(f32::to_bits),
            text_align: style.text_align,
            white_space: style.white_space,
            text_transform: style.text_transform,
            bounds_w_bits: bounds.width.to_bits(),
            bounds_h_bits: bounds.height.to_bits(),
            scale_bits: scale.to_bits(),
        }
    }
}

pub(super) struct CachedSubpixelMask {
    _tex: wgpu::Texture,
    pub(super) view: wgpu::TextureView,
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) manual_x: f32,
    pub(super) manual_y: f32,
    pub(super) spans: Vec<CachedLineSpan>,
    bytes: usize,
    last_frame: u64,
    last_used: u64,
}

#[derive(Default)]
pub(super) struct GpuSubpixelCache {
    entries: HashMap<SubpixelCacheKey, CachedSubpixelMask>,
    total_bytes: usize,
    tick: u64,
}

impl GpuSubpixelCache {
    pub(super) fn clear(&mut self) {
        self.entries.clear();
        self.total_bytes = 0;
    }

    pub(super) fn evict_idle(&mut self, frame_gen: u64, idle_frames: u64) {
        let mut freed = 0usize;
        self.entries.retain(|_, v| {
            let keep = frame_gen.saturating_sub(v.last_frame) < idle_frames;
            if !keep {
                freed = freed.saturating_add(v.bytes);
            }
            keep
        });
        self.total_bytes = self.total_bytes.saturating_sub(freed);
    }

    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.entries.len()
    }

    #[cfg(test)]
    pub(super) fn total_bytes(&self) -> usize {
        self.total_bytes
    }

    pub(super) fn get(
        &mut self,
        key: &SubpixelCacheKey,
        frame_gen: u64,
    ) -> Option<&CachedSubpixelMask> {
        self.tick = self.tick.saturating_add(1);
        let now = self.tick;
        let entry = self.entries.get_mut(key)?;
        entry.last_used = now;
        entry.last_frame = frame_gen;
        Some(entry)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn insert_mask(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        key: SubpixelCacheKey,
        mask: &RgbSubpixelMask,
        manual_x: f32,
        manual_y: f32,
        spans: Vec<CachedLineSpan>,
        frame_gen: u64,
    ) -> Option<(wgpu::Texture, wgpu::TextureView)> {
        let bytes = usize::try_from(mask.width)
            .ok()?
            .checked_mul(usize::try_from(mask.height).ok()?)?
            .checked_mul(4)?;
        let (tex, view) = upload_mask_texture(device, queue, mask);
        if bytes > MAX_SUBPIXEL_ENTRY_BYTES {
            return Some((tex, view));
        }
        while (self.total_bytes.saturating_add(bytes) > MAX_SUBPIXEL_CACHE_BYTES
            || self.entries.len() >= MAX_SUBPIXEL_CACHE_ENTRIES)
            && !self.entries.is_empty()
        {
            let Some(victim) =
                self.entries.iter().min_by_key(|(_, v)| v.last_used).map(|(k, _)| k.clone())
            else {
                break;
            };
            if let Some(removed) = self.entries.remove(&victim) {
                self.total_bytes = self.total_bytes.saturating_sub(removed.bytes);
            }
        }
        self.tick = self.tick.saturating_add(1);
        if let Some(prev) = self.entries.insert(
            key,
            CachedSubpixelMask {
                _tex: tex.clone(),
                view: view.clone(),
                width: mask.width,
                height: mask.height,
                manual_x,
                manual_y,
                spans,
                bytes,
                last_frame: frame_gen,
                last_used: self.tick,
            },
        ) {
            self.total_bytes = self.total_bytes.saturating_sub(prev.bytes);
        }
        self.total_bytes = self.total_bytes.saturating_add(bytes);
        Some((tex, view))
    }
}
