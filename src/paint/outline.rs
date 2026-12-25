//! Layout-free CSS outlines and layered Tailwind focus/status rings.

use crate::ir::{Color, CornerRadii, LineStyle, Outline, Rect};

use super::border::{dash_mask, intersect_pixel_bounds, rounded_rect_coverage};
use super::color_math::blend_pixel_linear;

/// Tailwind-style focus ring painted outside the border box without affecting layout.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct RingSpec {
    pub width: f32,
    pub offset: f32,
    pub color: Color,
    pub offset_color: Option<Color>,
}

/// Paints a layout-free CSS [`Outline`] outside the border box.
pub fn paint_outline(
    buf: &mut [u8],
    width: u32,
    height: u32,
    bounds: Rect,
    radii: CornerRadii,
    outline: Outline,
    clip: Option<Rect>,
) {
    if outline.style == LineStyle::None || outline.width <= 0.0 || outline.color.a <= 0.0 {
        return;
    }
    let inner_out = outline.offset;
    let outer_out = outline.offset + outline.width;
    let expand_rect = |d: f32| Rect {
        x: bounds.x - d,
        y: bounds.y - d,
        width: (bounds.width + d * 2.0).max(0.0),
        height: (bounds.height + d * 2.0).max(0.0),
    };
    let expand_radii = |d: f32| CornerRadii {
        top_left: (radii.top_left + d).max(0.0),
        top_right: (radii.top_right + d).max(0.0),
        bottom_right: (radii.bottom_right + d).max(0.0),
        bottom_left: (radii.bottom_left + d).max(0.0),
    };
    let outer_rect = expand_rect(outer_out);
    let inner_rect = expand_rect(inner_out);
    let outer_r = expand_radii(outer_out);
    let inner_r = expand_radii(inner_out);
    let Some((x0, y0, x1, y1)) = intersect_pixel_bounds(width, height, outer_rect, clip) else {
        return;
    };

    for py in y0..y1 {
        #[allow(clippy::cast_precision_loss)]
        let cy = py as f32 + 0.5;
        for px in x0..x1 {
            #[allow(clippy::cast_precision_loss)]
            let cx = px as f32 + 0.5;
            let cov = (rounded_rect_coverage(cx, cy, outer_rect, outer_r)
                - rounded_rect_coverage(cx, cy, inner_rect, inner_r))
            .max(0.0);
            if cov <= 1e-4 {
                continue;
            }
            let along = if (cy - outer_rect.y).abs() < outline.width
                || (outer_rect.y + outer_rect.height - cy).abs() < outline.width
            {
                cx - outer_rect.x
            } else {
                cy - outer_rect.y
            };
            let masked = cov * dash_mask(outline.style, along, outline.width);
            let idx = ((py * width + px) * 4) as usize;
            if masked > 1e-4
                && let Some(pixel) = buf.get_mut(idx..idx + 4)
            {
                blend_pixel_linear(pixel, outline.color, masked);
            }
        }
    }
}

/// Paints a layered Tailwind focus/status ring (optional offset gap + outer ring).
pub fn paint_ring(
    buf: &mut [u8],
    width: u32,
    height: u32,
    bounds: Rect,
    radii: CornerRadii,
    ring: RingSpec,
    clip: Option<Rect>,
) {
    if ring.offset > 0.0
        && let Some(gap_color) = ring.offset_color
    {
        let gap = Outline {
            width: ring.offset,
            offset: 0.0,
            color: gap_color,
            style: LineStyle::Solid,
        };
        paint_outline(buf, width, height, bounds, radii, gap, clip);
    }
    if ring.width > 0.0 && ring.color.a > 0.0 {
        let outer = Outline {
            width: ring.width,
            offset: ring.offset.max(0.0),
            color: ring.color,
            style: LineStyle::Solid,
        };
        paint_outline(buf, width, height, bounds, radii, outer, clip);
    }
}
