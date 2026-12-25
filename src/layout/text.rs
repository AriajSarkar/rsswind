//! Rich text measurement and shaping bridge backed by `parley`.

use std::borrow::Cow;
use std::collections::HashMap;

use parley::fontique::Blob;
use parley::{
    AlignmentOptions, FontContext, FontFamily, FontFeatures, FontStyle, FontWeight, Layout,
    LayoutContext, LineHeight, StyleProperty,
};

use crate::ir::{TextStyle, WhiteSpace};
pub use crate::layout::text_layout::{
    PAINT_WRAP_EPSILON, measure_input_caret_and_selection, resolve_text_layout,
};
pub use crate::layout::text_metrics::{
    TextDirection, TextMetrics, compute_half_leading, expand_tabs, sanitize_dpi_scale,
};
use crate::layout::text_metrics::{
    TextMeasureKey, build_font_features, extract_metrics, map_alignment, map_overflow_wrap,
};

/// Maximum number of cached [`TextMetrics`] entries retained by [`TextMeasurer`].
pub const MAX_TEXT_MEASURE_ENTRIES: usize = 2048;

/// Reusable `parley` font/layout contexts with bounded LRU measurement caching and DPI scaling.
pub struct TextMeasurer {
    font_ctx: FontContext,
    layout_ctx: LayoutContext<()>,
    cache: HashMap<TextMeasureKey, (TextMetrics, u64)>,
    cache_clock: u64,
    cache_hits: u64,
    cache_misses: u64,
    dpi_scale: f32,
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
    ) -> Layout<()> {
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
        let metrics = extract_metrics(&layout, style.line_height, scale);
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

/// Registers raw font bytes (TTF/OTF/TTC) into a `parley::FontContext`, returning the number of
/// registered font faces.
pub fn register_font_bytes(font_ctx: &mut FontContext, bytes: Vec<u8>) -> usize {
    if bytes.is_empty() {
        return 0;
    }
    let registered = font_ctx.collection.register_fonts(Blob::from(bytes), None);
    registered.iter().map(|(_, faces)| faces.len()).sum()
}

/// Shared `parley` shaping and line-breaking builder used identically by layout and paint.
#[allow(clippy::too_many_arguments)]
pub fn build_parley_layout(
    font_ctx: &mut FontContext,
    layout_ctx: &mut LayoutContext<()>,
    text: &str,
    style: &TextStyle,
    max_advance: Option<f32>,
    direction: TextDirection,
    scale: f32,
    paint_slack: f32,
) -> Layout<()> {
    let eff_scale = sanitize_dpi_scale(scale);
    let expanded = expand_tabs(text, style.tab_size);
    let owned_features = build_font_features(&style.features);
    let line_height = style
        .line_height
        .filter(|lh| lh.is_finite() && *lh > 0.0)
        .map_or(LineHeight::NORMAL, LineHeight::Absolute);
    let font_style = if style.italic {
        FontStyle::Italic
    } else {
        FontStyle::Normal
    };
    let font_weight = FontWeight::new(f32::from(style.font_weight.clamp(1, 1000)));
    let font_size = if style.font_size.is_finite() && style.font_size > 0.0 {
        style.font_size
    } else {
        16.0
    };
    let letter_spacing = if style.letter_spacing.is_finite() {
        style.letter_spacing
    } else {
        0.0
    };

    let mut builder = layout_ctx.ranged_builder(font_ctx, &expanded, eff_scale, true);
    builder.set_base_direction(direction.to_parley());
    builder.push_default(StyleProperty::FontSize(font_size));
    builder.push_default(StyleProperty::FontWeight(font_weight));
    builder.push_default(StyleProperty::FontStyle(font_style));
    builder.push_default(StyleProperty::LineHeight(line_height));
    builder.push_default(StyleProperty::LetterSpacing(letter_spacing));
    builder.push_default(StyleProperty::OverflowWrap(map_overflow_wrap(style.overflow_wrap)));
    if let Some(family) = style.font_family.as_deref() {
        builder.push_default(StyleProperty::FontFamily(FontFamily::Source(Cow::Borrowed(family))));
    }
    if !owned_features.is_empty() {
        builder.push_default(StyleProperty::FontFeatures(FontFeatures::List(Cow::Borrowed(
            &owned_features,
        ))));
    }

    let mut layout = builder.build(&expanded);
    let break_width = match style.white_space {
        WhiteSpace::Nowrap | WhiteSpace::Pre => None,
        WhiteSpace::Normal => max_advance
            .filter(|w| w.is_finite() && *w >= 0.0)
            .map(|w| (w + paint_slack) * eff_scale),
    };
    if break_width.is_some() {
        layout.set_alignment(map_alignment(style.text_align), AlignmentOptions::default());
    }
    layout.break_all_lines(break_width);
    layout
}
