//! Ellipsis and `line-clamp` truncation helpers for [`super::text_layout`].

use parley::{FontContext, LayoutContext};

use crate::ir::{TextStyle, WhiteSpace};

use super::text::{TextDirection, build_parley_layout};
use super::text_layout::PAINT_WRAP_EPSILON;

const ELLIPSIS: &str = "\u{2026}";

pub(super) fn truncate_text_to_width(
    font_ctx: &mut FontContext,
    layout_ctx: &mut LayoutContext<()>,
    text: &str,
    style: &TextStyle,
    max_width: f32,
    direction: TextDirection,
    scale: f32,
) -> String {
    let inv = 1.0 / scale;
    let ellipsis_layout =
        build_parley_layout(font_ctx, layout_ctx, ELLIPSIS, style, None, direction, scale, 0.0);
    if ellipsis_layout.width() * inv > max_width + PAINT_WRAP_EPSILON {
        return String::new();
    }
    let mut nowrap_style = style.clone();
    nowrap_style.white_space = WhiteSpace::Nowrap;
    let boundaries: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
    let mut lo = 0usize;
    let mut hi = boundaries.len();
    let mut best_end = 0usize;
    let mut candidate = String::with_capacity(text.len().min(64) + ELLIPSIS.len());

    while lo < hi {
        let mid = lo + (hi - lo).div_ceil(2);
        let end = boundaries.get(mid).copied().unwrap_or(text.len());
        candidate.clear();
        candidate.push_str(text[..end].trim_end());
        candidate.push_str(ELLIPSIS);
        let cand_layout = build_parley_layout(
            font_ctx,
            layout_ctx,
            &candidate,
            &nowrap_style,
            None,
            direction,
            scale,
            0.0,
        );
        if cand_layout.width() * inv <= max_width + PAINT_WRAP_EPSILON {
            best_end = end;
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let mut result = text[..best_end].trim_end().to_owned();
    result.push_str(ELLIPSIS);
    result
}

#[allow(clippy::too_many_arguments)]
pub(super) fn truncate_text_to_lines(
    font_ctx: &mut FontContext,
    layout_ctx: &mut LayoutContext<()>,
    text: &str,
    style: &TextStyle,
    max_width: f32,
    max_lines: usize,
    direction: TextDirection,
    scale: f32,
) -> String {
    let mut clamp_style = style.clone();
    clamp_style.line_clamp = None;
    let boundaries: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
    let mut lo = 0usize;
    let mut hi = boundaries.len();
    let mut best_end = 0usize;
    let mut candidate = String::with_capacity(text.len().min(96) + ELLIPSIS.len());
    while lo < hi {
        let mid = lo + (hi - lo).div_ceil(2);
        let end = boundaries.get(mid).copied().unwrap_or(text.len());
        candidate.clear();
        candidate.push_str(text[..end].trim_end());
        candidate.push_str(ELLIPSIS);
        let cand_layout = build_parley_layout(
            font_ctx,
            layout_ctx,
            &candidate,
            &clamp_style,
            Some(max_width),
            direction,
            scale,
            PAINT_WRAP_EPSILON,
        );
        if cand_layout.lines().count() <= max_lines {
            best_end = end;
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let mut result = text[..best_end].trim_end().to_owned();
    result.push_str(ELLIPSIS);
    result
}
