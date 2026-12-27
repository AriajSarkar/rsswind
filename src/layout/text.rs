//! Rich text measurement and shaping bridge backed by `parley`.

use std::collections::HashMap;

use parley::{FontContext, LayoutContext};

use crate::ir::TextStyle;
pub use crate::layout::text_builder::{
    build_parley_layout, build_parley_layout_with_indent, register_font_bytes,
};
pub use crate::layout::text_layout::{
    PAINT_WRAP_EPSILON, measure_input_caret_and_selection, resolve_text_layout,
    resolve_text_layout_with_indent,
};
pub use crate::layout::text_metrics::{
    TextDirection, TextMetrics, apply_text_transform, compute_half_leading, expand_tabs,
    sanitize_dpi_scale,
};
use crate::layout::text_metrics::{TextMeasureKey, extract_metrics};
pub use crate::layout::text_wrap::{apply_hyphens, format_list_marker, pixel_to_byte_offset};

/// Maximum number of cached [`TextMetrics`] entries retained by [`TextMeasurer`].
pub const MAX_TEXT_MEASURE_ENTRIES: usize = 2048;

/// Reusable `parley` font/layout contexts with bounded LRU measurement caching and DPI scaling.
pub struct TextMeasurer {
    pub(super) font_ctx: FontContext,
    pub(super) layout_ctx: LayoutContext<()>,
    cache: HashMap<TextMeasureKey, (TextMetrics, u64)>,
    cache_clock: u64,
    cache_hits: u64,
    cache_misses: u64,
    pub(super) dpi_scale: f32,
}

impl Default for TextMeasurer {
    fn default() -> Self {
        Self::new()
    }
}

impl TextMeasurer {
    /// Creates a new `TextMeasurer` using system font discovery at `1.0x` DPI scale.
    #[must_use]
    pub fn new() -> Self {
        Self {
            font_ctx: FontContext::new(),
            layout_ctx: LayoutContext::new(),
            cache: HashMap::new(),
            cache_clock: 0,
            cache_hits: 0,
            cache_misses: 0,
            dpi_scale: 1.0,
        }
    }

    /// Sets the fractional DPI scale factor, clamped to `0.5..=4.0`.
    ///
    /// Invalid (non-finite or non-positive) values fall back to `1.0`.
    pub fn set_dpi_scale(&mut self, scale: f32) {
        self.dpi_scale = sanitize_dpi_scale(scale);
    }

    /// Returns the currently configured DPI scale factor.
    #[must_use]
    pub const fn dpi_scale(&self) -> f32 {
        self.dpi_scale
    }

    /// Returns total cached measurement hits since construction or last reset.
    #[must_use]
    pub const fn cache_hits(&self) -> u64 {
        self.cache_hits
    }

    /// Returns total cached measurement misses since construction or last reset.
    #[must_use]
    pub const fn cache_misses(&self) -> u64 {
        self.cache_misses
    }

    /// Returns the number of cached entries currently retained.
    #[must_use]
    pub fn cache_len(&self) -> usize {
        self.cache.len()
    }

    /// Clears the measurement cache and resets hit/miss counters.
    pub fn clear_cache(&mut self) {
        self.cache.clear();
        self.cache_clock = 0;
        self.cache_hits = 0;
        self.cache_misses = 0;
    }

    /// Moves a UTF-8 byte cursor one visual grapheme cluster or word using `parley`.
    #[allow(clippy::too_many_arguments)]
    pub fn move_cursor_visual(
        &mut self,
        text: &str,
        style: &TextStyle,
        max_width: Option<f32>,
        direction: TextDirection,
        byte_index: usize,
        forward: bool,
        by_word: bool,
    ) -> usize {
        crate::layout::text_wrap::move_cursor_visual(
            &mut self.font_ctx,
            &mut self.layout_ctx,
            text,
            style,
            max_width,
            direction,
            self.dpi_scale,
            byte_index,
            forward,
            by_word,
        )
    }

    /// Returns the UTF-8 byte offset nearest logical point `(x, y)` inside `max_width` text.
    pub fn pixel_to_byte_offset(
        &mut self,
        text: &str,
        style: &TextStyle,
        max_width: Option<f32>,
        x: f32,
        y: f32,
    ) -> usize {
        crate::layout::text_wrap::pixel_to_byte_offset(
            &mut self.font_ctx,
            &mut self.layout_ctx,
            text,
            style,
            max_width,
            x,
            y,
            TextDirection::Auto,
            self.dpi_scale,
        )
    }

    /// Computes logical input caret and selection rectangles using `parley` cluster geometry.
    #[allow(clippy::too_many_arguments)]
    pub fn measure_input_caret_and_selection(
        &mut self,
        text: &str,
        style: &TextStyle,
        content_bounds: crate::ir::Rect,
        caret_byte: usize,
        selection: Option<(usize, usize)>,
    ) -> (Option<crate::ir::Rect>, Vec<crate::ir::Rect>) {
        crate::layout::text_layout::measure_input_caret_and_selection(
            &mut self.font_ctx,
            &mut self.layout_ctx,
            text,
            style,
            content_bounds,
            caret_byte,
            selection,
            self.dpi_scale,
        )
    }

    /// Registers custom/icon font bytes (TTF/OTF/TTC) into the underlying `parley::FontContext`
    /// and clears cached measurements so newly registered faces take effect immediately.
    pub fn register_font_bytes(&mut self, bytes: Vec<u8>) -> usize {
        let count = register_font_bytes(&mut self.font_ctx, bytes);
        if count > 0 {
            self.clear_cache();
        }
        count
    }

    /// Builds and line-breaks a full `parley::Layout` in scaled physical coordinates.
    pub fn build_layout(
        &mut self,
        text: &str,
        style: &TextStyle,
        max_advance: Option<f32>,
        direction: TextDirection,
    ) -> parley::Layout<()> {
        build_parley_layout(
            &mut self.font_ctx,
            &mut self.layout_ctx,
            text,
            style,
            max_advance,
            direction,
            self.dpi_scale,
            0.0,
        )
    }

    /// Measures text with full caching across identical text/style/constraint/DPI keys.
    pub fn measure_cached(
        &mut self,
        text: &str,
        style: &TextStyle,
        max_advance: Option<f32>,
        direction: TextDirection,
    ) -> TextMetrics {
        let scale = self.dpi_scale;
        if text.is_empty() {
            return TextMetrics {
                scale,
                ..TextMetrics::default()
            };
        }
        let key = TextMeasureKey::new(text, style, max_advance, direction, scale);
        self.cache_clock = self.cache_clock.saturating_add(1);
        let stamp = self.cache_clock;
        if let Some((cached, last_used)) = self.cache.get_mut(&key) {
            *last_used = stamp;
            self.cache_hits = self.cache_hits.saturating_add(1);
            return *cached;
        }
        self.cache_misses = self.cache_misses.saturating_add(1);
        let layout = self.build_layout(text, style, max_advance, direction);
        let mut metrics = extract_metrics(&layout, style.line_height, scale);
        if style.text_box_trim != crate::ir::TextBoxTrim::None {
            let (trim_top, trim_bottom) = crate::layout::text_wrap::compute_text_box_trim(
                &layout,
                style.text_box_trim,
                style.text_box_edge,
            );
            metrics.height = (metrics.height - (trim_top + trim_bottom) / scale).max(0.0);
        }
        if self.cache.len() >= MAX_TEXT_MEASURE_ENTRIES {
            self.evict_oldest_quarter();
        }
        self.cache.insert(key, (metrics, stamp));
        metrics
    }

    fn evict_oldest_quarter(&mut self) {
        let drop_count = self.cache.len() / 4;
        if drop_count == 0 {
            return;
        }
        let mut stamps: Vec<u64> = self.cache.values().map(|&(_, s)| s).collect();
        stamps.sort_unstable();
        let cutoff = stamps[drop_count.min(stamps.len() - 1)];
        self.cache.retain(|_, &mut (_, s)| s > cutoff);
        if self.cache.len() >= MAX_TEXT_MEASURE_ENTRIES {
            let overflow = self.cache.len().saturating_sub(MAX_TEXT_MEASURE_ENTRIES - 1);
            let stale: Vec<TextMeasureKey> = self.cache.keys().take(overflow).cloned().collect();
            for key in stale {
                self.cache.remove(&key);
            }
        }
    }

    /// Returns `(width, height)` in logical pixels via [`Self::measure_cached`].
    pub fn measure_size(
        &mut self,
        text: &str,
        style: &TextStyle,
        max_advance: Option<f32>,
    ) -> (f32, f32) {
        let metrics = self.measure_cached(text, style, max_advance, TextDirection::Auto);
        (metrics.width, metrics.height)
    }
}
