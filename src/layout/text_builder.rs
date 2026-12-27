//! Shared `parley` ranged-builder defaults, layout builder, and font registration helpers for
//! [`super::text`].

use std::borrow::Cow;

use parley::fontique::Blob;
use parley::{
    AlignmentOptions, FontContext, FontFamily, FontFeature, FontFeatures, FontStyle, FontWeight,
    FontWidth, IndentOptions, Layout, LayoutContext, LineHeight, StyleProperty,
};

use crate::ir::{HyphensMode, TextStyle, WhiteSpace, WordBreak};

use super::text_metrics::{
    TextDirection, apply_text_transform, build_font_features, expand_tabs, map_alignment,
    map_overflow_wrap, sanitize_dpi_scale,
};
use super::text_wrap::apply_hyphens;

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
    build_parley_layout_with_indent(
        font_ctx,
        layout_ctx,
        text,
        style,
        max_advance,
        direction,
        scale,
        paint_slack,
        0.0,
    )
}

/// Shared `parley` shaping and line-breaking builder honoring CSS `text-indent`.
#[allow(clippy::too_many_arguments)]
pub fn build_parley_layout_with_indent(
    font_ctx: &mut FontContext,
    layout_ctx: &mut LayoutContext<()>,
    text: &str,
    style: &TextStyle,
    max_advance: Option<f32>,
    direction: TextDirection,
    scale: f32,
    paint_slack: f32,
    text_indent: f32,
) -> Layout<()> {
    let eff_scale = sanitize_dpi_scale(scale);
    let transformed = apply_text_transform(text, style.text_transform);
    let hyphenated = apply_hyphens(&transformed, style.hyphens);
    let expanded = expand_tabs(&hyphenated, style.tab_size);
    let owned_features = build_font_features(&style.features);
    let mut builder = layout_ctx.ranged_builder(font_ctx, &expanded, eff_scale, true);
    push_parley_defaults(&mut builder, style, direction, &owned_features);
    let mut layout = builder.build(&expanded);
    if text_indent.is_finite() && text_indent.abs() > 1e-4 {
        layout.set_text_indent(text_indent * eff_scale, IndentOptions::default());
    }
    let break_width = match (style.white_space, style.text_wrap) {
        (WhiteSpace::Nowrap | WhiteSpace::Pre, _) | (_, crate::ir::TextWrap::Nowrap) => None,
        (WhiteSpace::Normal | WhiteSpace::PreWrap | WhiteSpace::PreLine, _) => max_advance
            .filter(|w| w.is_finite() && *w >= 0.0)
            .map(|w| (w + paint_slack) * eff_scale),
    };
    if break_width.is_some() {
        layout.set_alignment(map_alignment(style.text_align), AlignmentOptions::default());
    }
    layout.break_all_lines(break_width);
    if matches!(style.text_wrap, crate::ir::TextWrap::Balance | crate::ir::TextWrap::Pretty)
        && let Some(max_w_px) = break_width
    {
        let _ = crate::layout::text_wrap::refine_wrap_width(&mut layout, max_w_px, style.text_wrap);
    }
    layout
}

pub(super) fn push_parley_defaults<'a>(
    builder: &mut parley::RangedBuilder<'a, ()>,
    style: &'a TextStyle,
    direction: TextDirection,
    owned_features: &'a [FontFeature],
) {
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
    let stretch_ratio = if style.font_stretch_pct.is_finite() && style.font_stretch_pct > 0.0 {
        (style.font_stretch_pct / 100.0).clamp(0.5, 2.0)
    } else {
        1.0
    };
    let font_width = FontWidth::from_ratio(stretch_ratio);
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
    let effective_wrap = match (style.word_break, style.hyphens) {
        (WordBreak::BreakAll, _) => crate::ir::OverflowWrap::Anywhere,
        (WordBreak::BreakWord, _) | (_, HyphensMode::Auto) => crate::ir::OverflowWrap::BreakWord,
        (WordBreak::Normal, _) => style.overflow_wrap,
    };
    builder.set_base_direction(direction.to_parley());
    builder.push_default(StyleProperty::FontSize(font_size));
    builder.push_default(StyleProperty::FontWeight(font_weight));
    builder.push_default(StyleProperty::FontWidth(font_width));
    builder.push_default(StyleProperty::FontStyle(font_style));
    builder.push_default(StyleProperty::LineHeight(line_height));
    builder.push_default(StyleProperty::LetterSpacing(letter_spacing));
    builder.push_default(StyleProperty::OverflowWrap(map_overflow_wrap(effective_wrap)));
    if let Some(family) = style.font_family.as_deref() {
        builder.push_default(StyleProperty::FontFamily(FontFamily::Source(Cow::Borrowed(family))));
    }
    if !owned_features.is_empty() {
        builder.push_default(StyleProperty::FontFeatures(FontFeatures::List(Cow::Borrowed(
            owned_features,
        ))));
    }
}
