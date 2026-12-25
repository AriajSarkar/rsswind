//! Shared `parley` text layout + ellipsis truncation helper used by both CPU and GPU renderers.

use parley::{FontContext, Layout, LayoutContext};

use crate::ir::{Rect, TextAlign, TextOverflow, TextStyle, WhiteSpace};

use super::text::{TextDirection, build_parley_layout};
use super::text_metrics::sanitize_dpi_scale;

/// Tiny wrap epsilon preventing float rounding from spuriously wrapping a measured line.
pub const PAINT_WRAP_EPSILON: f32 = 0.5;
const ELLIPSIS: &str = "\u{2026}";

/// Builds a `parley::Layout` matching [`super::TextMeasurer`], applying `TextOverflow::Ellipsis`
/// truncation with a single reused scratch buffer and zero per-iteration `TextStyle` clones.
#[allow(clippy::too_many_arguments)]
pub fn resolve_text_layout(
    font_ctx: &mut FontContext,
    layout_ctx: &mut LayoutContext<()>,
    text: &str,
    style: &TextStyle,
    bounds: Rect,
    direction: TextDirection,
    scale: f32,
) -> Layout<()> {
    let eff_scale = sanitize_dpi_scale(scale);
    let layout = build_parley_layout(
        font_ctx,
        layout_ctx,
        text,
        style,
        Some(bounds.width),
        direction,
        eff_scale,
        PAINT_WRAP_EPSILON,
    );
    if style.text_overflow != TextOverflow::Ellipsis {
        return layout;
    }
    let inv = 1.0 / eff_scale;
    let needs_ellipsis = match style.white_space {
        WhiteSpace::Nowrap | WhiteSpace::Pre => {
            layout.width() * inv > bounds.width + PAINT_WRAP_EPSILON
        }
        WhiteSpace::Normal => layout.height() * inv > bounds.height + PAINT_WRAP_EPSILON,
    };
    if !needs_ellipsis {
        return layout;
    }
    let truncated = truncate_text_to_width(
        font_ctx,
        layout_ctx,
        text,
        style,
        bounds.width,
        direction,
        eff_scale,
    );
    build_parley_layout(
        font_ctx,
        layout_ctx,
        &truncated,
        style,
        Some(bounds.width),
        direction,
        eff_scale,
        PAINT_WRAP_EPSILON,
    )
}

fn truncate_text_to_width(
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

fn clamp_utf8_boundary(text: &str, byte_idx: usize) -> usize {
    let mut idx = byte_idx.min(text.len());
    while idx > 0 && !text.is_char_boundary(idx) {
        idx -= 1;
    }
    idx
}

/// Computes logical-pixel caret and selection rectangles for a text input inside `content_bounds`
/// using `parley` cluster geometry (multi-byte UTF-8 safe; empty text places caret at line start).
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn measure_input_caret_and_selection(
    font_ctx: &mut FontContext,
    layout_ctx: &mut LayoutContext<()>,
    text: &str,
    style: &TextStyle,
    content_bounds: Rect,
    caret_byte: usize,
    selection: Option<(usize, usize)>,
    scale: f32,
) -> (Option<Rect>, Vec<Rect>) {
    if content_bounds.width <= 0.0 || content_bounds.height <= 0.0 {
        return (None, Vec::new());
    }
    let eff_scale = sanitize_dpi_scale(scale);
    let inv = 1.0 / eff_scale;
    let caret_h = style
        .line_height
        .unwrap_or(style.font_size * 1.25)
        .clamp(8.0, content_bounds.height);
    let default_y = content_bounds.y + (content_bounds.height - caret_h) * 0.5;
    if text.is_empty() {
        let caret_x = match style.text_align {
            TextAlign::Left => content_bounds.x,
            TextAlign::Center => content_bounds.x + content_bounds.width * 0.5,
            TextAlign::Right => content_bounds.x + content_bounds.width - 1.5,
        };
        return (
            Some(Rect {
                x: caret_x,
                y: default_y,
                width: 1.5,
                height: caret_h,
            }),
            Vec::new(),
        );
    }

    let layout = build_parley_layout(
        font_ctx,
        layout_ctx,
        text,
        style,
        Some(content_bounds.width),
        TextDirection::Auto,
        eff_scale,
        PAINT_WRAP_EPSILON,
    );
    let layout_w = layout.width() * inv;
    let layout_h = layout.height() * inv;
    let ox = if matches!(style.white_space, WhiteSpace::Nowrap | WhiteSpace::Pre) {
        let free = (content_bounds.width - layout_w).max(0.0);
        match style.text_align {
            TextAlign::Left => 0.0,
            TextAlign::Center => free * 0.5,
            TextAlign::Right => free,
        }
    } else {
        0.0
    };
    let oy = if layout.lines().count() == 1 && content_bounds.height > layout_h {
        (content_bounds.height - layout_h) * 0.5
    } else {
        0.0
    };

    let caret_idx = clamp_utf8_boundary(text, caret_byte);
    let caret = layout.primary_caret(caret_idx).map(|(line, x)| {
        let lm = line.metrics();
        let top = lm.block_min_coord * inv;
        let h = ((lm.block_max_coord - lm.block_min_coord) * inv)
            .max(caret_h.min(content_bounds.height));
        Rect {
            x: (content_bounds.x + ox + x * inv)
                .clamp(content_bounds.x, content_bounds.x + content_bounds.width),
            y: content_bounds.y + oy + top,
            width: 1.5,
            height: h.min(content_bounds.height),
        }
    });

    let mut sel_rects = Vec::new();
    if let Some((raw_a, raw_b)) = selection {
        let (a, b) = (
            clamp_utf8_boundary(text, raw_a.min(raw_b)),
            clamp_utf8_boundary(text, raw_a.max(raw_b)),
        );
        if a < b {
            let start = layout.primary_caret(a);
            let end = layout.primary_caret(b);
            if let (Some((ls, xs)), Some((le, xe))) = (start, end) {
                let x0 = content_bounds.x + ox + xs.min(xe) * inv;
                let x1 = content_bounds.x + ox + xs.max(xe) * inv;
                let top = ls.metrics().block_min_coord * inv;
                let bottom = le.metrics().block_max_coord * inv;
                if x1 > x0 {
                    sel_rects.push(Rect {
                        x: x0.max(content_bounds.x),
                        y: content_bounds.y + oy + top,
                        width: (x1 - x0).min(content_bounds.width),
                        height: (bottom - top).max(caret_h).min(content_bounds.height),
                    });
                }
            }
        }
    }
    (caret, sel_rects)
}
