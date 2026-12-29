//! Conversion helpers from `rsswind::ir` styles to `taffy` layout styles.

use taffy::Overflow;
use taffy::prelude::*;

use crate::ir::{
    BoxSizing, ComputedStyle, DisplayMode, EdgeSizes, FlexDirection as IrFlexDirection,
    IntrinsicSize, OverflowMode, PositionMode, TextStyle,
};
use crate::layout::scroll::reserved_scrollbar_thickness;
use crate::layout::style_grid::{
    border_lp, convert_auto_tracks, convert_grid_span, edges_lp, edges_lpa, map_align_content,
    map_align_items, map_grid_auto_flow, map_justify_content, resolve_grid_templates,
};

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
    if style.sr_only {
        return sr_only_taffy_style(z);
    }
    let display = map_display_mode(style.display);
    let flex_direction = map_flex_direction(style.flex_direction);
    let flex_wrap = if style.flex_wrap_reverse {
        FlexWrap::WrapReverse
    } else if style.flex_wrap {
        FlexWrap::Wrap
    } else {
        FlexWrap::NoWrap
    };
    let default_style: Style = Style::default();
    let box_sizing = match style.box_sizing {
        BoxSizing::BorderBox => taffy::BoxSizing::BorderBox,
        BoxSizing::ContentBox => taffy::BoxSizing::ContentBox,
    };
    let position = map_position_mode(style.position);
    let gutter_stable = style.scrollbar.gutter_stable;
    let sb_width = reserved_scrollbar_thickness(&style.scrollbar, style.overflow_y)
        .max(reserved_scrollbar_thickness(&style.scrollbar, style.overflow_x))
        * z;
    let (grid_template_columns, grid_template_rows) = resolve_grid_templates(style, z);
    let (grid_auto_columns, grid_auto_rows) = resolve_auto_tracks(style, z);

    Style {
        display,
        box_sizing,
        flex_direction,
        flex_wrap,
        flex_grow: style.flex_grow,
        flex_shrink: style.flex_shrink,
        flex_basis: opt_dim_intrinsic_nonneg(
            style.flex_basis,
            style.flex_basis_pct,
            style.flex_basis_intrinsic,
            z,
        ),
        align_items: map_align_items(style.align_items),
        align_self: style.align_self.map(map_align_items),
        align_content: style.align_content.map_or(default_style.align_content, map_align_content),
        justify_content: map_justify_content(style.justify_content),
        justify_items: style.justify_items.map_or(default_style.justify_items, map_align_items),
        justify_self: style.justify_self.map(map_align_items),
        grid_template_columns,
        grid_template_rows,
        grid_auto_columns,
        grid_auto_rows,
        grid_auto_flow: map_grid_auto_flow(style.grid_auto_flow),
        grid_column: convert_grid_span(style.grid_column),
        grid_row: convert_grid_span(style.grid_row),
        gap: Size {
            width: length(sanitize_nonneg(style.gap[0]) * z),
            height: length(sanitize_nonneg(style.gap[1]) * z),
        },
        size: Size {
            width: resolve_width(style, z),
            height: opt_dim_intrinsic_nonneg(
                style.height,
                style.height_pct,
                style.height_intrinsic,
                z,
            ),
        },
        min_size: Size {
            width: opt_lpa_pct_nonneg(style.min_width, style.min_width_pct, z),
            height: opt_lpa_pct_nonneg(style.min_height, style.min_height_pct, z),
        },
        max_size: Size {
            width: opt_lpa_pct_nonneg(style.max_width, style.max_width_pct, z),
            height: opt_lpa_pct_nonneg(style.max_height, style.max_height_pct, z),
        },
        aspect_ratio: style.aspect_ratio.filter(|r| r.is_finite() && *r > 0.0),
        padding: edges_lp(style.padding, z),
        margin: edges_lpa(style.margin, style.margin_auto, z),
        border: border_lp(&style.borders, z),
        inset: Rect {
            top: opt_lpa_pct(style.inset[0], style.inset_pct[0], z),
            right: opt_lpa_pct(style.inset[1], style.inset_pct[1], z),
            bottom: opt_lpa_pct(style.inset[2], style.inset_pct[2], z),
            left: opt_lpa_pct(style.inset[3], style.inset_pct[3], z),
        },
        position,
        overflow: taffy::Point {
            x: map_overflow(style.overflow_x, gutter_stable),
            y: map_overflow(style.overflow_y, gutter_stable),
        },
        scrollbar_width: sb_width,
        ..Style::default()
    }
}

fn sr_only_taffy_style(z: f32) -> Style {
    Style {
        position: Position::Absolute,
        overflow: taffy::Point {
            x: Overflow::Hidden,
            y: Overflow::Hidden,
        },
        size: Size {
            width: length(z),
            height: length(z),
        },
        ..Style::default()
    }
}

fn resolve_auto_tracks(
    style: &ComputedStyle,
    z: f32,
) -> (Vec<TrackSizingFunction>, Vec<TrackSizingFunction>) {
    if style.display == DisplayMode::Grid {
        (
            convert_auto_tracks(&style.grid_auto_columns, z),
            convert_auto_tracks(&style.grid_auto_rows, z),
        )
    } else {
        (Vec::new(), Vec::new())
    }
}

fn resolve_width(style: &ComputedStyle, z: f32) -> Dimension {
    let auto_w =
        style.width.is_none() && style.width_pct.is_none() && style.width_intrinsic.is_none();
    if matches!(style.display, DisplayMode::Inline | DisplayMode::InlineBlock) && auto_w {
        return Dimension::fit_content();
    }
    opt_dim_intrinsic_nonneg(style.width, style.width_pct, style.width_intrinsic, z)
}

const fn map_display_mode(mode: DisplayMode) -> Display {
    match mode {
        DisplayMode::Block | DisplayMode::Inline | DisplayMode::InlineBlock => Display::Block,
        DisplayMode::FlowRoot => Display::FlowRoot,
        DisplayMode::Flex => Display::Flex,
        DisplayMode::Grid => Display::Grid,
        DisplayMode::Contents | DisplayMode::None => Display::None,
    }
}

const fn map_flex_direction(dir: IrFlexDirection) -> FlexDirection {
    match dir {
        IrFlexDirection::Row => FlexDirection::Row,
        IrFlexDirection::Column => FlexDirection::Column,
        IrFlexDirection::RowReverse => FlexDirection::RowReverse,
        IrFlexDirection::ColumnReverse => FlexDirection::ColumnReverse,
    }
}

const fn map_position_mode(mode: PositionMode) -> Position {
    match mode {
        PositionMode::Static => Position::Static,
        PositionMode::Relative => Position::Relative,
        PositionMode::Absolute => Position::Absolute,
        PositionMode::Fixed => Position::Fixed,
        PositionMode::Sticky => Position::Sticky,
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

fn sanitize_nonneg(x: f32) -> f32 {
    if x.is_finite() {
        x.max(0.0)
    } else {
        0.0
    }
}

fn opt_dim_intrinsic_nonneg(
    px: Option<f32>,
    pct: Option<f32>,
    intrinsic: Option<IntrinsicSize>,
    z: f32,
) -> Dimension {
    match intrinsic {
        Some(IntrinsicSize::MinContent) => return Dimension::min_content(),
        Some(IntrinsicSize::MaxContent) => return Dimension::max_content(),
        Some(IntrinsicSize::FitContent) => return Dimension::fit_content(),
        Some(IntrinsicSize::Auto) | None => {}
    }
    opt_dim_pct_nonneg(px, pct, z)
}

fn opt_dim_pct_nonneg(px: Option<f32>, pct: Option<f32>, z: f32) -> Dimension {
    if let Some(p) = pct.filter(|x| x.is_finite()) {
        return percent(p.max(0.0));
    }
    px.filter(|x| x.is_finite()).map_or_else(auto, |x| length(x.max(0.0) * z))
}

fn opt_lpa_pct_nonneg(px: Option<f32>, pct: Option<f32>, z: f32) -> LengthPercentageAuto {
    if let Some(p) = pct.filter(|x| x.is_finite()) {
        return percent(p.max(0.0));
    }
    px.filter(|x| x.is_finite()).map_or_else(auto, |x| length(x.max(0.0) * z))
}

fn opt_lpa_pct(px: Option<f32>, pct: Option<f32>, z: f32) -> LengthPercentageAuto {
    if let Some(p) = pct.filter(|x| x.is_finite()) {
        return percent(p);
    }
    px.filter(|x| x.is_finite()).map_or_else(auto, |x| length(x * z))
}
