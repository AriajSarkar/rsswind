//! Scrollbar track, thumb, and `scrollbar-gutter: stable` geometry calculations.
//!
//! Shares sizing constants, corner dead-zone trimming, and track/thumb geometry with
//! `crate::paint::scrollbar` as the single source of truth.

use crate::ir::{NodeId, OverflowMode, Rect, ScrollbarStyle, ScrollbarWidth};
use crate::paint::scrollbar::{
    SCROLLBAR_MARGIN, SCROLLBAR_THICKNESS_AUTO, SCROLLBAR_THICKNESS_THIN,
    ScrollbarInteractionState, compute_horizontal_scrollbar_ex, compute_vertical_scrollbar_ex,
    scrollbar_corner_reserve,
};

/// Default logical thickness for `scrollbar-width: auto` (matches `paint::scrollbar`).
pub const SCROLLBAR_WIDTH_AUTO: f32 = SCROLLBAR_THICKNESS_AUTO;

/// Default logical thickness for `scrollbar-width: thin` (matches `paint::scrollbar`).
pub const SCROLLBAR_WIDTH_THIN: f32 = SCROLLBAR_THICKNESS_THIN;

/// Computed track/thumb rectangles and reserved layout gutters for a scroll container.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScrollbarGeometry {
    /// Scroll container node identifier.
    pub node_id: NodeId,
    /// Vertical scrollbar track in root coordinates, if shown.
    pub vertical_track: Option<Rect>,
    /// Vertical scrollbar thumb in root coordinates, if shown.
    pub vertical_thumb: Option<Rect>,
    /// Horizontal scrollbar track in root coordinates, if shown.
    pub horizontal_track: Option<Rect>,
    /// Horizontal scrollbar thumb in root coordinates, if shown.
    pub horizontal_thumb: Option<Rect>,
    /// Reserved layout width on the right edge (`scrollbar-gutter: stable` or `overflow-y: scroll`).
    pub reserved_right: f32,
    /// Reserved layout height on the bottom edge (`scrollbar-gutter: stable` or `overflow-x: scroll`).
    pub reserved_bottom: f32,
}

/// Returns the rendered visual thickness of a scrollbar preset when idle.
#[must_use]
pub const fn scrollbar_thickness(width: ScrollbarWidth) -> f32 {
    match width {
        ScrollbarWidth::Auto => SCROLLBAR_WIDTH_AUTO,
        ScrollbarWidth::Thin => SCROLLBAR_WIDTH_THIN,
        ScrollbarWidth::None => 0.0,
    }
}

/// Returns the layout space reserved for a scrollbar axis under CSS `scrollbar-gutter: stable`.
#[must_use]
pub const fn reserved_scrollbar_thickness(style: &ScrollbarStyle, overflow: OverflowMode) -> f32 {
    match overflow {
        OverflowMode::Scroll => scrollbar_thickness(style.width),
        OverflowMode::Auto if style.gutter_stable => scrollbar_thickness(style.width),
        OverflowMode::Visible | OverflowMode::Hidden | OverflowMode::Clip | OverflowMode::Auto => {
            0.0
        }
    }
}

/// Computes scrollbar tracks, thumbs, and reserved gutters for a container node using the shared
/// `paint::scrollbar` geometry rules (including bottom-right corner dead-zone trimming).
#[must_use]
pub fn compute_scrollbar_geometry(
    node_id: NodeId,
    bounds: Rect,
    content_size: [f32; 2],
    scroll_offset: [f32; 2],
    overflow_x: OverflowMode,
    overflow_y: OverflowMode,
    style: &ScrollbarStyle,
) -> ScrollbarGeometry {
    let reserved_right = reserved_scrollbar_thickness(style, overflow_y);
    let reserved_bottom = reserved_scrollbar_thickness(style, overflow_x);
    let thickness = scrollbar_thickness(style.width);
    if thickness <= 0.0 {
        return ScrollbarGeometry {
            node_id,
            vertical_track: None,
            vertical_thumb: None,
            horizontal_track: None,
            horizontal_thumb: None,
            reserved_right,
            reserved_bottom,
        };
    }

    let show_v = matches!(overflow_y, OverflowMode::Scroll)
        || (matches!(overflow_y, OverflowMode::Auto) && content_size[1] > bounds.height + 0.5);
    let show_h = matches!(overflow_x, OverflowMode::Scroll)
        || (matches!(overflow_x, OverflowMode::Auto) && content_size[0] > bounds.width + 0.5);
    let reserve_v = scrollbar_corner_reserve(*style, show_h, false);
    let reserve_h = scrollbar_corner_reserve(*style, show_v, false);

    let (vertical_track, vertical_thumb) = if show_v {
        if let Some(geom) = compute_vertical_scrollbar_ex(
            bounds,
            content_size[1],
            scroll_offset[1],
            *style,
            ScrollbarInteractionState::Idle,
            reserve_v,
        ) {
            (Some(geom.track), Some(geom.thumb))
        } else {
            let track = Rect {
                x: (bounds.x + bounds.width - thickness - SCROLLBAR_MARGIN).max(bounds.x),
                y: bounds.y + SCROLLBAR_MARGIN,
                width: thickness,
                height: (bounds.height - SCROLLBAR_MARGIN * 2.0 - reserve_v).max(1.0),
            };
            (Some(track), None)
        }
    } else {
        (None, None)
    };
    let (horizontal_track, horizontal_thumb) = if show_h {
        if let Some(geom) = compute_horizontal_scrollbar_ex(
            bounds,
            content_size[0],
            scroll_offset[0],
            *style,
            ScrollbarInteractionState::Idle,
            reserve_h,
        ) {
            (Some(geom.track), Some(geom.thumb))
        } else {
            let track = Rect {
                x: bounds.x + SCROLLBAR_MARGIN,
                y: (bounds.y + bounds.height - thickness - SCROLLBAR_MARGIN).max(bounds.y),
                width: (bounds.width - SCROLLBAR_MARGIN * 2.0 - reserve_h).max(1.0),
                height: thickness,
            };
            (Some(track), None)
        }
    } else {
        (None, None)
    };

    ScrollbarGeometry {
        node_id,
        vertical_track,
        vertical_thumb,
        horizontal_track,
        horizontal_thumb,
        reserved_right,
        reserved_bottom,
    }
}
