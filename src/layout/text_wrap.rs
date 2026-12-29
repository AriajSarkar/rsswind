//! `text-wrap: balance | pretty`, `text-box-trim` vertical trimming, and bidi/grapheme cursor
//! navigation helpers built on `parley 0.14`.

use parley::{Affinity, Cursor, FontContext, Layout, LayoutContext};

use crate::ir::{HyphensMode, ListStyleType, TextBoxEdge, TextBoxTrim, TextStyle, TextWrap};

use super::text::{TextDirection, build_parley_layout};
use super::text_metrics::sanitize_dpi_scale;

const MAX_BALANCE_ITERS: usize = 8;

/// Refines the line-break width for `TextWrap::Balance` using bounded binary search preserving
/// the initial line count, or for `TextWrap::Pretty` to pull back short orphan last lines.
#[must_use]
pub(super) fn refine_wrap_width(
    layout: &mut Layout<()>,
    max_width_px: f32,
    wrap: TextWrap,
) -> Option<f32> {
    let lines: Vec<f32> = layout.lines().map(|l| l.metrics().advance).collect();
    if lines.len() < 2 || max_width_px <= 1.0 {
        return None;
    }
    match wrap {
        TextWrap::Wrap | TextWrap::Nowrap => None,
        TextWrap::Balance => {
            if lines.len() > 6 {
                return None;
            }
            let target_lines = lines.len();
            let total: f32 = lines.iter().sum();
            #[allow(clippy::cast_precision_loss)]
            let mut lo = (total / (target_lines as f32)).max(1.0);
            let mut hi = max_width_px;
            for _ in 0..MAX_BALANCE_ITERS {
                if hi - lo <= 1.0 {
                    break;
                }
                let mid = f32::midpoint(lo, hi);
                layout.break_all_lines(Some(mid));
                if layout.lines().count() <= target_lines {
                    hi = mid;
                } else {
                    lo = mid;
                }
            }
            layout.break_all_lines(Some(hi));
            ((max_width_px - hi) > 1.0).then_some(hi)
        }
        TextWrap::Pretty => {
            let last = *lines.last()?;
            let prev = lines[lines.len() - 2];
            if last > 0.0 && prev > last * 3.0 {
                let candidate = (prev * 0.86).max(max_width_px * 0.65);
                if candidate + 1.0 < max_width_px {
                    layout.break_all_lines(Some(candidate));
                    return Some(candidate);
                }
            }
            None
        }
    }
}

/// Computes `(top_trim, bottom_trim)` in physical layout units for CSS `text-box-trim` /
/// `text-box-edge` given the first/last line metrics of a `parley::Layout`.
#[must_use]
pub fn compute_text_box_trim(
    layout: &Layout<()>,
    trim: TextBoxTrim,
    edge: TextBoxEdge,
) -> (f32, f32) {
    if trim == TextBoxTrim::None {
        return (0.0, 0.0);
    }
    let Some(first) = layout.lines().next() else {
        return (0.0, 0.0);
    };
    let last = layout.lines().last().unwrap_or(first);
    let fm = first.metrics();
    let lm = last.metrics();
    let cap_factor = match edge {
        TextBoxEdge::Auto | TextBoxEdge::CapAlphabetic => 0.72,
        TextBoxEdge::ExAlphabetic => 0.52,
    };
    let first_ascent = (fm.baseline - fm.block_min_coord).max(0.0);
    let top = if matches!(trim, TextBoxTrim::Start | TextBoxTrim::Both) {
        (first_ascent * (1.0 - cap_factor)).max(0.0)
    } else {
        0.0
    };
    let last_descent = (lm.block_max_coord - lm.baseline).max(0.0);
    let bottom = if matches!(trim, TextBoxTrim::End | TextBoxTrim::Both) {
        last_descent
    } else {
        0.0
    };
    (top, bottom)
}

/// Moves a UTF-8 byte cursor one visual grapheme cluster or word left/right using `parley`'s
/// bidirectional `Cursor` API (handles RTL Arabic/Hebrew, combining marks, and emoji clusters).
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn move_cursor_visual(
    font_ctx: &mut FontContext,
    layout_ctx: &mut LayoutContext<()>,
    text: &str,
    style: &TextStyle,
    max_width: Option<f32>,
    direction: TextDirection,
    scale: f32,
    byte_index: usize,
    forward: bool,
    by_word: bool,
) -> usize {
    if text.is_empty() {
        return 0;
    }
    let clamped = clamp_utf8_boundary(text, byte_index);
    let eff_scale = sanitize_dpi_scale(scale);
    let layout = build_parley_layout(
        font_ctx, layout_ctx, text, style, max_width, direction, eff_scale, 0.0,
    );
    let cursor = Cursor::from_byte_index(&layout, clamped, Affinity::Downstream);
    let next = match (forward, by_word) {
        (true, false) => cursor.next_visual(&layout),
        (false, false) => cursor.previous_visual(&layout),
        (true, true) => cursor.next_visual_word(&layout),
        (false, true) => cursor.previous_visual_word(&layout),
    };
    next.index().min(text.len())
}

pub(super) fn clamp_utf8_boundary(text: &str, byte_idx: usize) -> usize {
    let mut idx = byte_idx.min(text.len());
    while idx > 0 && !text.is_char_boundary(idx) {
        idx -= 1;
    }
    idx
}

/// Maps a local logical point `(x, y)` (relative to the text box origin) to the nearest valid
/// UTF-8 byte boundary in `text` using `parley::Cursor::from_point`.
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn pixel_to_byte_offset(
    font_ctx: &mut FontContext,
    layout_ctx: &mut LayoutContext<()>,
    text: &str,
    style: &TextStyle,
    max_width: Option<f32>,
    x: f32,
    y: f32,
    direction: TextDirection,
    scale: f32,
) -> usize {
    if text.is_empty() {
        return 0;
    }
    let eff_scale = sanitize_dpi_scale(scale);
    let layout = build_parley_layout(
        font_ctx,
        layout_ctx,
        text,
        style,
        max_width,
        direction,
        eff_scale,
        super::text_layout::PAINT_WRAP_EPSILON,
    );
    let cursor = Cursor::from_point(&layout, x * eff_scale, y * eff_scale);
    clamp_utf8_boundary(text, cursor.index())
}

/// Applies CSS `hyphens` (`None` strips soft hyphens `U+00AD`; `Manual`/`Auto` preserve them).
#[must_use]
pub fn apply_hyphens(text: &str, mode: HyphensMode) -> std::borrow::Cow<'_, str> {
    if mode == HyphensMode::None && text.contains('\u{00AD}') {
        std::borrow::Cow::Owned(text.chars().filter(|&ch| ch != '\u{00AD}').collect())
    } else {
        std::borrow::Cow::Borrowed(text)
    }
}

/// Formats a CSS `list-style-type` marker prefix for a 1-based item index.
#[must_use]
pub fn format_list_marker(kind: ListStyleType, index_1based: usize) -> Option<String> {
    Some(match kind {
        ListStyleType::None => return None,
        ListStyleType::Disc => "• ".to_owned(),
        ListStyleType::Circle => "◦ ".to_owned(),
        ListStyleType::Square => "▪ ".to_owned(),
        ListStyleType::Decimal => format!("{index_1based}. "),
    })
}

pub(super) fn move_cursor_in_layout(
    layout: &Layout<()>,
    text: &str,
    byte_index: usize,
    forward: bool,
    by_word: bool,
) -> usize {
    if text.is_empty() {
        return 0;
    }
    let clamped = clamp_utf8_boundary(text, byte_index);
    let cursor = Cursor::from_byte_index(layout, clamped, Affinity::Downstream);
    let next = match (forward, by_word) {
        (true, false) => cursor.next_visual(layout),
        (false, false) => cursor.previous_visual(layout),
        (true, true) => cursor.next_visual_word(layout),
        (false, true) => cursor.previous_visual_word(layout),
    };
    next.index().min(text.len())
}

pub(super) fn point_to_byte_in_layout(
    layout: &Layout<()>,
    text: &str,
    x: f32,
    y: f32,
    scale: f32,
) -> usize {
    if text.is_empty() {
        return 0;
    }
    let eff_scale = sanitize_dpi_scale(scale);
    let cursor = Cursor::from_point(layout, x * eff_scale, y * eff_scale);
    clamp_utf8_boundary(text, cursor.index())
}

impl super::text::TextMeasurer {
    /// Builds a `parley::Layout` honoring CSS `text-indent`.
    pub fn build_layout_with_indent(
        &mut self,
        text: &str,
        style: &TextStyle,
        max_advance: Option<f32>,
        direction: TextDirection,
        text_indent: f32,
    ) -> Layout<()> {
        super::text_builder::build_parley_layout_with_indent(
            &mut self.font_ctx,
            &mut self.layout_ctx,
            text,
            style,
            max_advance,
            direction,
            self.dpi_scale,
            0.0,
            text_indent,
        )
    }

    /// Measures exact soft-wrapped logical height for `textarea` / `field-sizing: content`.
    pub fn measure_wrapped_height(&mut self, text: &str, style: &TextStyle, max_width: f32) -> f32 {
        let min_line = style.line_height.unwrap_or(style.font_size * 1.4).max(0.0);
        if text.is_empty() {
            return min_line;
        }
        let metrics =
            self.measure_cached(text, style, Some(max_width.max(1.0)), TextDirection::Auto);
        let extra = if text.ends_with('\n') {
            min_line
        } else {
            0.0
        };
        (metrics.height + extra).max(min_line)
    }

    /// Measures text honoring CSS `text-indent` through [`super::shared_text_cache::SharedTextCache`].
    pub fn measure_size_with_indent(
        &mut self,
        text: &str,
        style: &TextStyle,
        max_advance: Option<f32>,
        text_indent: f32,
    ) -> (f32, f32) {
        let m = self.measure_cached_with_indent(
            text,
            style,
            max_advance,
            TextDirection::Auto,
            text_indent,
        );
        (m.width, m.height)
    }
}
