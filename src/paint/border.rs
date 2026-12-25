//! Anisotropic rounded borders and corner radius clamping.

use crate::ir::{BorderSide, Borders, CornerRadii, LineStyle, Rect};

use super::color_math::blend_pixel_linear;

pub use super::outline::{RingSpec, paint_outline, paint_ring};

/// Proportionally scales corner radii per CSS Backgrounds 3 so adjacent radii never overlap.
#[must_use]
pub fn clamp_corner_radii(width: f32, height: f32, radii: CornerRadii) -> CornerRadii {
    let w = width.max(0.0);
    let h = height.max(0.0);
    let tl = radii.top_left.max(0.0);
    let tr = radii.top_right.max(0.0);
    let br = radii.bottom_right.max(0.0);
    let bl = radii.bottom_left.max(0.0);

    let check = |sum: f32, limit: f32, cur: f32| -> f32 {
        if sum > limit && sum > 0.0 {
            cur.min(limit / sum)
        } else {
            cur
        }
    };
    let mut scale = check(tl + tr, w, 1.0);
    scale = check(bl + br, w, scale);
    scale = check(tl + bl, h, scale);
    scale = check(tr + br, h, scale);

    CornerRadii {
        top_left: tl * scale,
        top_right: tr * scale,
        bottom_right: br * scale,
        bottom_left: bl * scale,
    }
}

/// Signed distance to a rounded rectangle with independent corner radii (`< 0` inside).
#[must_use]
pub fn sdf_rounded_rect(px: f32, py: f32, rect: Rect, radii: CornerRadii) -> f32 {
    let hw = rect.width.max(0.0) * 0.5;
    let hh = rect.height.max(0.0) * 0.5;
    let rx = px - (rect.x + hw);
    let ry = py - (rect.y + hh);
    let clamped = clamp_corner_radii(rect.width, rect.height, radii);
    let r = match (rx >= 0.0, ry >= 0.0) {
        (false, false) => clamped.top_left,
        (true, false) => clamped.top_right,
        (true, true) => clamped.bottom_right,
        (false, true) => clamped.bottom_left,
    };
    let qx = rx.abs() - hw + r;
    let qy = ry.abs() - hh + r;
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r
}

/// Anti-aliased coverage (`0.0..=1.0`) for a rounded rectangle at pixel center `(px, py)`.
#[must_use]
pub fn rounded_rect_coverage(px: f32, py: f32, rect: Rect, radii: CornerRadii) -> f32 {
    if rect.width <= 0.0 || rect.height <= 0.0 {
        return 0.0;
    }
    (0.5 - sdf_rounded_rect(px, py, rect, radii)).clamp(0.0, 1.0)
}

/// Computes clipped integer pixel bounds `[x0, y0, x1, y1)` for a target rectangle.
#[must_use]
pub fn intersect_pixel_bounds(
    buf_w: u32,
    buf_h: u32,
    rect: Rect,
    clip: Option<Rect>,
) -> Option<(u32, u32, u32, u32)> {
    let mut left = rect.x;
    let mut top = rect.y;
    let mut right = rect.x + rect.width.max(0.0);
    let mut bottom = rect.y + rect.height.max(0.0);
    if let Some(c) = clip {
        left = left.max(c.x);
        top = top.max(c.y);
        right = right.min(c.x + c.width.max(0.0));
        bottom = bottom.min(c.y + c.height.max(0.0));
    }
    #[allow(clippy::cast_precision_loss)]
    let max_w = buf_w as f32;
    #[allow(clippy::cast_precision_loss)]
    let max_h = buf_h as f32;
    left = left.floor().clamp(0.0, max_w);
    top = top.floor().clamp(0.0, max_h);
    right = right.ceil().clamp(0.0, max_w);
    bottom = bottom.ceil().clamp(0.0, max_h);
    if right <= left || bottom <= top {
        return None;
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    Some((left as u32, top as u32, right as u32, bottom as u32))
}

/// Computes the inner cutout box and radii after subtracting anisotropic border widths.
#[must_use]
pub fn inner_border_box(bounds: Rect, radii: CornerRadii, borders: Borders) -> (Rect, CornerRadii) {
    let outer = clamp_corner_radii(bounds.width, bounds.height, radii);
    let tw = side_width(borders.top);
    let rw = side_width(borders.right);
    let bw = side_width(borders.bottom);
    let lw = side_width(borders.left);
    let inner_rect = Rect {
        x: bounds.x + lw,
        y: bounds.y + tw,
        width: (bounds.width - lw - rw).max(0.0),
        height: (bounds.height - tw - bw).max(0.0),
    };
    let inner_radii = CornerRadii {
        top_left: (outer.top_left - lw.max(tw)).max(0.0),
        top_right: (outer.top_right - rw.max(tw)).max(0.0),
        bottom_right: (outer.bottom_right - rw.max(bw)).max(0.0),
        bottom_left: (outer.bottom_left - lw.max(bw)).max(0.0),
    };
    (inner_rect, clamp_corner_radii(inner_rect.width, inner_rect.height, inner_radii))
}

fn side_width(side: BorderSide) -> f32 {
    if side.style == LineStyle::None || side.width <= 0.0 || side.color.a <= 0.0 {
        0.0
    } else {
        side.width
    }
}

fn pick_border_side(cx: f32, cy: f32, rect: Rect, borders: Borders) -> (BorderSide, f32) {
    let dl = (cx - rect.x).max(0.0) / side_width(borders.left).max(1e-3);
    let dr = (rect.x + rect.width - cx).max(0.0) / side_width(borders.right).max(1e-3);
    let dt = (cy - rect.y).max(0.0) / side_width(borders.top).max(1e-3);
    let db = (rect.y + rect.height - cy).max(0.0) / side_width(borders.bottom).max(1e-3);
    let mut best = (borders.top, dt, cx - rect.x);
    if db < best.1 {
        best = (borders.bottom, db, cx - rect.x);
    }
    if dl < best.1 {
        best = (borders.left, dl, cy - rect.y);
    }
    if dr < best.1 {
        best = (borders.right, dr, cy - rect.y);
    }
    (best.0, best.2)
}

pub(crate) fn dash_mask(style: LineStyle, along: f32, width: f32) -> f32 {
    let w = width.max(1.0);
    match style {
        LineStyle::None => 0.0,
        LineStyle::Solid => 1.0,
        LineStyle::Dashed => {
            if along.rem_euclid(w * 4.0) < w * 2.5 {
                1.0
            } else {
                0.0
            }
        }
        LineStyle::Dotted => {
            if along.rem_euclid(w * 2.0) < w {
                1.0
            } else {
                0.0
            }
        }
    }
}

/// Paints uniform or mixed per-side borders with rounded inner cutout.
pub fn paint_borders(
    buf: &mut [u8],
    width: u32,
    height: u32,
    bounds: Rect,
    radii: CornerRadii,
    borders: Borders,
    clip: Option<Rect>,
) {
    let has_any = side_width(borders.top) > 0.0
        || side_width(borders.right) > 0.0
        || side_width(borders.bottom) > 0.0
        || side_width(borders.left) > 0.0;
    if !has_any {
        return;
    }
    let Some((x0, y0, x1, y1)) = intersect_pixel_bounds(width, height, bounds, clip) else {
        return;
    };
    let outer_r = clamp_corner_radii(bounds.width, bounds.height, radii);
    let (inner, inner_r) = inner_border_box(bounds, outer_r, borders);

    for py in y0..y1 {
        #[allow(clippy::cast_precision_loss)]
        let cy = py as f32 + 0.5;
        for px in x0..x1 {
            #[allow(clippy::cast_precision_loss)]
            let cx = px as f32 + 0.5;
            let outer_cov = rounded_rect_coverage(cx, cy, bounds, outer_r);
            if outer_cov <= 0.0 {
                continue;
            }
            let ring_cov = (outer_cov - rounded_rect_coverage(cx, cy, inner, inner_r)).max(0.0);
            if ring_cov <= 1e-4 {
                continue;
            }
            let (side, along) = pick_border_side(cx, cy, bounds, borders);
            if side.style == LineStyle::None || side.width <= 0.0 {
                continue;
            }
            let cov = ring_cov * dash_mask(side.style, along, side.width);
            let idx = ((py * width + px) * 4) as usize;
            if cov > 1e-4
                && let Some(pixel) = buf.get_mut(idx..idx + 4)
            {
                blend_pixel_linear(pixel, side.color, cov);
            }
        }
    }
}
