//! Shared `parley` text layout + ellipsis truncation helper used by both CPU and GPU renderers.

use parley::{FontContext, Layout, LayoutContext};

use crate::ir::{Rect, TextAlign, TextOverflow, TextStyle, WhiteSpace};

use super::text::{TextDirection, build_parley_layout, build_parley_layout_with_indent};
use super::text_clamp::{truncate_text_to_lines, truncate_text_to_width};
use super::text_metrics::sanitize_dpi_scale;
use super::text_wrap::clamp_utf8_boundary;

/// Tiny wrap epsilon preventing float rounding from spuriously wrapping a measured line.
pub const PAINT_WRAP_EPSILON: f32 = 0.5;

/// Builds a `parley::Layout` matching [`super::TextMeasurer`], applying `TextOverflow::Ellipsis`.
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
    resolve_text_layout_with_indent(
        font_ctx, layout_ctx, text, style, bounds, direction, scale, 0.0,
    )
}

/// Builds a `parley::Layout` honoring `text_indent`, `line_clamp`, and `TextOverflow::Ellipsis`.
#[allow(clippy::too_many_arguments)]
pub fn resolve_text_layout_with_indent(
    font_ctx: &mut FontContext,
    layout_ctx: &mut LayoutContext<()>,
    text: &str,
    style: &TextStyle,
    bounds: Rect,
    direction: TextDirection,
    scale: f32,
    text_indent: f32,
) -> Layout<()> {
    let eff_scale = sanitize_dpi_scale(scale);
    let mut layout = build_parley_layout_with_indent(
        font_ctx,
        layout_ctx,
        text,
        style,
        Some(bounds.width),
        direction,
        eff_scale,
        PAINT_WRAP_EPSILON,
        text_indent,
    );
    let inv = 1.0 / eff_scale;
    if let Some(max_lines) = style.line_clamp.filter(|&n| n > 0)
        && layout.lines().count() > usize::from(max_lines)
    {
        let clamped = truncate_text_to_lines(
            font_ctx,
            layout_ctx,
            text,
            style,
            bounds.width,
            usize::from(max_lines),
            direction,
            eff_scale,
        );
        layout = build_parley_layout(
            font_ctx,
            layout_ctx,
            &clamped,
            style,
            Some(bounds.width),
            direction,
            eff_scale,
            PAINT_WRAP_EPSILON,
        );
        return layout;
    }
    if style.text_overflow != TextOverflow::Ellipsis {
        return layout;
    }
    let needs_ellipsis = match style.white_space {
        WhiteSpace::Nowrap | WhiteSpace::Pre => {
            layout.width() * inv > bounds.width + PAINT_WRAP_EPSILON
        }
        WhiteSpace::Normal | WhiteSpace::PreWrap | WhiteSpace::PreLine => {
            layout.height() * inv > bounds.height + PAINT_WRAP_EPSILON
        }
    };
    if !needs_ellipsis {
        return layout;
    }
    let truncated = if matches!(style.white_space, WhiteSpace::Nowrap | WhiteSpace::Pre) {
        truncate_text_to_width(
            font_ctx,
            layout_ctx,
            text,
            style,
            bounds.width,
            direction,
            eff_scale,
        )
    } else {
        let fitting_lines = layout
            .lines()
            .take_while(|line| {
                line.metrics().block_max_coord * inv <= bounds.height + PAINT_WRAP_EPSILON
            })
            .count()
            .max(1);
        truncate_text_to_lines(
            font_ctx,
            layout_ctx,
            text,
            style,
            bounds.width,
            fitting_lines,
            direction,
            eff_scale,
        )
    };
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

fn compute_input_offsets(
    layout: &Layout<()>,
    style: &TextStyle,
    content_bounds: Rect,
    inv: f32,
) -> (f32, f32) {
    let layout_w = layout.width() * inv;
    let layout_h = layout.height() * inv;
    let ox = if matches!(style.white_space, WhiteSpace::Nowrap | WhiteSpace::Pre) {
        let free = (content_bounds.width - layout_w).max(0.0);
        match style.text_align {
            TextAlign::Left | TextAlign::Justify => 0.0,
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
    (ox, oy)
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
            TextAlign::Left | TextAlign::Justify => content_bounds.x,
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
    let (ox, oy) = compute_input_offsets(&layout, style, content_bounds, inv);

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

    let sel_rects = selection.map_or_else(Vec::new, |(raw_a, raw_b)| {
        collect_selection_rects(
            &layout,
            text,
            (raw_a, raw_b),
            content_bounds,
            (ox, oy),
            caret_h,
            eff_scale,
        )
    });
    (caret, sel_rects)
}

fn collect_selection_rects(
    layout: &Layout<()>,
    text: &str,
    selection: (usize, usize),
    content_bounds: Rect,
    offsets: (f32, f32),
    caret_h: f32,
    eff_scale: f32,
) -> Vec<Rect> {
    let (raw_a, raw_b) = selection;
    let (a, b) =
        (clamp_utf8_boundary(text, raw_a.min(raw_b)), clamp_utf8_boundary(text, raw_a.max(raw_b)));
    if a >= b {
        return Vec::new();
    }
    let inv = 1.0 / eff_scale;
    let (ox, oy) = offsets;
    let mut rects = Vec::new();
    for line in layout.lines() {
        let range = line.text_range();
        if range.end <= a || range.start >= b {
            continue;
        }
        let lm = line.metrics();
        let seg_a = a.max(range.start);
        let seg_b = b.min(range.end);
        let x_a = if seg_a <= range.start {
            lm.offset
        } else {
            layout.primary_caret(seg_a).map_or(lm.offset, |(_, cx)| cx)
        };
        let x_b = if seg_b >= range.end {
            let tail = if b > range.end {
                4.0 * eff_scale
            } else {
                0.0
            };
            lm.offset + lm.advance + tail
        } else {
            layout.primary_caret(seg_b).map_or(lm.offset + lm.advance, |(_, cx)| cx)
        };
        let x0 = (content_bounds.x + ox + x_a.min(x_b) * inv).max(content_bounds.x);
        let x1 = (content_bounds.x + ox + x_a.max(x_b) * inv)
            .min(content_bounds.x + content_bounds.width);
        let top = lm.block_min_coord * inv;
        let bottom = lm.block_max_coord * inv;
        if x1 > x0 {
            rects.push(Rect {
                x: x0,
                y: content_bounds.y + oy + top,
                width: x1 - x0,
                height: (bottom - top).max(caret_h).min(content_bounds.height),
            });
        }
    }
    rects
}
