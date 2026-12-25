//! Custom Tailwind v4.3 overlay scrollbars (`scrollbar-width`, `scrollbar-color`, hover expand).

use crate::ir::{Color, CornerRadii, Rect, ScrollbarStyle, ScrollbarWidth};

use super::border::{intersect_pixel_bounds, rounded_rect_coverage};
use super::color_math::blend_pixel_linear;

/// Computed track and thumb rectangles for a vertical overlay scrollbar.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScrollbarDrawGeometry {
    pub track: Rect,
    pub thumb: Rect,
    pub radius: f32,
}

/// Returns the rendered track thickness in logical pixels for the given width mode and hover state.
#[must_use]
pub fn effective_scrollbar_thickness(width: ScrollbarWidth, hovered: bool) -> f32 {
    match (width, hovered) {
        (ScrollbarWidth::None, _) => 0.0,
        (ScrollbarWidth::Thin, false) => 6.0,
        (ScrollbarWidth::Thin, true) => 8.0,
        (ScrollbarWidth::Auto, false) => 10.0,
        (ScrollbarWidth::Auto, true) => 12.0,
    }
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
    if style.width == ScrollbarWidth::None
        || viewport.height <= 4.0
        || content_height <= viewport.height + 0.5
    {
        return None;
    }
    let thickness = effective_scrollbar_thickness(style.width, hovered);
    let margin = 2.0_f32;
    let track = Rect {
        x: (viewport.x + viewport.width - thickness - margin).max(viewport.x),
        y: viewport.y + margin,
        width: thickness,
        height: (viewport.height - margin * 2.0).max(1.0),
    };
    let ratio = (viewport.height / content_height).clamp(0.0, 1.0);
    let thumb_h = (track.height * ratio).clamp(18.0_f32.min(track.height), track.height);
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
    let default_track = if hovered {
        Color::from_srgb_u8(128, 128, 128, 44)
    } else {
        Color::from_srgb_u8(128, 128, 128, 24)
    };
    let default_thumb = if hovered {
        Color::from_srgb_u8(148, 163, 184, 210)
    } else {
        Color::from_srgb_u8(148, 163, 184, 140)
    };
    let track_color = style.track_color.unwrap_or(default_track);
    let thumb_color = style.thumb_color.unwrap_or(default_thumb);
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
