//! Byte- and count-bounded LRU cache of shaped `parley` glyph runs for `vello_gpu` text encoding.

use std::collections::{HashMap, VecDeque};

use parley::{FontContext, FontData, Layout, LayoutContext, PositionedLayoutItem};

use crate::ir::{
    OverflowWrap, Rect, TextAlign, TextBoxEdge, TextBoxTrim, TextOverflow, TextStyle,
    TextTransform, TextWrap, WhiteSpace, WordBreak,
};
use crate::layout::text::{TextDirection, resolve_text_layout};

pub(crate) const MAX_TEXT_CACHE_ENTRIES: usize = 1024;
pub(crate) const MAX_TEXT_CACHE_BYTES: usize = 4 * 1024 * 1024;

/// Shaped glyph run copied out of a `parley::Layout` for fast reuse across frames.
pub(crate) struct CachedGlyphRun {
    pub(crate) font: FontData,
    pub(crate) font_size: f32,
    pub(crate) coords: Vec<i16>,
    pub(crate) skew: Option<f32>,
    pub(crate) glyphs: Vec<vello_cpu::Glyph>,
}

/// Per-line geometry retained for GPU `text-decoration` strokes.
#[derive(Clone, Copy)]
pub(crate) struct CachedLineSpan {
    pub(crate) x0: f32,
    pub(crate) x1: f32,
    pub(crate) baseline: f32,
    pub(crate) line_h: f32,
    pub(crate) underline_size: f32,
    pub(crate) underline_offset: f32,
}

/// Cached shaped text layout measured in logical pixels plus effective `parley` scale.
pub(crate) struct CachedTextLayout {
    pub(crate) layout_w: f32,
    pub(crate) layout_h: f32,
    pub(crate) line_count: usize,
    pub(crate) eff_scale: f32,
    pub(crate) runs: Vec<CachedGlyphRun>,
    pub(crate) line_spans: Vec<CachedLineSpan>,
    est_bytes: usize,
    last_used: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
struct TextCacheKey {
    text: String,
    font_size_bits: u32,
    line_height_bits: Option<u32>,
    font_weight: u16,
    italic: bool,
    font_family: Option<String>,
    letter_spacing_bits: u32,
    tab_size_bits: u32,
    overflow_wrap: OverflowWrap,
    white_space: WhiteSpace,
    text_overflow: TextOverflow,
    text_align: TextAlign,
    text_wrap: TextWrap,
    text_box_trim: TextBoxTrim,
    text_box_edge: TextBoxEdge,
    text_transform: TextTransform,
    word_break: WordBreak,
    line_clamp: Option<u16>,
    features: Vec<([u8; 4], u32)>,
    scale_bits: u32,
    max_width_bits: Option<u32>,
    max_height_bits: Option<u32>,
}

impl TextCacheKey {
    fn est_bytes(&self) -> usize {
        self.text.len()
            + self.font_family.as_ref().map_or(0, String::len)
            + self.features.len() * 8
            + size_of::<Self>()
    }

    fn fill_from(&mut self, text: &str, style: &TextStyle, bounds: Rect, scale: f32) {
        self.text.clear();
        self.text.push_str(text);
        self.font_size_bits = norm_f32_bits(style.font_size);
        self.line_height_bits = style.line_height.map(norm_f32_bits);
        self.font_weight = style.font_weight;
        self.italic = style.italic;
        match (&mut self.font_family, style.font_family.as_deref()) {
            (Some(dst), Some(src)) => {
                dst.clear();
                dst.push_str(src);
            }
            (slot, src) => *slot = src.map(ToOwned::to_owned),
        }
        self.letter_spacing_bits = norm_f32_bits(style.letter_spacing);
        self.tab_size_bits = norm_f32_bits(style.tab_size);
        self.overflow_wrap = style.overflow_wrap;
        self.white_space = style.white_space;
        self.text_overflow = style.text_overflow;
        self.text_align = style.text_align;
        self.text_wrap = style.text_wrap;
        self.text_box_trim = style.text_box_trim;
        self.text_box_edge = style.text_box_edge;
        self.text_transform = style.text_transform;
        self.word_break = style.word_break;
        self.line_clamp = style.line_clamp;
        self.features.clear();
        self.features.extend_from_slice(&style.features);
        self.scale_bits = norm_f32_bits(scale);
        let wraps = matches!(
            style.white_space,
            WhiteSpace::Normal | WhiteSpace::PreWrap | WhiteSpace::PreLine
        );
        let uses_width = wraps || style.text_overflow == TextOverflow::Ellipsis;
        let uses_height = wraps && style.text_overflow == TextOverflow::Ellipsis;
        self.max_width_bits = uses_width.then(|| norm_f32_bits(bounds.width));
        self.max_height_bits = uses_height.then(|| norm_f32_bits(bounds.height));
    }
}

/// Bounded LRU glyph-run cache keyed by text, font styling, scale, and wrapping constraints.
#[derive(Default)]
pub(crate) struct GpuTextCache {
    entries: HashMap<TextCacheKey, CachedTextLayout>,
    lru: VecDeque<(TextCacheKey, u64)>,
    total_bytes: usize,
    scratch: TextCacheKey,
    tick: u64,
    #[cfg(test)]
    hits: u64,
    #[cfg(test)]
    misses: u64,
}

impl GpuTextCache {
    /// Clears all cached shaped runs (required after new font faces are registered).
    pub(crate) fn clear(&mut self) {
        self.entries.clear();
        self.lru.clear();
        self.total_bytes = 0;
    }

    #[cfg(test)]
    pub(crate) fn stats(&self) -> (usize, u64, u64) {
        (self.entries.len(), self.hits, self.misses)
    }

    #[cfg(test)]
    pub(crate) fn total_bytes(&self) -> usize {
        self.total_bytes
    }

    /// Returns a cached glyph layout for `(text, style, bounds, scale)`, shaping only on miss.
    pub(crate) fn get_or_shape(
        &mut self,
        font_ctx: &mut FontContext,
        layout_ctx: &mut LayoutContext<()>,
        text: &str,
        style: &TextStyle,
        bounds: Rect,
        scale: f32,
    ) -> Option<&CachedTextLayout> {
        self.tick = self.tick.saturating_add(1);
        let now = self.tick;
        self.scratch.fill_from(text, style, bounds, scale);
        let is_hit = self.entries.contains_key(&self.scratch);
        if is_hit {
            #[cfg(test)]
            {
                self.hits = self.hits.saturating_add(1);
            }
        } else {
            #[cfg(test)]
            {
                self.misses = self.misses.saturating_add(1);
            }
            let layout = resolve_text_layout(
                font_ctx,
                layout_ctx,
                text,
                style,
                bounds,
                TextDirection::Auto,
                scale,
            );
            let mut cached = extract_cached_layout(&layout, now);
            let key = self.scratch.clone();
            cached.est_bytes = cached.est_bytes.saturating_add(key.est_bytes());
            if cached.est_bytes > MAX_TEXT_CACHE_BYTES {
                return None;
            }
            self.evict_for_budget(cached.est_bytes);
            self.total_bytes = self.total_bytes.saturating_add(cached.est_bytes);
            self.entries.insert(key.clone(), cached);
            self.lru.push_back((key, now));
        }
        if is_hit {
            if let Some(entry) = self.entries.get_mut(&self.scratch) {
                entry.last_used = now;
            }
            self.lru.push_back((self.scratch.clone(), now));
            self.compact_lru();
        }
        self.entries.get(&self.scratch)
    }

    fn evict_for_budget(&mut self, incoming_bytes: usize) {
        while self.entries.len() >= MAX_TEXT_CACHE_ENTRIES
            || self.total_bytes.saturating_add(incoming_bytes) > MAX_TEXT_CACHE_BYTES
        {
            let Some((key, stamp)) = self.lru.pop_front() else {
                break;
            };
            if self.entries.get(&key).is_some_and(|e| e.last_used == stamp)
                && let Some(removed) = self.entries.remove(&key)
            {
                self.total_bytes = self.total_bytes.saturating_sub(removed.est_bytes);
            }
        }
        self.compact_lru();
    }

    fn compact_lru(&mut self) {
        if self.lru.len() > MAX_TEXT_CACHE_ENTRIES.saturating_mul(4) {
            self.lru
                .retain(|(k, stamp)| self.entries.get(k).is_some_and(|e| e.last_used == *stamp));
        }
    }
}

fn norm_f32_bits(value: f32) -> u32 {
    if value == 0.0 {
        0.0_f32.to_bits()
    } else {
        value.to_bits()
    }
}

fn extract_cached_layout(layout: &Layout<()>, last_used: u64) -> CachedTextLayout {
    let eff_scale = if layout.scale().is_finite() && layout.scale() > 0.0 {
        layout.scale()
    } else {
        1.0
    };
    let (inv, mut line_count, mut runs, mut line_spans) =
        (1.0 / eff_scale, 0usize, Vec::new(), Vec::new());
    let mut est_bytes = size_of::<CachedTextLayout>();
    for line in layout.lines() {
        let lm = line.metrics();
        let fm = line.runs().next().map(|r| *r.font_metrics());
        line_spans.push(CachedLineSpan {
            x0: lm.offset * inv,
            x1: (lm.offset + lm.advance) * inv,
            baseline: lm.baseline * inv,
            line_h: lm.line_height * inv,
            underline_size: fm.map_or(0.0, |m| m.underline_size * inv),
            underline_offset: fm.map_or(0.0, |m| -m.underline_offset * inv),
        });
        est_bytes = est_bytes.saturating_add(size_of::<CachedLineSpan>());
        line_count = line_count.saturating_add(1);
        for item in line.items() {
            let PositionedLayoutItem::GlyphRun(run) = item else {
                continue;
            };
            let run_ref = run.run();
            let coords: Vec<i16> =
                run_ref.normalized_coords().iter().map(|c| c.to_bits()).collect();
            let glyphs: Vec<vello_cpu::Glyph> = run
                .positioned_glyphs()
                .map(|g| vello_cpu::Glyph {
                    id: g.id,
                    x: g.x,
                    y: g.y,
                })
                .collect();
            est_bytes = est_bytes
                .saturating_add(size_of::<CachedGlyphRun>())
                .saturating_add(coords.len().saturating_mul(size_of::<i16>()))
                .saturating_add(glyphs.len().saturating_mul(size_of::<vello_cpu::Glyph>()));
            runs.push(CachedGlyphRun {
                font: run_ref.font().clone(),
                font_size: run_ref.font_size(),
                coords,
                skew: run_ref.synthesis().skew(),
                glyphs,
            });
        }
    }
    CachedTextLayout {
        layout_w: layout.width() * inv,
        layout_h: layout.height() * inv,
        line_count,
        eff_scale,
        runs,
        line_spans,
        est_bytes,
        last_used,
    }
}
