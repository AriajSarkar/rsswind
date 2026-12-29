//! Byte- and count-bounded shared `parley` shaping cache across layout, paint, and hit-testing.

use std::collections::HashMap;
use std::sync::Arc;

use parley::{FontContext, Layout, LayoutContext};

use crate::ir::{Rect, TextOverflow, TextStyle, WhiteSpace};
use crate::layout::shared_text_key::extract_payload;
pub use crate::layout::shared_text_key::{
    CachedGlyph, CachedGlyphRun, CachedLineSpan, CachedShapedLayout, ShapeKey,
};
use crate::layout::text_layout::{PAINT_WRAP_EPSILON, resolve_text_layout_with_indent};
use crate::layout::text_metrics::{TextDirection, sanitize_dpi_scale};

/// Maximum retained bytes across all cached shaped text entries (`4 MiB`).
pub const MAX_SHAPE_CACHE_BYTES: usize = 4 * 1024 * 1024;
/// Maximum retained entry count in [`SharedTextCache`].
pub const MAX_SHAPE_CACHE_ENTRIES: usize = 2048;
/// Strings longer than this skip caching so a single huge paste cannot evict hot UI labels.
pub const MAX_SINGLE_TEXT_BYTES: usize = 256 * 1024;
/// Maximum live full `parley::Layout` instances kept for interactive caret/hit-testing reuse.
pub const MAX_ACTIVE_LAYOUT_ENTRIES: usize = 16;

struct EntrySlot {
    payload: Arc<CachedShapedLayout>,
    last_used: u64,
}

/// Byte- and count-bounded shared shaping cache (`4 MiB` / `2048` entries) with a `16`-entry
/// interactive `parley::Layout` LRU for caret/click hit-testing reuse.
pub struct SharedTextCache {
    entries: HashMap<ShapeKey, EntrySlot>,
    active_layouts: HashMap<ShapeKey, (Layout<()>, u64)>,
    total_bytes: usize,
    tick: u64,
    hits: u64,
    misses: u64,
}

impl Default for SharedTextCache {
    fn default() -> Self {
        Self::new()
    }
}

impl SharedTextCache {
    /// Creates an empty shared shaping cache.
    #[must_use]
    pub fn new() -> Self {
        Self {
            entries: HashMap::new(),
            active_layouts: HashMap::new(),
            total_bytes: 0,
            tick: 0,
            hits: 0,
            misses: 0,
        }
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    #[must_use]
    pub const fn total_bytes(&self) -> usize {
        self.total_bytes
    }

    #[must_use]
    pub const fn hits(&self) -> u64 {
        self.hits
    }

    #[must_use]
    pub const fn misses(&self) -> u64 {
        self.misses
    }

    #[must_use]
    pub fn active_layout_len(&self) -> usize {
        self.active_layouts.len()
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.active_layouts.clear();
        self.total_bytes = 0;
        self.tick = 0;
        self.hits = 0;
        self.misses = 0;
    }

    /// Returns a cached [`CachedShapedLayout`] or shapes once, extracts runs/metrics, and stores.
    #[allow(clippy::too_many_arguments)]
    pub fn get_or_shape(
        &mut self,
        font_ctx: &mut FontContext,
        layout_ctx: &mut LayoutContext<()>,
        font_epoch: u64,
        text: &str,
        style: &TextStyle,
        bounds: Rect,
        direction: TextDirection,
        scale: f32,
        text_indent: f32,
    ) -> Arc<CachedShapedLayout> {
        let eff_scale = sanitize_dpi_scale(scale);
        let wraps = matches!(
            style.white_space,
            WhiteSpace::Normal | WhiteSpace::PreWrap | WhiteSpace::PreLine
        );
        let (max_w, max_h) = if bounds.width.is_finite() {
            (
                (wraps || style.text_overflow == TextOverflow::Ellipsis).then_some(bounds.width),
                (wraps && style.text_overflow == TextOverflow::Ellipsis).then_some(bounds.height),
            )
        } else {
            (None, None)
        };
        let ellipsis = style.text_overflow == TextOverflow::Ellipsis || style.line_clamp.is_some();
        let key = ShapeKey::new(
            text,
            style,
            font_epoch,
            direction,
            eff_scale,
            text_indent,
            max_w,
            max_h,
            ellipsis,
        );
        self.tick = self.tick.saturating_add(1);
        let now = self.tick;
        if let Some(slot) = self.entries.get_mut(&key) {
            slot.last_used = now;
            self.hits = self.hits.saturating_add(1);
            return Arc::clone(&slot.payload);
        }
        self.misses = self.misses.saturating_add(1);
        let layout = resolve_text_layout_with_indent(
            font_ctx,
            layout_ctx,
            text,
            style,
            Rect {
                x: bounds.x,
                y: bounds.y,
                width: max_w.unwrap_or(f32::INFINITY),
                height: max_h.unwrap_or(f32::INFINITY),
            },
            direction,
            eff_scale,
            text_indent,
        );
        let mut payload_val = extract_payload(&key, &layout, style, eff_scale);
        if style.text_box_trim != crate::ir::TextBoxTrim::None {
            let (trim_top, trim_bottom) = crate::layout::text_wrap::compute_text_box_trim(
                &layout,
                style.text_box_trim,
                style.text_box_edge,
            );
            payload_val.metrics.height =
                (payload_val.metrics.height - (trim_top + trim_bottom) / eff_scale).max(0.0);
        }
        let payload = Arc::new(payload_val);
        if text.len() <= MAX_SINGLE_TEXT_BYTES && payload.approx_bytes <= MAX_SHAPE_CACHE_BYTES / 2
        {
            self.evict_for(payload.approx_bytes);
            self.total_bytes = self.total_bytes.saturating_add(payload.approx_bytes);
            self.entries.insert(
                key,
                EntrySlot {
                    payload: Arc::clone(&payload),
                    last_used: now,
                },
            );
        }
        payload
    }

    /// Borrows a cached full `parley::Layout` for interactive caret/click hit-testing (`<= 16`).
    #[allow(clippy::too_many_arguments)]
    pub fn get_or_build_active_layout(
        &mut self,
        font_ctx: &mut FontContext,
        layout_ctx: &mut LayoutContext<()>,
        font_epoch: u64,
        text: &str,
        style: &TextStyle,
        max_width: Option<f32>,
        direction: TextDirection,
        scale: f32,
        text_indent: f32,
    ) -> &Layout<()> {
        let eff_scale = sanitize_dpi_scale(scale);
        let key = ShapeKey::new(
            text,
            style,
            font_epoch,
            direction,
            eff_scale,
            text_indent,
            max_width,
            None,
            false,
        );
        self.tick = self.tick.saturating_add(1);
        let now = self.tick;
        if let Some((_, stamp)) = self.active_layouts.get_mut(&key) {
            *stamp = now;
            self.hits = self.hits.saturating_add(1);
        } else {
            self.misses = self.misses.saturating_add(1);
            if self.active_layouts.len() >= MAX_ACTIVE_LAYOUT_ENTRIES
                && let Some(victim) =
                    self.active_layouts.iter().min_by_key(|(_, (_, s))| *s).map(|(k, _)| k.clone())
            {
                self.active_layouts.remove(&victim);
            }
            let layout = crate::layout::text_builder::build_parley_layout_with_indent(
                font_ctx,
                layout_ctx,
                text,
                style,
                max_width,
                direction,
                eff_scale,
                PAINT_WRAP_EPSILON,
                text_indent,
            );
            self.active_layouts.insert(key.clone(), (layout, now));
        }
        &self.active_layouts[&key].0
    }

    /// Looks up a previously measured entry by key without reshaping.
    #[must_use]
    pub fn peek(&self, key: &ShapeKey) -> Option<Arc<CachedShapedLayout>> {
        self.entries.get(key).map(|s| Arc::clone(&s.payload))
    }

    /// Inserts an already-computed payload directly (used by `TextMeasurer` and `truncate_*`).
    pub fn insert_payload(&mut self, key: ShapeKey, payload: Arc<CachedShapedLayout>) {
        if key.text.len() > MAX_SINGLE_TEXT_BYTES
            || payload.approx_bytes > MAX_SHAPE_CACHE_BYTES / 2
        {
            return;
        }
        self.tick = self.tick.saturating_add(1);
        let now = self.tick;
        if let Some(prev) = self.entries.remove(&key) {
            self.total_bytes = self.total_bytes.saturating_sub(prev.payload.approx_bytes);
        }
        self.evict_for(payload.approx_bytes);
        self.total_bytes = self.total_bytes.saturating_add(payload.approx_bytes);
        self.entries.insert(
            key,
            EntrySlot {
                payload,
                last_used: now,
            },
        );
    }

    fn evict_for(&mut self, incoming: usize) {
        while (self.total_bytes.saturating_add(incoming) > MAX_SHAPE_CACHE_BYTES
            || self.entries.len() >= MAX_SHAPE_CACHE_ENTRIES)
            && !self.entries.is_empty()
        {
            let mut stamps: Vec<u64> = self.entries.values().map(|s| s.last_used).collect();
            let drop_n = (stamps.len() / 4).max(1);
            let idx = drop_n.min(stamps.len() - 1);
            stamps.select_nth_unstable(idx);
            let cutoff = stamps[idx];
            let mut freed = 0usize;
            self.entries.retain(|_, v| {
                let keep = v.last_used > cutoff;
                if !keep {
                    freed = freed.saturating_add(v.payload.approx_bytes);
                }
                keep
            });
            self.total_bytes = self.total_bytes.saturating_sub(freed);
            if freed == 0
                && let Some(k) = self.entries.keys().next().cloned()
                && let Some(rem) = self.entries.remove(&k)
            {
                self.total_bytes = self.total_bytes.saturating_sub(rem.payload.approx_bytes);
            }
        }
    }
}
