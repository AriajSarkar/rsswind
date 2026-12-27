//! Pure hit-testing and thumb-drag math shared by layout, paint, and UI scrollbar interaction.

use crate::ir::{Rect, ScrollbarStyle, ScrollbarWidth};

use super::scrollbar::{
    SCROLLBAR_MARGIN, SCROLLBAR_MIN_THUMB, compute_horizontal_scrollbar_ex,
    compute_vertical_scrollbar_ex, effective_scrollbar_thickness, scrollbar_corner_reserve,
};

/// Scrollbar orientation axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ScrollbarAxis {
    Vertical,
    Horizontal,
}

/// Interactive visual state for a single scrollbar axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ScrollbarInteractionState {
    #[default]
    Idle,
    Hovered,
    Active,
}

impl ScrollbarInteractionState {
    /// Builds an interaction state from per-axis hover and active flags.
    #[must_use]
    pub const fn from_flags(hovered: bool, active: bool) -> Self {
        if active {
            Self::Active
        } else if hovered {
            Self::Hovered
        } else {
            Self::Idle
        }
    }

    /// Returns `true` when the scrollbar track/thumb is expanded (`Hovered` or `Active`).
    #[must_use]
    pub const fn is_expanded(self) -> bool {
        !matches!(self, Self::Idle)
    }
}

/// Region of a scrollbar track hit by a pointer coordinate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ScrollbarHit {
    /// Track region before the thumb (page up / page left).
    TrackBefore,
    /// Draggable scrollbar thumb.
    Thumb,
    /// Track region after the thumb (page down / page right).
    TrackAfter,
}

/// Hit-tests `point` against a scroll container's vertical and horizontal overlay scrollbars using
/// the exact geometry produced by [`compute_vertical_scrollbar_ex`] and
/// [`compute_horizontal_scrollbar_ex`] (including bottom-right corner dead-zone trimming).
#[must_use]
pub fn hit_test_scrollbar(
    viewport: Rect,
    content_size: [f32; 2],
    scroll_offset: [f32; 2],
    style: ScrollbarStyle,
    point: [f32; 2],
    hovered: Option<ScrollbarAxis>,
    active: Option<ScrollbarAxis>,
) -> Option<(ScrollbarAxis, ScrollbarHit)> {
    if style.width == ScrollbarWidth::None {
        return None;
    }
    let show_v =
        content_size[1] > viewport.height + 0.5 && viewport.height > SCROLLBAR_MARGIN * 2.0;
    let show_h = content_size[0] > viewport.width + 0.5 && viewport.width > SCROLLBAR_MARGIN * 2.0;
    let state_v = ScrollbarInteractionState::from_flags(
        hovered == Some(ScrollbarAxis::Vertical),
        active == Some(ScrollbarAxis::Vertical),
    );
    let state_h = ScrollbarInteractionState::from_flags(
        hovered == Some(ScrollbarAxis::Horizontal),
        active == Some(ScrollbarAxis::Horizontal),
    );
    let reserve_v = scrollbar_corner_reserve(style, show_h, state_h.is_expanded());
    let reserve_h = scrollbar_corner_reserve(style, show_v, state_v.is_expanded());
    let [px, py] = point;

    if show_v
        && let Some(geom) = compute_vertical_scrollbar_ex(
            viewport,
            content_size[1],
            scroll_offset[1],
            style,
            state_v,
            reserve_v,
        )
    {
        let hit_left = geom.track.x - 1.0;
        let hit_right = viewport.x + viewport.width;
        if px >= hit_left
            && px <= hit_right
            && py >= geom.track.y
            && py <= geom.track.y + geom.track.height
        {
            let hit = if py < geom.thumb.y {
                ScrollbarHit::TrackBefore
            } else if py > geom.thumb.y + geom.thumb.height {
                ScrollbarHit::TrackAfter
            } else {
                ScrollbarHit::Thumb
            };
            return Some((ScrollbarAxis::Vertical, hit));
        }
    }

    if show_h
        && let Some(geom) = compute_horizontal_scrollbar_ex(
            viewport,
            content_size[0],
            scroll_offset[0],
            style,
            state_h,
            reserve_h,
        )
    {
        let hit_top = geom.track.y - 1.0;
        let hit_bottom = viewport.y + viewport.height;
        if py >= hit_top
            && py <= hit_bottom
            && px >= geom.track.x
            && px <= geom.track.x + geom.track.width
        {
            let hit = if px < geom.thumb.x {
                ScrollbarHit::TrackBefore
            } else if px > geom.thumb.x + geom.thumb.width {
                ScrollbarHit::TrackAfter
            } else {
                ScrollbarHit::Thumb
            };
            return Some((ScrollbarAxis::Horizontal, hit));
        }
    }
    None
}

/// Converts a pointer coordinate during thumb dragging into a clamped scroll offset along `axis`.
///
/// `pointer_pos` is `y` for [`ScrollbarAxis::Vertical`] or `x` for [`ScrollbarAxis::Horizontal`],
/// and `grab_offset_px` is `initial_pointer_pos - initial_thumb_start`.
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn scroll_for_thumb_drag(
    viewport: Rect,
    content_len: f32,
    style: ScrollbarStyle,
    axis: ScrollbarAxis,
    pointer_pos: f32,
    grab_offset_px: f32,
    active: bool,
    reserve_corner: f32,
) -> f32 {
    if style.width == ScrollbarWidth::None {
        return 0.0;
    }
    let _ = effective_scrollbar_thickness(style.width, active);
    let reserve = reserve_corner.max(0.0);
    let (track_start, track_len, vp_len) = match axis {
        ScrollbarAxis::Vertical => (
            viewport.y + SCROLLBAR_MARGIN,
            (viewport.height - SCROLLBAR_MARGIN * 2.0 - reserve).max(1.0),
            viewport.height,
        ),
        ScrollbarAxis::Horizontal => (
            viewport.x + SCROLLBAR_MARGIN,
            (viewport.width - SCROLLBAR_MARGIN * 2.0 - reserve).max(1.0),
            viewport.width,
        ),
    };
    let max_scroll = (content_len - vp_len).max(0.0);
    if max_scroll <= 0.0 || content_len <= 0.0 {
        return 0.0;
    }
    let ratio = (vp_len / content_len).clamp(0.0, 1.0);
    let thumb_len = (track_len * ratio).clamp(SCROLLBAR_MIN_THUMB.min(track_len), track_len);
    let travel = (track_len - thumb_len).max(0.0);
    if travel <= 1e-4 {
        return 0.0;
    }
    let frac = ((pointer_pos - grab_offset_px - track_start) / travel).clamp(0.0, 1.0);
    frac * max_scroll
}
