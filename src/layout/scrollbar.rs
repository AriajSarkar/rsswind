//! Scrollbar track, thumb, and `scrollbar-gutter: stable` geometry calculations.

use crate::ir::{NodeId, OverflowMode, Rect, ScrollbarStyle, ScrollbarWidth};

/// Default logical thickness for `scrollbar-width: auto`.
pub const SCROLLBAR_WIDTH_AUTO: f32 = 12.0;

/// Default logical thickness for `scrollbar-width: thin`.
pub const SCROLLBAR_WIDTH_THIN: f32 = 6.0;

const MIN_THUMB_LENGTH: f32 = 24.0;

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

/// Returns the rendered visual thickness of a scrollbar preset.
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

/// Computes scrollbar tracks, thumbs, and reserved gutters for a container node.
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
        || (matches!(overflow_y, OverflowMode::Auto) && content_size[1] > bounds.height);
    let show_h = matches!(overflow_x, OverflowMode::Scroll)
        || (matches!(overflow_x, OverflowMode::Auto) && content_size[0] > bounds.width);
    let v_track_h = (bounds.height
        - if show_h {
            thickness
        } else {
            0.0
        })
    .max(0.0);
    let h_track_w = (bounds.width
        - if show_v {
            thickness
        } else {
            0.0
        })
    .max(0.0);

    let (vertical_track, vertical_thumb) = if show_v && v_track_h > 0.0 {
        let track = Rect {
            x: bounds.x + bounds.width - thickness,
            y: bounds.y,
            width: thickness,
            height: v_track_h,
        };
        let thumb = build_thumb(track, bounds.height, content_size[1], scroll_offset[1], true);
        (Some(track), thumb)
    } else {
        (None, None)
    };
    let (horizontal_track, horizontal_thumb) = if show_h && h_track_w > 0.0 {
        let track = Rect {
            x: bounds.x,
            y: bounds.y + bounds.height - thickness,
            width: h_track_w,
            height: thickness,
        };
        let thumb = build_thumb(track, bounds.width, content_size[0], scroll_offset[0], false);
        (Some(track), thumb)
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

fn build_thumb(
    track: Rect,
    viewport_len: f32,
    content_len: f32,
    scroll_pos: f32,
    vertical: bool,
) -> Option<Rect> {
    let track_len = if vertical {
        track.height
    } else {
        track.width
    };
    if track_len <= 0.0 || content_len <= viewport_len || content_len <= 0.0 {
        return None;
    }
    let ratio = (viewport_len / content_len).clamp(0.0, 1.0);
    let thumb_len = (track_len * ratio).max(MIN_THUMB_LENGTH).min(track_len);
    let max_scroll = (content_len - viewport_len).max(1.0);
    let progress = (scroll_pos / max_scroll).clamp(0.0, 1.0);
    let offset = (track_len - thumb_len).max(0.0) * progress;
    Some(if vertical {
        Rect {
            x: track.x,
            y: track.y + offset,
            width: track.width,
            height: thumb_len,
        }
    } else {
        Rect {
            x: track.x + offset,
            y: track.y,
            width: thumb_len,
            height: track.height,
        }
    })
}
