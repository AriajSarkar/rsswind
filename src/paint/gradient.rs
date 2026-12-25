//! Linear, radial, and conic CSS gradient sampling and rounded-rect rasterization.

use crate::ir::{Color, ColorSpace, CornerRadii, Gradient, GradientStop, Rect};

use super::border::{intersect_pixel_bounds, rounded_rect_coverage};
use super::color_math::{HueArc, blend_pixel_linear, interpolate_color};

/// Samples a sorted slice of gradient stops at normalized position `t`.
#[must_use]
pub fn sample_stops(stops: &[GradientStop], t: f32, space: ColorSpace, arc: HueArc) -> Color {
    let Some(first) = stops.first() else {
        return Color::TRANSPARENT;
    };
    if stops.len() == 1 || t <= first.position {
        return first.color;
    }
    for pair in stops.windows(2) {
        let left = pair[0];
        let right = pair[1];
        if t <= right.position {
            let span = right.position - left.position;
            let local_t = if span.abs() <= f32::EPSILON {
                1.0
            } else {
                (t - left.position) / span
            };
            return interpolate_color(left.color, right.color, local_t, space, arc);
        }
    }
    stops.last().map_or(Color::TRANSPARENT, |s| s.color)
}

/// Samples a CSS [`Gradient`] at normalized local coordinates `(u, v)` in `0.0..=1.0`.
#[must_use]
pub fn sample_gradient(gradient: &Gradient, u: f32, v: f32, arc: HueArc) -> Color {
    match gradient {
        Gradient::Linear {
            angle_deg,
            space,
            stops,
        } => {
            // CSS convention: 0deg points upward (0, -1), 90deg points right (1, 0).
            let rad = angle_deg.to_radians();
            let dx = rad.sin();
            let dy = -rad.cos();
            let half_len = 0.5 * (dx.abs() + dy.abs()).max(f32::EPSILON);
            let proj = ((u - 0.5) * dx + (v - 0.5) * dy) / (2.0 * half_len) + 0.5;
            sample_stops(stops, proj.clamp(0.0, 1.0), *space, arc)
        }
        Gradient::Radial {
            center,
            radius,
            space,
            stops,
        } => {
            let r = radius.max(1e-4);
            let dist = ((u - center[0]).hypot(v - center[1]) / r).clamp(0.0, 1.0);
            sample_stops(stops, dist, *space, arc)
        }
        Gradient::Conic {
            from_angle_deg,
            center,
            space,
            stops,
        } => {
            let dx = u - center[0];
            let dy = v - center[1];
            // Clockwise from 12 o'clock (-Y axis).
            let angle = dx.atan2(-dy).to_degrees();
            let t = (angle - from_angle_deg).rem_euclid(360.0) / 360.0;
            sample_stops(stops, t, *space, arc)
        }
    }
}

/// Rasterizes a gradient filled inside `rect` with rounded corners into straight RGBA8 `buf`.
#[allow(clippy::too_many_arguments)]
pub fn paint_gradient_rect(
    buf: &mut [u8],
    width: u32,
    height: u32,
    rect: Rect,
    radii: CornerRadii,
    gradient: &Gradient,
    arc: HueArc,
    clip: Option<Rect>,
) {
    let Some((x0, y0, x1, y1)) = intersect_pixel_bounds(width, height, rect, clip) else {
        return;
    };
    let inv_w = 1.0 / rect.width.max(1e-4);
    let inv_h = 1.0 / rect.height.max(1e-4);
    for py in y0..y1 {
        #[allow(clippy::cast_precision_loss)]
        let cy = py as f32 + 0.5;
        let v = ((cy - rect.y) * inv_h).clamp(0.0, 1.0);
        for px in x0..x1 {
            #[allow(clippy::cast_precision_loss)]
            let cx = px as f32 + 0.5;
            let cov = rounded_rect_coverage(cx, cy, rect, radii);
            if cov <= 0.0 {
                continue;
            }
            let u = ((cx - rect.x) * inv_w).clamp(0.0, 1.0);
            let sample = sample_gradient(gradient, u, v, arc);
            let idx = ((py * width + px) * 4) as usize;
            if let Some(pixel) = buf.get_mut(idx..idx + 4) {
                blend_pixel_linear(pixel, sample, cov);
            }
        }
    }
}
