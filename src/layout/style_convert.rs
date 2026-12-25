//! Conversion helpers from `rsswind::ir` styles to `taffy` layout styles.

use taffy::Overflow;
use taffy::prelude::*;

use crate::ir::{
    AlignMode, BoxSizing, ComputedStyle, DisplayMode, EdgeSizes, FlexDirection as IrFlexDirection,
    JustifyMode, LineStyle, OverflowMode, PositionMode, TextStyle,
};
use crate::layout::scroll::reserved_scrollbar_thickness;

/// Logical block/inline edge lengths resolved against writing direction.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct LogicalEdges {
    /// Block-start edge (top in `horizontal-tb`).
    pub block_start: f32,
    /// Block-end edge (bottom in `horizontal-tb`).
    pub block_end: f32,
    /// Inline-start edge (left in LTR, right in RTL).
    pub inline_start: f32,
    /// Inline-end edge (right in LTR, left in RTL).
    pub inline_end: f32,
}

/// Resolves logical box edges into physical `EdgeSizes` for `horizontal-tb`.
#[must_use]
pub const fn resolve_logical_edges(edges: LogicalEdges, rtl: bool) -> EdgeSizes {
    let (left, right) = if rtl {
        (edges.inline_end, edges.inline_start)
    } else {
        (edges.inline_start, edges.inline_end)
    };
    EdgeSizes {
        top: edges.block_start,
        right,
        bottom: edges.block_end,
        left,
    }
}

/// Sanitizes CSS `zoom`, ensuring a finite positive multiplier (default `1.0`).
#[must_use]
pub fn sanitize_zoom(zoom: f32) -> f32 {
    if zoom.is_finite() && zoom > 0.0 {
        zoom
    } else {
        1.0
    }
}

/// Returns a copy of `style` with typographic lengths scaled by `effective_zoom`.
#[must_use]
pub fn scale_text_style(style: &TextStyle, effective_zoom: f32) -> TextStyle {
    let z = sanitize_zoom(effective_zoom);
    if (z - 1.0).abs() <= f32::EPSILON {
        return style.clone();
    }
    let mut scaled = style.clone();
    scaled.font_size *= z;
    scaled.line_height = style.line_height.map(|lh| lh * z);
    scaled.letter_spacing *= z;
    scaled
}

/// Converts a `ComputedStyle` and accumulated CSS `zoom` into a `taffy::Style`.
#[must_use]
pub fn to_taffy_style(style: &ComputedStyle, effective_zoom: f32) -> Style {
    let z = sanitize_zoom(effective_zoom);
    let display = match style.display {
        DisplayMode::Block => Display::Block,
        DisplayMode::Flex => Display::Flex,
        DisplayMode::Grid => Display::Grid,
        DisplayMode::None => Display::None,
    };
    let flex_direction = match style.flex_direction {
        IrFlexDirection::Row => FlexDirection::Row,
        IrFlexDirection::Column => FlexDirection::Column,
        IrFlexDirection::RowReverse => FlexDirection::RowReverse,
        IrFlexDirection::ColumnReverse => FlexDirection::ColumnReverse,
    };
    let flex_wrap = if style.flex_wrap {
        FlexWrap::Wrap
    } else {
        FlexWrap::NoWrap
    };
    let align_items = match style.align_items {
        AlignMode::Stretch => AlignItems::STRETCH,
        AlignMode::Start => AlignItems::FLEX_START,
        AlignMode::Center => AlignItems::CENTER,
        AlignMode::End => AlignItems::FLEX_END,
        AlignMode::Baseline => AlignItems::BASELINE,
    };
    let justify_content = match style.justify_content {
        JustifyMode::Start => JustifyContent::FLEX_START,
        JustifyMode::Center => JustifyContent::CENTER,
        JustifyMode::End => JustifyContent::FLEX_END,
        JustifyMode::SpaceBetween => JustifyContent::SPACE_BETWEEN,
        JustifyMode::SpaceAround => JustifyContent::SPACE_AROUND,
        JustifyMode::SpaceEvenly => JustifyContent::SPACE_EVENLY,
    };
    let box_sizing = match style.box_sizing {
        BoxSizing::BorderBox => taffy::BoxSizing::BorderBox,
        BoxSizing::ContentBox => taffy::BoxSizing::ContentBox,
    };
    let position = match style.position {
        PositionMode::Static => Position::Static,
        PositionMode::Relative => Position::Relative,
        PositionMode::Absolute => Position::Absolute,
        PositionMode::Fixed => Position::Fixed,
        PositionMode::Sticky => Position::Sticky,
    };
    let gutter_stable = style.scrollbar.gutter_stable;
    let ox = map_overflow(style.overflow_x, gutter_stable);
    let oy = map_overflow(style.overflow_y, gutter_stable);
    let sb_width = reserved_scrollbar_thickness(&style.scrollbar, style.overflow_y)
        .max(reserved_scrollbar_thickness(&style.scrollbar, style.overflow_x))
        * z;
    let grid_template_columns = if style.display == DisplayMode::Grid && style.grid_columns > 0 {
        evenly_sized_tracks(style.grid_columns)
    } else {
        Vec::new()
    };

    Style {
        display,
        box_sizing,
        flex_direction,
        flex_wrap,
        flex_grow: style.flex_grow,
        flex_shrink: style.flex_shrink,
        align_items,
        justify_content,
        grid_template_columns,
        gap: Size {
            width: length(style.gap[0] * z),
            height: length(style.gap[1] * z),
        },
        size: Size {
            width: opt_dim_pct(style.width, style.width_pct, z),
            height: opt_dim_pct(style.height, style.height_pct, z),
        },
        min_size: Size {
            width: opt_lpa_pct(style.min_width, style.min_width_pct, z),
            height: opt_lpa_pct(style.min_height, style.min_height_pct, z),
        },
        max_size: Size {
            width: opt_lpa_pct(style.max_width, style.max_width_pct, z),
            height: opt_lpa_pct(style.max_height, style.max_height_pct, z),
        },
        aspect_ratio: style.aspect_ratio.filter(|r| r.is_finite() && *r > 0.0),
        padding: edges_lp(style.padding, z),
        margin: edges_lpa(style.margin, z),
        border: border_lp(&style.borders, z),
        inset: Rect {
            top: opt_lpa_pct(style.inset[0], style.inset_pct[0], z),
            right: opt_lpa_pct(style.inset[1], style.inset_pct[1], z),
            bottom: opt_lpa_pct(style.inset[2], style.inset_pct[2], z),
            left: opt_lpa_pct(style.inset[3], style.inset_pct[3], z),
        },
        position,
        overflow: taffy::Point {
            x: ox,
            y: oy,
        },
        scrollbar_width: sb_width,
        ..Style::default()
    }
}

const fn map_overflow(mode: OverflowMode, gutter_stable: bool) -> Overflow {
    match mode {
        OverflowMode::Visible => Overflow::Visible,
        OverflowMode::Clip => Overflow::Clip,
        OverflowMode::Auto if gutter_stable => Overflow::Scroll,
        OverflowMode::Hidden | OverflowMode::Auto => Overflow::Hidden,
        OverflowMode::Scroll => Overflow::Scroll,
    }
}

fn opt_dim_pct(px: Option<f32>, pct: Option<f32>, z: f32) -> Dimension {
    if let Some(p) = pct.filter(|x| x.is_finite()) {
        return percent(p);
    }
    px.filter(|x| x.is_finite()).map_or_else(auto, |x| length(x * z))
}

fn opt_lpa_pct(px: Option<f32>, pct: Option<f32>, z: f32) -> LengthPercentageAuto {
    if let Some(p) = pct.filter(|x| x.is_finite()) {
        return percent(p);
    }
    px.filter(|x| x.is_finite()).map_or_else(auto, |x| length(x * z))
}

fn edges_lp(e: EdgeSizes, z: f32) -> Rect<LengthPercentage> {
    Rect {
        top: length(e.top * z),
        right: length(e.right * z),
        bottom: length(e.bottom * z),
        left: length(e.left * z),
    }
}

fn edges_lpa(e: EdgeSizes, z: f32) -> Rect<LengthPercentageAuto> {
    Rect {
        top: length(e.top * z),
        right: length(e.right * z),
        bottom: length(e.bottom * z),
        left: length(e.left * z),
    }
}

fn border_lp(b: &crate::ir::Borders, z: f32) -> Rect<LengthPercentage> {
    let side = |s: &crate::ir::BorderSide| {
        if s.style == LineStyle::None {
            length(0.0)
        } else {
            length(s.width.max(0.0) * z)
        }
    };
    Rect {
        top: side(&b.top),
        right: side(&b.right),
        bottom: side(&b.bottom),
        left: side(&b.left),
    }
}
