//! Text measurement types, cache keys, tab expansion, and half-leading helpers.

use std::borrow::Cow;

use parley::setting::Tag;
use parley::{Alignment, BaseDirection, FontFeature, Layout, OverflowWrap as ParleyOverflowWrap};

use crate::ir::{
    OverflowWrap, TextAlign, TextBoxEdge, TextBoxTrim, TextOverflow, TextStyle, TextTransform,
    TextWrap, WhiteSpace, WordBreak,
};

/// Paragraph base direction forwarded to `parley`'s bidirectional algorithm.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum TextDirection {
    /// Infer direction from the first strong directional character (default).
    #[default]
    Auto,
    /// Force left-to-right base direction.
    Ltr,
    /// Force right-to-left base direction.
    Rtl,
}

impl TextDirection {
    pub(crate) const fn to_parley(self) -> BaseDirection {
        match self {
            Self::Auto => BaseDirection::Auto,
            Self::Ltr => BaseDirection::Ltr,
            Self::Rtl => BaseDirection::Rtl,
        }
    }
}

/// Measured text metrics in logical pixels (plus detected bidirectional and half-leading metadata).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct TextMetrics {
    /// Computed maximum line width in logical pixels (excluding hanging trailing whitespace).
    pub width: f32,
    /// Total stacked line-box height in logical pixels.
    pub height: f32,
    /// Number of broken visual lines.
    pub line_count: usize,
    /// First line baseline offset from the top edge, in logical pixels.
    pub first_baseline: f32,
    /// CSS half-leading added above and below the first font's ascent+descent box.
    pub half_leading: f32,
    /// `true` if any shaped run on any line resolved to right-to-left directionality.
    pub has_rtl: bool,
    /// DPI scale factor active when this measurement was performed (`0.5..=4.0`).
    pub scale: f32,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct TextMeasureKey {
    text: String,
    max_advance_bits: Option<u32>,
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
    text_transform: TextTransform,
    text_wrap: TextWrap,
    text_box_trim: TextBoxTrim,
    text_box_edge: TextBoxEdge,
    word_break: WordBreak,
    font_stretch_bits: u32,
    hyphens: crate::ir::HyphensMode,
    line_clamp: Option<u16>,
    features: Vec<([u8; 4], u32)>,
    direction: TextDirection,
    dpi_scale_bits: u32,
}

impl TextMeasureKey {
    pub(crate) fn new(
        text: &str,
        style: &TextStyle,
        max_advance: Option<f32>,
        direction: TextDirection,
        dpi_scale: f32,
    ) -> Self {
        Self {
            text: text.to_owned(),
            max_advance_bits: max_advance.map(f32::to_bits),
            font_size_bits: style.font_size.to_bits(),
            line_height_bits: style.line_height.map(f32::to_bits),
            font_weight: style.font_weight,
            italic: style.italic,
            font_family: style.font_family.clone(),
            letter_spacing_bits: style.letter_spacing.to_bits(),
            tab_size_bits: style.tab_size.to_bits(),
            overflow_wrap: style.overflow_wrap,
            white_space: style.white_space,
            text_overflow: style.text_overflow,
            text_align: style.text_align,
            text_transform: style.text_transform,
            text_wrap: style.text_wrap,
            text_box_trim: style.text_box_trim,
            text_box_edge: style.text_box_edge,
            word_break: style.word_break,
            font_stretch_bits: style.font_stretch_pct.to_bits(),
            hyphens: style.hyphens,
            line_clamp: style.line_clamp,
            features: style.features.clone(),
            direction,
            dpi_scale_bits: dpi_scale.to_bits(),
        }
    }
}

/// Computes CSS 2.1/Inline-3 half-leading added above and below the font content box.
#[must_use]
pub fn compute_half_leading(
    font_size: f32,
    line_height: Option<f32>,
    ascent: f32,
    descent: f32,
) -> f32 {
    let content_height = ascent + descent;
    let fallback_lh = if content_height > 0.0 {
        content_height
    } else {
        font_size
    };
    let resolved_lh = line_height.filter(|lh| lh.is_finite() && *lh > 0.0).unwrap_or(fallback_lh);
    (resolved_lh - content_height) * 0.5
}

/// Applies CSS `text-transform`, borrowing without allocating when `TextTransform::None`.
#[must_use]
pub fn apply_text_transform(text: &str, transform: TextTransform) -> Cow<'_, str> {
    match transform {
        TextTransform::None => Cow::Borrowed(text),
        TextTransform::Uppercase => Cow::Owned(text.to_uppercase()),
        TextTransform::Lowercase => Cow::Owned(text.to_lowercase()),
        TextTransform::Capitalize => {
            let (mut out, mut new_word) = (String::with_capacity(text.len()), true);
            for ch in text.chars() {
                if ch.is_alphanumeric() {
                    if new_word {
                        out.extend(ch.to_uppercase());
                    } else {
                        out.push(ch);
                    }
                    new_word = false;
                } else {
                    out.push(ch);
                    new_word = true;
                }
            }
            Cow::Owned(out)
        }
    }
}

/// Expands ASCII tab characters (`\t`) to column-aligned spaces per line for CSS `tab-size`.
///
/// Borrows `text` without allocating when no tab character is present.
#[must_use]
pub fn expand_tabs(text: &str, tab_size: f32) -> Cow<'_, str> {
    if !text.contains('\t') {
        return Cow::Borrowed(text);
    }
    let stop = if tab_size.is_finite() && tab_size > 0.0 {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        {
            tab_size.round().min(64.0) as usize
        }
    } else {
        0
    };
    let mut out = String::with_capacity(text.len());
    let mut col = 0usize;
    for ch in text.chars() {
        match ch {
            '\t' if stop > 0 => {
                let spaces = stop - (col % stop);
                out.extend(std::iter::repeat_n(' ', spaces));
                col = col.saturating_add(spaces);
            }
            '\t' => {}
            '\n' | '\r' => {
                out.push(ch);
                col = 0;
            }
            _ => {
                out.push(ch);
                col = col.saturating_add(1);
            }
        }
    }
    Cow::Owned(out)
}

/// Sanitizes a display DPI scale factor into `0.5..=4.0`, falling back to `1.0` for invalid values.
#[must_use]
pub fn sanitize_dpi_scale(scale: f32) -> f32 {
    if scale.is_finite() && scale > 0.0 {
        scale.clamp(0.5, 4.0)
    } else {
        1.0
    }
}

pub(crate) fn build_font_features(raw: &[([u8; 4], u32)]) -> Vec<FontFeature> {
    raw.iter()
        .map(|&(tag, value)| {
            let clamped = u16::try_from(value).unwrap_or(u16::MAX);
            FontFeature::new(Tag::from_bytes(tag), clamped)
        })
        .collect()
}

pub(crate) const fn map_overflow_wrap(wrap: OverflowWrap) -> ParleyOverflowWrap {
    match wrap {
        OverflowWrap::Normal => ParleyOverflowWrap::Normal,
        OverflowWrap::BreakWord => ParleyOverflowWrap::BreakWord,
        OverflowWrap::Anywhere => ParleyOverflowWrap::Anywhere,
    }
}

pub(crate) const fn map_alignment(align: TextAlign) -> Alignment {
    match align {
        TextAlign::Left => Alignment::Left,
        TextAlign::Center => Alignment::Center,
        TextAlign::Right => Alignment::Right,
        TextAlign::Justify => Alignment::Justify,
    }
}

pub(crate) fn extract_metrics(
    layout: &Layout<()>,
    line_height: Option<f32>,
    scale: f32,
) -> TextMetrics {
    let inv = 1.0 / scale;
    let mut has_rtl = false;
    let mut half_leading = 0.0;
    let mut first_font_seen = false;
    let mut first_baseline = 0.0;
    let mut line_count = 0usize;

    for line in layout.lines() {
        if line_count == 0 {
            first_baseline = line.metrics().baseline * inv;
        }
        line_count = line_count.saturating_add(1);
        for run in line.runs() {
            if run.is_rtl() {
                has_rtl = true;
            }
            if !first_font_seen {
                let fm = run.font_metrics();
                half_leading = compute_half_leading(
                    run.font_size() * inv,
                    line_height,
                    fm.ascent * inv,
                    fm.descent * inv,
                );
                first_font_seen = true;
            }
        }
    }

    TextMetrics {
        // Ceil slightly inside epsilon so `taffy`'s integer layout rounding never trims width
        // below the true shaped advance and causes spurious wrapping during paint.
        width: (layout.width() * inv - 1e-4).max(0.0).ceil(),
        height: layout.height() * inv,
        line_count,
        first_baseline,
        half_leading,
        has_rtl,
        scale,
    }
}
