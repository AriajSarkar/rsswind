//! True elliptical inner border curves and diagonal miter-bevel side weights per CSS Backgrounds 3.

use crate::ir::{BorderSide, Borders, CornerRadii, LineStyle, Rect};

use super::border::clamp_corner_radii;

pub(super) fn side_width(side: BorderSide) -> f32 {
    if side.style == LineStyle::None || side.width <= 0.0 || side.color.a <= 0.0 {
        0.0
    } else {
        side.width
    }
}

/// Evaluates the exact signed distance to a rounded rectangle whose inner corners may have distinct
/// horizontal and vertical radii (`max(0, r - w_h)` vs `max(0, r - w_v)` per CSS Backgrounds 3 §5.3).
#[must_use]
pub fn sdf_elliptical_inner_box(
    px: f32,
    py: f32,
    outer_bounds: Rect,
    outer_radii: CornerRadii,
    borders: Borders,
) -> f32 {
    let outer = clamp_corner_radii(outer_bounds.width, outer_bounds.height, outer_radii);
    let tw = side_width(borders.top);
    let rw = side_width(borders.right);
    let bw = side_width(borders.bottom);
    let lw = side_width(borders.left);
    let inner = Rect {
        x: outer_bounds.x + lw,
        y: outer_bounds.y + tw,
        width: (outer_bounds.width - lw - rw).max(0.0),
        height: (outer_bounds.height - tw - bw).max(0.0),
    };
    if inner.width <= 0.0 || inner.height <= 0.0 {
        return 1.0;
    }
    let hw = inner.width * 0.5;
    let hh = inner.height * 0.5;
    let rel_horiz = px - (inner.x + hw);
    let rel_vert = py - (inner.y + hh);
    let (rad_x, rad_y) = match (rel_horiz >= 0.0, rel_vert >= 0.0) {
        (false, false) => ((outer.top_left - lw).max(0.0), (outer.top_left - tw).max(0.0)),
        (true, false) => ((outer.top_right - rw).max(0.0), (outer.top_right - tw).max(0.0)),
        (true, true) => ((outer.bottom_right - rw).max(0.0), (outer.bottom_right - bw).max(0.0)),
        (false, true) => ((outer.bottom_left - lw).max(0.0), (outer.bottom_left - bw).max(0.0)),
    };
    let rx = rad_x.min(hw);
    let ry = rad_y.min(hh);
    let ax = rel_horiz.abs();
    let ay = rel_vert.abs();
    let cx = hw - rx;
    let cy = hh - ry;
    if rx > 1e-4 && ry > 1e-4 && ax > cx && ay > cy {
        let ex = (ax - cx) / rx;
        let ey = (ay - cy) / ry;
        let norm = ex.hypot(ey);
        // Gradient-normalized distance gives uniform 1px anti-aliasing along eccentric ellipses.
        let grad = (ex / rx).hypot(ey / ry).max(1e-4);
        return (norm - 1.0) / grad;
    }
    (ax - hw).max(ay - hh)
}

/// Computes anti-aliased coverage (`0.0..=1.0`) for the elliptical inner cutout of a border box.
#[must_use]
pub fn elliptical_inner_coverage(
    px: f32,
    py: f32,
    outer_bounds: Rect,
    outer_radii: CornerRadii,
    borders: Borders,
) -> f32 {
    (0.5 - sdf_elliptical_inner_box(px, py, outer_bounds, outer_radii, borders)).clamp(0.0, 1.0)
}

/// Computes anti-aliased diagonal miter-bevel side weights `[top, right, bottom, left]` summing to
/// `1.0` so adjacent edges meet along exact diagonal seams with smooth 1px AA.
#[must_use]
pub fn miter_bevel_weights(cx: f32, cy: f32, rect: Rect, borders: Borders) -> [f32; 4] {
    let tw = side_width(borders.top);
    let rw = side_width(borders.right);
    let bw = side_width(borders.bottom);
    let lw = side_width(borders.left);
    let dt = (cy - rect.y).max(0.0);
    let dr = (rect.x + rect.width - cx).max(0.0);
    let db = (rect.y + rect.height - cy).max(0.0);
    let dl = (cx - rect.x).max(0.0);

    // Normalized edge distances: `dt/tw == dl/lw` defines the exact diagonal miter seam.
    let s = |d: f32, w: f32| {
        if w > 0.0 {
            d / w
        } else {
            f32::INFINITY
        }
    };
    let scores = [s(dt, tw), s(dr, rw), s(db, bw), s(dl, lw)];
    let best = scores.iter().copied().fold(f32::INFINITY, f32::min);
    if !best.is_finite() {
        return [0.0; 4];
    }
    let scale = [tw, rw, bw, lw];
    let mut weights = [0.0_f32; 4];
    let mut total = 0.0_f32;
    for i in 0..4 {
        if scale[i] > 0.0 && scores[i].is_finite() {
            // Convert normalized score delta into approximate pixel distance for 1px AA bevel.
            let px_gap = (scores[i] - best) * scale[i];
            let w = (0.5 - px_gap).clamp(0.0, 1.0);
            weights[i] = w;
            total += w;
        }
    }
    if total > 1e-4 {
        for w in &mut weights {
            *w /= total;
        }
    }
    weights
}
