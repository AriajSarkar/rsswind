//! Linear, radial, and conic CSS gradient sampling and rounded-rect rasterization.

use crate::ir::{BlendMode, Color, ColorSpace, CornerRadii, Gradient, GradientStop, Rect};

use super::blend::blend_pixel_mode;
use super::border::{intersect_pixel_bounds, rounded_rect_coverage};
use super::color_math::{HueArc, interpolate_color};

/// Samples a slice of gradient stops (sorted or unsorted) at normalized position `t`.
#[must_use]
pub fn sample_stops(stops: &[GradientStop], t: f32, space: ColorSpace, arc: HueArc) -> Color {
    let Some(first) = stops.first() else {
        return Color::TRANSPARENT;
    };
    if stops.len() == 1 {
        return first.color;
    }
    let mut best_lo: Option<GradientStop> = None;
    let mut best_hi: Option<GradientStop> = None;
    let mut min_stop = *first;
    let mut max_stop = *first;
    for &stop in stops {
        if stop.position < min_stop.position {
            min_stop = stop;
        }
        if stop.position > max_stop.position {
            max_stop = stop;
        }
        if stop.position <= t && best_lo.is_none_or(|cur| stop.position >= cur.position) {
            best_lo = Some(stop);
        }
        if stop.position >= t && best_hi.is_none_or(|cur| stop.position <= cur.position) {
            best_hi = Some(stop);
        }
    }
    match (best_lo, best_hi) {
        (Some(left), Some(right)) => {
            let span = right.position - left.position;
            if span.abs() <= f32::EPSILON {
                return right.color;
            }
            let local_t = (t - left.position) / span;
            interpolate_color(left.color, right.color, local_t, space, arc)
        }
        (None, Some(_)) => min_stop.color,
        (Some(_) | None, None) => max_stop.color,
    }
}

/// Samples a CSS [`Gradient`] at normalized local coordinates `(u, v)` in `0.0..=1.0`.
#[must_use]
pub fn sample_gradient(gradient: &Gradient, u: f32, v: f32, arc: HueArc) -> Color {
    sample_gradient_in_rect(gradient, u, v, 1.0, 1.0, arc)
}

fn wrap_repeating_t(t: f32, stops: &[GradientStop], repeating: bool) -> f32 {
    if !repeating {
        return t.clamp(0.0, 1.0);
    }
    let Some(first) = stops.first() else {
        return t;
    };
    let mut min_p = first.position;
    let mut max_p = first.position;
    for s in stops {
        min_p = min_p.min(s.position);
        max_p = max_p.max(s.position);
    }
    let span = max_p - min_p;
    if span > 1e-4 {
        min_p + (t - min_p).rem_euclid(span)
    } else {
        min_p
    }
}

/// Samples a CSS [`Gradient`] in a target rectangle of `(rect_w, rect_h)` pixels, preserving
/// circular radial shapes (`radial_circle`) and `repeating-*` wrap periods.
#[must_use]
pub fn sample_gradient_in_rect(
    gradient: &Gradient,
    u: f32,
    v: f32,
    rect_w: f32,
    rect_h: f32,
    arc: HueArc,
) -> Color {
    match gradient {
        Gradient::Linear {
            angle_deg,
            space,
            repeating,
            stops,
            ..
        } => {
            // CSS convention: 0deg points upward (0, -1), 90deg points right (1, 0).
            let rad = angle_deg.to_radians();
            let dx = rad.sin();
            let dy = -rad.cos();
            let half_len = 0.5 * (dx.abs() + dy.abs()).max(f32::EPSILON);
            let proj = ((u - 0.5) * dx + (v - 0.5) * dy) / (2.0 * half_len) + 0.5;
            sample_stops(stops, wrap_repeating_t(proj, stops, *repeating), *space, arc)
        }
        Gradient::Radial {
            center,
            radius,
            radial_circle,
            space,
            repeating,
            stops,
            ..
        } => {
            let r = radius.max(1e-4);
            let dist = if *radial_circle && rect_w > 0.0 && rect_h > 0.0 {
                let ref_dim = rect_w.max(rect_h);
                let dx = (u - center[0]) * rect_w;
                let dy = (v - center[1]) * rect_h;
                dx.hypot(dy) / (r * ref_dim).max(1e-4)
            } else {
                (u - center[0]).hypot(v - center[1]) / r
            };
            sample_stops(stops, wrap_repeating_t(dist, stops, *repeating), *space, arc)
        }
        Gradient::Conic {
            from_angle_deg,
            center,
            space,
            repeating,
            stops,
            ..
        } => {
            let dx = u - center[0];
            let dy = v - center[1];
            // Clockwise from 12 o'clock (-Y axis).
            let angle = dx.atan2(-dy).to_degrees();
            let t = (angle - from_angle_deg).rem_euclid(360.0) / 360.0;
            sample_stops(stops, wrap_repeating_t(t, stops, *repeating), *space, arc)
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
    paint_gradient_rect_blended(
        buf,
        width,
        height,
        rect,
        radii,
        gradient,
        arc,
        BlendMode::Normal,
        clip,
    );
}

/// Rasterizes a gradient filled inside `rect` using `blend_mode` (`background-blend-mode`).
#[allow(clippy::too_many_arguments)]
pub fn paint_gradient_rect_blended(
    buf: &mut [u8],
    width: u32,
    height: u32,
    rect: Rect,
    radii: CornerRadii,
    gradient: &Gradient,
    arc: HueArc,
    blend_mode: BlendMode,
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
            let sample = sample_gradient_in_rect(gradient, u, v, rect.width, rect.height, arc);
            let idx = ((py * width + px) * 4) as usize;
            if let Some(pixel) = buf.get_mut(idx..idx + 4) {
                blend_pixel_mode(pixel, sample, cov, blend_mode);
            }
        }
    }
}
