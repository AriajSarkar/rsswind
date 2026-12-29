//! Rich text measurement and shaping bridge backed by `parley` and [`SharedTextCache`].

use parley::{FontContext, LayoutContext};

use crate::ir::{Rect, TextOverflow, TextStyle};
pub use crate::layout::shared_text_cache::{
    CachedGlyph, CachedGlyphRun, CachedLineSpan, CachedShapedLayout, MAX_ACTIVE_LAYOUT_ENTRIES,
    MAX_SHAPE_CACHE_BYTES, MAX_SHAPE_CACHE_ENTRIES, MAX_SINGLE_TEXT_BYTES, ShapeKey,
    SharedTextCache,
};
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
pub use crate::layout::text_wrap::{apply_hyphens, format_list_marker, pixel_to_byte_offset};

/// Maximum number of cached [`TextMetrics`] entries retained by [`TextMeasurer`].
pub const MAX_TEXT_MEASURE_ENTRIES: usize = MAX_SHAPE_CACHE_ENTRIES;

/// Reusable `parley` font/layout contexts with bounded shared shaping cache and DPI scaling.
pub struct TextMeasurer {
    pub(super) font_ctx: FontContext,
    pub(super) layout_ctx: LayoutContext<()>,
    pub(super) shared_cache: SharedTextCache,
    pub(super) font_epoch: u64,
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
            shared_cache: SharedTextCache::new(),
            font_epoch: 0,
            dpi_scale: 1.0,
        }
    }

    /// Sets the fractional DPI scale factor, clamped to `0.5..=4.0`.
    pub fn set_dpi_scale(&mut self, scale: f32) {
        self.dpi_scale = sanitize_dpi_scale(scale);
    }

    /// Returns the currently configured DPI scale factor.
    #[must_use]
    pub const fn dpi_scale(&self) -> f32 {
        self.dpi_scale
    }

    /// Returns the monotonic font registration epoch.
    #[must_use]
    pub const fn font_epoch(&self) -> u64 {
        self.font_epoch
    }
    /// Returns a reference to the bounded [`SharedTextCache`].
    #[must_use]
    pub const fn shared_cache(&self) -> &SharedTextCache {
        &self.shared_cache
    }
    /// Returns a mutable reference to the bounded [`SharedTextCache`].
    #[must_use]
    pub const fn shared_cache_mut(&mut self) -> &mut SharedTextCache {
        &mut self.shared_cache
    }
    /// Returns total cached measurement hits since construction or last reset.
    #[must_use]
    pub const fn cache_hits(&self) -> u64 {
        self.shared_cache.hits()
    }
    /// Returns total cached measurement misses since construction or last reset.
    #[must_use]
    pub const fn cache_misses(&self) -> u64 {
        self.shared_cache.misses()
    }
    /// Returns the number of cached entries currently retained.
    #[must_use]
    pub fn cache_len(&self) -> usize {
        self.shared_cache.len()
    }
    /// Clears the measurement cache and resets hit/miss counters.
    pub fn clear_cache(&mut self) {
        self.shared_cache.clear();
    }

    /// Moves a UTF-8 byte cursor one visual grapheme cluster or word using the active layout LRU.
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
        if text.is_empty() {
            return 0;
        }
        let layout = self.shared_cache.get_or_build_active_layout(
            &mut self.font_ctx,
            &mut self.layout_ctx,
            self.font_epoch,
            text,
            style,
            max_width,
            direction,
            self.dpi_scale,
            0.0,
        );
        crate::layout::text_wrap::move_cursor_in_layout(layout, text, byte_index, forward, by_word)
    }

    /// Returns the UTF-8 byte offset nearest logical point `(x, y)` using the active layout LRU.
    pub fn pixel_to_byte_offset(
        &mut self,
        text: &str,
        style: &TextStyle,
        max_width: Option<f32>,
        x: f32,
        y: f32,
    ) -> usize {
        if text.is_empty() {
            return 0;
        }
        let scale = self.dpi_scale;
        let layout = self.shared_cache.get_or_build_active_layout(
            &mut self.font_ctx,
            &mut self.layout_ctx,
            self.font_epoch,
            text,
            style,
            max_width,
            TextDirection::Auto,
            scale,
            0.0,
        );
        crate::layout::text_wrap::point_to_byte_in_layout(layout, text, x, y, scale)
    }

    /// Computes logical input caret and selection rectangles reusing the active layout LRU.
    #[allow(clippy::too_many_arguments)]
    pub fn measure_input_caret_and_selection(
        &mut self,
        text: &str,
        style: &TextStyle,
        content_bounds: Rect,
        caret_byte: usize,
        selection: Option<(usize, usize)>,
    ) -> (Option<Rect>, Vec<Rect>) {
        if text.is_empty() || content_bounds.width <= 0.0 || content_bounds.height <= 0.0 {
            return measure_input_caret_and_selection(
                &mut self.font_ctx,
                &mut self.layout_ctx,
                text,
                style,
                content_bounds,
                caret_byte,
                selection,
                self.dpi_scale,
            );
        }
        let scale = self.dpi_scale;
        let layout = self.shared_cache.get_or_build_active_layout(
            &mut self.font_ctx,
            &mut self.layout_ctx,
            self.font_epoch,
            text,
            style,
            Some(content_bounds.width),
            TextDirection::Auto,
            scale,
            0.0,
        );
        crate::layout::text_layout::caret_and_selection_in_layout(
            layout,
            text,
            style,
            content_bounds,
            caret_byte,
            selection,
            scale,
        )
    }

    /// Registers custom/icon font bytes, bumps `font_epoch`, and clears cached measurements.
    pub fn register_font_bytes(&mut self, bytes: Vec<u8>) -> usize {
        let count = register_font_bytes(&mut self.font_ctx, bytes);
        if count > 0 {
            self.font_epoch = self.font_epoch.saturating_add(1);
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

    /// Measures text with byte-bounded caching via [`SharedTextCache`].
    pub fn measure_cached(
        &mut self,
        text: &str,
        style: &TextStyle,
        max_advance: Option<f32>,
        direction: TextDirection,
    ) -> TextMetrics {
        self.measure_cached_with_indent(text, style, max_advance, direction, 0.0)
    }

    /// Measures text honoring `text_indent` through [`SharedTextCache`] (never bypasses cache).
    pub fn measure_cached_with_indent(
        &mut self,
        text: &str,
        style: &TextStyle,
        max_advance: Option<f32>,
        direction: TextDirection,
        text_indent: f32,
    ) -> TextMetrics {
        let scale = self.dpi_scale;
        if text.is_empty() {
            return TextMetrics {
                scale,
                ..TextMetrics::default()
            };
        }
        let eff_indent = if text_indent.is_finite() {
            text_indent
        } else {
            0.0
        };
        let mut eff_style = style.clone();
        eff_style.text_overflow = TextOverflow::Clip;
        eff_style.line_clamp = None;
        let payload = self.shared_cache.get_or_shape(
            &mut self.font_ctx,
            &mut self.layout_ctx,
            self.font_epoch,
            text,
            &eff_style,
            Rect {
                x: 0.0,
                y: 0.0,
                width: max_advance.unwrap_or(f32::INFINITY),
                height: f32::INFINITY,
            },
            direction,
            scale,
            eff_indent,
        );
        payload.metrics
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
