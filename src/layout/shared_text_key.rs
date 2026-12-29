//! Structural cache key and immutable shaped payload types for [`super::shared_text_cache`].

use std::sync::Arc;

use parley::{Layout, PositionedLayoutItem};

use crate::ir::{
    HyphensMode, OverflowWrap, TextAlign, TextBoxEdge, TextBoxTrim, TextOverflow, TextStyle,
    TextTransform, TextWrap, WhiteSpace, WordBreak,
};
use crate::layout::text_metrics::{
    TextDirection, TextMetrics, extract_metrics, sanitize_dpi_scale,
};

/// Compact positioned glyph position decoupled from backend crates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CachedGlyph {
    pub id: u32,
    pub x: f32,
    pub y: f32,
}

/// One shaped glyph run copied out of a `parley::Layout` for zero-reshape CPU/GPU reuse.
#[derive(Clone)]
pub struct CachedGlyphRun {
    /// Shared font face handle (`Arc`-backed inside `parley::FontData`).
    pub font: parley::FontData,
    /// Physical font size passed to rasterizer.
    pub font_size: f32,
    /// Normalized variable-font axis coordinates (`i16` raw bits).
    pub coords: Box<[i16]>,
    /// Synthetic oblique skew angle in degrees, if synthesized.
    pub skew: Option<f32>,
    /// Positioned glyphs in physical layout units.
    pub glyphs: Box<[CachedGlyph]>,
}

/// Per-line metrics (including `from-font` underline geometry) shared by CPU and GPU decorators.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CachedLineSpan {
    pub x0: f32,
    pub x1: f32,
    pub baseline: f32,
    pub ascent: f32,
    pub line_h: f32,
    pub underline_size: f32,
    pub underline_offset: f32,
}

/// Immutable shaped text payload shared via `Arc` across layout, CPU paint, and GPU paint.
pub struct CachedShapedLayout {
    /// Logical-pixel text metrics (including `last_baseline` for CSS `last baseline`).
    pub metrics: TextMetrics,
    /// Logical-pixel layout width (`layout.width() / eff_scale`).
    pub layout_w: f32,
    /// Logical-pixel layout height (`layout.height() / eff_scale`).
    pub layout_h: f32,
    /// Effective DPI scale factor stored in the shaped layout.
    pub eff_scale: f32,
    /// Extracted glyph runs ready for `vello_cpu` or `vello_gpu`.
    pub runs: Box<[CachedGlyphRun]>,
    /// Per-line decoration metrics in logical pixels.
    pub line_spans: Box<[CachedLineSpan]>,
    /// Estimated heap bytes retained by this entry (for budget enforcement).
    pub approx_bytes: usize,
}

/// Collision-safe structural cache key for shaped text (includes `font_epoch` & `text_indent`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ShapeKey {
    pub(super) text: Arc<str>,
    font_epoch: u64,
    direction: TextDirection,
    dpi_scale_bits: u32,
    text_indent_bits: u32,
    wrap_width_bits: Option<u32>,
    max_height_bits: Option<u32>,
    ellipsis: bool,
    line_clamp: Option<u16>,
    font_size_bits: u32,
    line_height_bits: Option<u32>,
    font_weight: u16,
    italic: bool,
    pub(super) font_family: Option<String>,
    letter_spacing_bits: u32,
    tab_size_bits: u32,
    overflow_wrap: OverflowWrap,
    white_space: WhiteSpace,
    text_overflow: TextOverflow,
    text_align: TextAlign,
    text_transform: TextTransform,
    text_wrap: TextWrap,
    text_box_trim: TextBoxTrim,
    text_box_edge: TextBoxEdge,
    word_break: WordBreak,
    font_stretch_bits: u32,
    hyphens: HyphensMode,
    pub(super) features: Box<[([u8; 4], u32)]>,
}

impl ShapeKey {
    #[allow(clippy::too_many_arguments)]
    #[must_use]
    pub fn new(
        text: &str,
        style: &TextStyle,
        font_epoch: u64,
        direction: TextDirection,
        scale: f32,
        text_indent: f32,
        max_width: Option<f32>,
        max_height: Option<f32>,
        ellipsis: bool,
    ) -> Self {
        let norm = |v: f32| {
            if v == 0.0 {
                0.0_f32.to_bits()
            } else {
                v.to_bits()
            }
        };
        let eff_indent = if text_indent.is_finite() {
            text_indent
        } else {
            0.0
        };
        Self {
            text: Arc::from(text),
            font_epoch,
            direction,
            dpi_scale_bits: norm(sanitize_dpi_scale(scale)),
            text_indent_bits: norm(eff_indent),
            wrap_width_bits: max_width.filter(|w| w.is_finite()).map(|w| norm(w.max(0.0))),
            max_height_bits: max_height.filter(|h| h.is_finite()).map(|h| norm(h.max(0.0))),
            ellipsis,
            line_clamp: style.line_clamp,
            font_size_bits: norm(style.font_size),
            line_height_bits: style.line_height.map(norm),
            font_weight: style.font_weight,
            italic: style.italic,
            font_family: style.font_family.clone(),
            letter_spacing_bits: norm(style.letter_spacing),
            tab_size_bits: norm(style.tab_size),
            overflow_wrap: style.overflow_wrap,
            white_space: style.white_space,
            text_overflow: style.text_overflow,
            text_align: style.text_align,
            text_transform: style.text_transform,
            text_wrap: style.text_wrap,
            text_box_trim: style.text_box_trim,
            text_box_edge: style.text_box_edge,
            word_break: style.word_break,
            font_stretch_bits: norm(style.font_stretch_pct),
            hyphens: style.hyphens,
            features: style.features.clone().into_boxed_slice(),
        }
    }
}

pub(super) fn extract_payload(
    key: &ShapeKey,
    layout: &Layout<()>,
    style: &TextStyle,
    eff_scale: f32,
) -> CachedShapedLayout {
    let inv = 1.0 / eff_scale;
    let metrics = extract_metrics(layout, style.line_height, eff_scale);
    let mut runs = Vec::new();
    let mut line_spans = Vec::new();
    let mut glyph_count = 0usize;
    let mut coord_count = 0usize;
    for line in layout.lines() {
        let lm = line.metrics();
        let fm = line.runs().next().map(|r| *r.font_metrics());
        line_spans.push(CachedLineSpan {
            x0: lm.offset * inv,
            x1: (lm.offset + lm.advance) * inv,
            baseline: lm.baseline * inv,
            ascent: (lm.baseline - lm.block_min_coord).max(0.0) * inv,
            line_h: lm.line_height * inv,
            underline_size: fm
                .map_or((style.font_size / 14.0).max(1.0), |m| (m.underline_size * inv).max(1.0)),
            underline_offset: fm.map_or(2.0, |m| (-m.underline_offset * inv).max(1.0)),
        });
        for item in line.items() {
            let PositionedLayoutItem::GlyphRun(run) = item else {
                continue;
            };
            let run_ref = run.run();
            let coords: Box<[i16]> =
                run_ref.normalized_coords().iter().map(|c| c.to_bits()).collect();
            let glyphs: Box<[CachedGlyph]> = run
                .positioned_glyphs()
                .map(|g| CachedGlyph {
                    id: g.id,
                    x: g.x,
                    y: g.y,
                })
                .collect();
            coord_count = coord_count.saturating_add(coords.len());
            glyph_count = glyph_count.saturating_add(glyphs.len());
            runs.push(CachedGlyphRun {
                font: run_ref.font().clone(),
                font_size: run_ref.font_size(),
                coords,
                skew: run_ref.synthesis().skew(),
                glyphs,
            });
        }
    }
    let approx_bytes = std::mem::size_of::<CachedShapedLayout>()
        + key.text.len()
        + key.font_family.as_ref().map_or(0, String::len)
        + key.features.len() * std::mem::size_of::<([u8; 4], u32)>()
        + runs.len() * std::mem::size_of::<CachedGlyphRun>()
        + coord_count * std::mem::size_of::<i16>()
        + glyph_count * std::mem::size_of::<CachedGlyph>()
        + line_spans.len() * std::mem::size_of::<CachedLineSpan>()
        + 128;
    CachedShapedLayout {
        metrics,
        layout_w: layout.width() * inv,
        layout_h: layout.height() * inv,
        eff_scale,
        runs: runs.into_boxed_slice(),
        line_spans: line_spans.into_boxed_slice(),
        approx_bytes,
    }
}
