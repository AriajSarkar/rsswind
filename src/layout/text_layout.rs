//! Shared `parley` text layout + ellipsis truncation helper used by both CPU and GPU renderers.

use parley::{FontContext, Layout, LayoutContext};

use crate::ir::{Rect, TextOverflow, TextStyle, WhiteSpace};

use super::text::{TextDirection, build_parley_layout, build_parley_layout_with_indent};
pub(super) use super::text_caret::caret_and_selection_in_layout;
pub use super::text_caret::measure_input_caret_and_selection;
use super::text_clamp::{truncate_text_to_lines, truncate_text_to_width};
use super::text_metrics::sanitize_dpi_scale;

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
    let max_w = bounds.width.is_finite().then_some(bounds.width);
    let mut layout = build_parley_layout_with_indent(
        font_ctx,
        layout_ctx,
        text,
        style,
        max_w,
        direction,
        eff_scale,
        if max_w.is_some() {
            PAINT_WRAP_EPSILON
        } else {
            0.0
        },
        text_indent,
    );
    let inv = 1.0 / eff_scale;
    if let Some(max_lines) = style.line_clamp.filter(|&n| n > 0)
        && layout.lines().count() > usize::from(max_lines)
        && let Some(bw) = max_w
    {
        let clamped = truncate_text_to_lines(
            font_ctx,
            layout_ctx,
            text,
            style,
            bw,
            usize::from(max_lines),
            direction,
            eff_scale,
        );
        layout = build_parley_layout(
            font_ctx,
            layout_ctx,
            &clamped,
            style,
            Some(bw),
            direction,
            eff_scale,
            PAINT_WRAP_EPSILON,
        );
        return layout;
    }
    if style.text_overflow != TextOverflow::Ellipsis || max_w.is_none() {
        return layout;
    }
    let bw = max_w.unwrap_or(bounds.width);
    let needs_ellipsis = match style.white_space {
        WhiteSpace::Nowrap | WhiteSpace::Pre => layout.width() * inv > bw + PAINT_WRAP_EPSILON,
        WhiteSpace::Normal | WhiteSpace::PreWrap | WhiteSpace::PreLine => {
            layout.height() * inv > bounds.height + PAINT_WRAP_EPSILON
        }
    };
    if !needs_ellipsis {
        return layout;
    }
    let truncated = if matches!(style.white_space, WhiteSpace::Nowrap | WhiteSpace::Pre) {
        truncate_text_to_width(font_ctx, layout_ctx, text, style, bw, direction, eff_scale)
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
            bw,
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
        Some(bw),
        direction,
        eff_scale,
        PAINT_WRAP_EPSILON,
    )
}
