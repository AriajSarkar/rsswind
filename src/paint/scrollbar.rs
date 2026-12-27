//! Custom Tailwind v4.3 overlay scrollbars (`scrollbar-width`, `scrollbar-color`, hover/active
//! expand) — single source of truth shared by layout, CPU paint, GPU paint, and UI hit-testing.

use crate::ir::{Color, CornerRadii, Rect, ScrollbarStyle, ScrollbarWidth};

use super::border::{intersect_pixel_bounds, rounded_rect_coverage};
use super::color_math::blend_pixel_linear;
pub use super::scrollbar_hit::{
    ScrollbarAxis, ScrollbarHit, ScrollbarInteractionState, hit_test_scrollbar,
    scroll_for_thumb_drag,
};

/// Logical thickness for `scrollbar-width: thin` when idle.
pub const SCROLLBAR_THICKNESS_THIN: f32 = 6.0;
/// Logical thickness for `scrollbar-width: thin` when hovered or dragged.
pub const SCROLLBAR_THICKNESS_THIN_HOVER: f32 = 8.0;
/// Logical thickness for `scrollbar-width: auto` when idle.
pub const SCROLLBAR_THICKNESS_AUTO: f32 = 10.0;
/// Logical thickness for `scrollbar-width: auto` when hovered or dragged.
pub const SCROLLBAR_THICKNESS_AUTO_HOVER: f32 = 12.0;
/// Inset margin from viewport edges and gap between orthogonal tracks.
pub const SCROLLBAR_MARGIN: f32 = 2.0;
/// Minimum rendered and hit-testable thumb length in logical pixels.
pub const SCROLLBAR_MIN_THUMB: f32 = 20.0;

/// Computed track and thumb rectangles for an overlay scrollbar axis.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScrollbarDrawGeometry {
    pub track: Rect,
    pub thumb: Rect,
    pub radius: f32,
}

/// Returns the rendered track thickness in logical pixels for the given width mode and hover state.
#[must_use]
pub const fn effective_scrollbar_thickness(width: ScrollbarWidth, hovered: bool) -> f32 {
    match (width, hovered) {
        (ScrollbarWidth::None, _) => 0.0,
        (ScrollbarWidth::Thin, false) => SCROLLBAR_THICKNESS_THIN,
        (ScrollbarWidth::Thin, true) => SCROLLBAR_THICKNESS_THIN_HOVER,
        (ScrollbarWidth::Auto, false) => SCROLLBAR_THICKNESS_AUTO,
        (ScrollbarWidth::Auto, true) => SCROLLBAR_THICKNESS_AUTO_HOVER,
    }
}

/// Returns the rendered track thickness for an interactive scrollbar state (`Hovered` or `Active`
/// expands to the hover thickness).
#[must_use]
pub const fn effective_scrollbar_thickness_state(
    width: ScrollbarWidth,
    state: ScrollbarInteractionState,
) -> f32 {
    effective_scrollbar_thickness(width, !matches!(state, ScrollbarInteractionState::Idle))
}

/// Returns the bottom-right corner dead-zone length to reserve when the orthogonal scrollbar axis
/// is also visible, preventing track/thumb overlap.
#[must_use]
pub const fn scrollbar_corner_reserve(
    style: ScrollbarStyle,
    other_visible: bool,
    other_expanded: bool,
) -> f32 {
    if !other_visible || matches!(style.width, ScrollbarWidth::None) {
        return 0.0;
    }
    effective_scrollbar_thickness(style.width, other_expanded) + SCROLLBAR_MARGIN
}

/// Computes vertical overlay scrollbar track & rounded thumb geometry.
///
/// Returns `None` when `width == None` or when content fits inside the viewport.
#[must_use]
pub fn compute_vertical_scrollbar(
    viewport: Rect,
    content_height: f32,
    scroll_y: f32,
    style: ScrollbarStyle,
    hovered: bool,
) -> Option<ScrollbarDrawGeometry> {
    let state = if hovered {
        ScrollbarInteractionState::Hovered
    } else {
        ScrollbarInteractionState::Idle
    };
    compute_vertical_scrollbar_ex(viewport, content_height, scroll_y, style, state, 0.0)
}

/// Computes vertical overlay scrollbar geometry with explicit interaction state and optional
/// orthogonal corner dead-zone reservation.
#[must_use]
pub fn compute_vertical_scrollbar_ex(
    viewport: Rect,
    content_height: f32,
    scroll_y: f32,
    style: ScrollbarStyle,
    state: ScrollbarInteractionState,
    reserve_corner: f32,
) -> Option<ScrollbarDrawGeometry> {
    if style.width == ScrollbarWidth::None
        || viewport.height <= SCROLLBAR_MARGIN * 2.0
        || content_height <= viewport.height + 0.5
    {
        return None;
    }
    let thickness = effective_scrollbar_thickness_state(style.width, state);
    let reserve = reserve_corner.max(0.0);
    let track = Rect {
        x: (viewport.x + viewport.width - thickness - SCROLLBAR_MARGIN).max(viewport.x),
        y: viewport.y + SCROLLBAR_MARGIN,
        width: thickness,
        height: (viewport.height - SCROLLBAR_MARGIN * 2.0 - reserve).max(1.0),
    };
    let ratio = (viewport.height / content_height).clamp(0.0, 1.0);
    let thumb_h = (track.height * ratio).clamp(SCROLLBAR_MIN_THUMB.min(track.height), track.height);
    let max_scroll = (content_height - viewport.height).max(1e-4);
    let frac = (scroll_y / max_scroll).clamp(0.0, 1.0);
    let thumb_y = track.y + (track.height - thumb_h) * frac;
    let thumb = Rect {
        x: track.x,
        y: thumb_y,
        width: track.width,
        height: thumb_h,
    };
    Some(ScrollbarDrawGeometry {
        track,
        thumb,
        radius: thickness * 0.5,
    })
}

/// Computes horizontal overlay scrollbar track & rounded thumb geometry.
///
/// Returns `None` when `width == None` or when content fits inside the viewport.
#[must_use]
pub fn compute_horizontal_scrollbar(
    viewport: Rect,
    content_width: f32,
    scroll_x: f32,
    style: ScrollbarStyle,
    hovered: bool,
) -> Option<ScrollbarDrawGeometry> {
    let state = if hovered {
        ScrollbarInteractionState::Hovered
    } else {
        ScrollbarInteractionState::Idle
    };
    compute_horizontal_scrollbar_ex(viewport, content_width, scroll_x, style, state, 0.0)
}

/// Computes horizontal overlay scrollbar geometry with explicit interaction state and optional
/// orthogonal corner dead-zone reservation.
#[must_use]
pub fn compute_horizontal_scrollbar_ex(
    viewport: Rect,
    content_width: f32,
    scroll_x: f32,
    style: ScrollbarStyle,
    state: ScrollbarInteractionState,
    reserve_corner: f32,
) -> Option<ScrollbarDrawGeometry> {
    if style.width == ScrollbarWidth::None
        || viewport.width <= SCROLLBAR_MARGIN * 2.0
        || content_width <= viewport.width + 0.5
    {
        return None;
    }
    let thickness = effective_scrollbar_thickness_state(style.width, state);
    let reserve = reserve_corner.max(0.0);
    let track = Rect {
        x: viewport.x + SCROLLBAR_MARGIN,
        y: (viewport.y + viewport.height - thickness - SCROLLBAR_MARGIN).max(viewport.y),
        width: (viewport.width - SCROLLBAR_MARGIN * 2.0 - reserve).max(1.0),
        height: thickness,
    };
    let ratio = (viewport.width / content_width).clamp(0.0, 1.0);
    let thumb_w = (track.width * ratio).clamp(SCROLLBAR_MIN_THUMB.min(track.width), track.width);
    let max_scroll = (content_width - viewport.width).max(1e-4);
    let frac = (scroll_x / max_scroll).clamp(0.0, 1.0);
    let thumb_x = track.x + (track.width - thumb_w) * frac;
    let thumb = Rect {
        x: thumb_x,
        y: track.y,
        width: thumb_w,
        height: track.height,
    };
    Some(ScrollbarDrawGeometry {
        track,
        thumb,
        radius: thickness * 0.5,
    })
}

/// Resolves `(track_color, thumb_color)` for a scrollbar style and interaction state.
#[must_use]
pub fn resolve_scrollbar_colors(
    style: ScrollbarStyle,
    state: ScrollbarInteractionState,
) -> (Color, Color) {
    let (default_track, default_thumb) = match state {
        ScrollbarInteractionState::Idle => {
            (Color::from_srgb_u8(128, 128, 128, 24), Color::from_srgb_u8(148, 163, 184, 140))
        }
        ScrollbarInteractionState::Hovered => {
            (Color::from_srgb_u8(128, 128, 128, 44), Color::from_srgb_u8(148, 163, 184, 210))
        }
        ScrollbarInteractionState::Active => {
            (Color::from_srgb_u8(128, 128, 128, 56), Color::from_srgb_u8(148, 163, 184, 240))
        }
    };
    let track_color = style.track_color.unwrap_or(default_track);
    let thumb_color = match state {
        ScrollbarInteractionState::Idle => style.thumb_color.unwrap_or(default_thumb),
        ScrollbarInteractionState::Hovered => {
            style.hover_thumb_color.or(style.thumb_color).unwrap_or(default_thumb)
        }
        ScrollbarInteractionState::Active => {
            let base = style.hover_thumb_color.or(style.thumb_color).unwrap_or(default_thumb);
            Color {
                a: base.a.clamp(0.85, 1.0),
                ..base
            }
        }
    };
    (track_color, thumb_color)
}

/// Paints a crisp rounded overlay scrollbar track and thumb onto straight RGBA8 `buf`.
pub fn paint_vertical_scrollbar(
    buf: &mut [u8],
    width: u32,
    height: u32,
    geom: ScrollbarDrawGeometry,
    style: ScrollbarStyle,
    hovered: bool,
    clip: Option<Rect>,
) {
    let state = if hovered {
        ScrollbarInteractionState::Hovered
    } else {
        ScrollbarInteractionState::Idle
    };
    paint_vertical_scrollbar_ex(buf, width, height, geom, style, state, clip);
}

/// Paints a rounded overlay scrollbar track and thumb for an explicit [`ScrollbarInteractionState`].
pub fn paint_vertical_scrollbar_ex(
    buf: &mut [u8],
    width: u32,
    height: u32,
    geom: ScrollbarDrawGeometry,
    style: ScrollbarStyle,
    state: ScrollbarInteractionState,
    clip: Option<Rect>,
) {
    let (track_color, thumb_color) = resolve_scrollbar_colors(style, state);
    let radii = CornerRadii::all(geom.radius);
    fill_rounded_rect_linear(buf, width, height, geom.track, radii, track_color, clip);
    fill_rounded_rect_linear(buf, width, height, geom.thumb, radii, thumb_color, clip);
}

/// Paints a solid linear-light rounded rectangle onto straight RGBA8 `buf`.
pub fn fill_rounded_rect_linear(
    buf: &mut [u8],
    width: u32,
    height: u32,
    rect: Rect,
    radii: CornerRadii,
    color: Color,
    clip: Option<Rect>,
) {
    if color.a <= 0.0 || rect.width <= 0.0 || rect.height <= 0.0 {
        return;
    }
    let Some((x0, y0, x1, y1)) = intersect_pixel_bounds(width, height, rect, clip) else {
        return;
    };
    for py in y0..y1 {
        #[allow(clippy::cast_precision_loss)]
        let cy = py as f32 + 0.5;
        for px in x0..x1 {
            #[allow(clippy::cast_precision_loss)]
            let cx = px as f32 + 0.5;
            let cov = rounded_rect_coverage(cx, cy, rect, radii);
            if cov <= 1e-4 {
                continue;
            }
            let idx = ((py * width + px) * 4) as usize;
            if let Some(pixel) = buf.get_mut(idx..idx + 4) {
                blend_pixel_linear(pixel, color, cov);
            }
        }
    }
}
