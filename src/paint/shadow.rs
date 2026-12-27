//! Analytical `erf` rounded-rectangle box shadows, text shadows, and drop shadows.

use crate::ir::{BoxShadow, Color, CornerRadii, DropShadow, Rect, TextShadow};

use super::border::{clamp_corner_radii, rounded_rect_coverage};
use super::color_math::blend_pixel_linear;
use super::effects::gaussian_blur_alpha;

/// Fast Abramowitz–Stegun / Evan Wallace approximation of `erf(x)` (max error < 1.5e-4).
#[must_use]
pub fn erf(x: f32) -> f32 {
    let s = x.signum();
    let a = x.abs();
    let t = 1.0 + (0.278_393 + (0.230_389 + 0.078_108 * (a * a)) * a) * a;
    let t2 = t * t;
    s - s / (t2 * t2)
}

fn rounded_box_shadow_x(x: f32, y: f32, sigma: f32, corner: f32, half_size: [f32; 2]) -> f32 {
    let delta = half_size[1].min(corner + (y.abs() - half_size[1] + corner).max(0.0));
    let curved =
        half_size[0] - corner + (corner * corner - (delta - corner).powi(2)).max(0.0).sqrt();
    let inv_s = 1.0 / (sigma * core::f32::consts::SQRT_2).max(1e-4);
    0.5 * (erf((x + curved) * inv_s) - erf((x - curved) * inv_s))
}

/// Evaluates analytical Gaussian-blurred rounded-rectangle coverage (`0.0..=1.0`).
///
/// Follows the Evan Wallace / Raph Levien SDF-`erf` integral with `sigma = blur * 0.5`.
#[must_use]
pub fn rounded_rect_shadow_alpha(px: f32, py: f32, rect: Rect, radius: f32, sigma: f32) -> f32 {
    if rect.width <= 0.0 || rect.height <= 0.0 {
        return 0.0;
    }
    let half_w = rect.width * 0.5;
    let half_h = rect.height * 0.5;
    let r = radius.clamp(0.0, half_w.min(half_h));
    if sigma <= 0.05 {
        return rounded_rect_coverage(px, py, rect, CornerRadii::all(r));
    }

    let cx = px - (rect.x + half_w);
    let cy = py - (rect.y + half_h);
    let low = cy - half_h;
    let high = cy + half_h;
    let start = (-3.0 * sigma).max(low);
    let end = (3.0 * sigma).min(high);
    if end <= start {
        return 0.0;
    }

    let sample_count = ((end - start) / 1.5).ceil().clamp(4.0, 16.0);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let steps = sample_count as usize;
    let step = (end - start) / sample_count;
    let mut y = start + step * 0.5;
    let mut value = 0.0_f32;
    let gauss_norm = step / (sigma * (2.0 * core::f32::consts::PI).sqrt()).max(1e-4);
    for _ in 0..steps {
        let weight = (-0.5 * (y / sigma).powi(2)).exp() * gauss_norm;
        value += rounded_box_shadow_x(cx, cy - y, sigma, r, [half_w, half_h]) * weight;
        y += step;
    }
    value.clamp(0.0, 1.0)
}

fn quadrant_radius(px: f32, py: f32, rect: Rect, radii: CornerRadii, spread: f32) -> f32 {
    let right = px >= rect.x + rect.width * 0.5;
    let bottom = py >= rect.y + rect.height * 0.5;
    let base = match (right, bottom) {
        (false, false) => radii.top_left,
        (true, false) => radii.top_right,
        (true, true) => radii.bottom_right,
        (false, true) => radii.bottom_left,
    };
    (base + spread).max(0.0)
}

/// Renders an outer or `inset` CSS [`BoxShadow`] into straight RGBA8 `buf`.
pub fn paint_box_shadow(
    buf: &mut [u8],
    width: u32,
    height: u32,
    bounds: Rect,
    radii: CornerRadii,
    shadow: BoxShadow,
    clip: Option<Rect>,
) {
    if shadow.color.a <= 0.0 || bounds.width <= 0.0 || bounds.height <= 0.0 {
        return;
    }
    let sigma = (shadow.blur.max(0.0)) * 0.5;
    let pad = (sigma * 3.0).ceil() + 2.0;
    let clamped_outer = clamp_corner_radii(bounds.width, bounds.height, radii);

    if shadow.inset {
        paint_inset_shadow(buf, width, height, bounds, clamped_outer, shadow, sigma, clip);
        return;
    }

    let spread = shadow.spread;
    let s_rect = Rect {
        x: bounds.x + shadow.offset_x - spread,
        y: bounds.y + shadow.offset_y - spread,
        width: (bounds.width + spread * 2.0).max(0.0),
        height: (bounds.height + spread * 2.0).max(0.0),
    };
    let work = Rect {
        x: s_rect.x - pad,
        y: s_rect.y - pad,
        width: s_rect.width + pad * 2.0,
        height: s_rect.height + pad * 2.0,
    };
    let Some((x0, y0, x1, y1)) = super::border::intersect_pixel_bounds(width, height, work, clip)
    else {
        return;
    };

    for py in y0..y1 {
        #[allow(clippy::cast_precision_loss)]
        let cy = py as f32 + 0.5;
        for px in x0..x1 {
            #[allow(clippy::cast_precision_loss)]
            let cx = px as f32 + 0.5;
            let s_radius = quadrant_radius(cx, cy, s_rect, clamped_outer, spread);
            let outer_cov = rounded_rect_shadow_alpha(cx, cy, s_rect, s_radius, sigma);
            let box_cov = rounded_rect_coverage(cx, cy, bounds, clamped_outer);
            let cov = outer_cov * (1.0 - box_cov);
            if cov <= 1e-4 {
                continue;
            }
            let idx = ((py * width + px) * 4) as usize;
            if let Some(pixel) = buf.get_mut(idx..idx + 4) {
                blend_pixel_linear(pixel, shadow.color, cov);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_inset_shadow(
    buf: &mut [u8],
    width: u32,
    height: u32,
    bounds: Rect,
    clamped_outer: CornerRadii,
    shadow: BoxShadow,
    sigma: f32,
    clip: Option<Rect>,
) {
    let Some((x0, y0, x1, y1)) = super::border::intersect_pixel_bounds(width, height, bounds, clip)
    else {
        return;
    };
    let spread = shadow.spread;
    let hole = Rect {
        x: bounds.x + shadow.offset_x + spread,
        y: bounds.y + shadow.offset_y + spread,
        width: (bounds.width - spread * 2.0).max(0.0),
        height: (bounds.height - spread * 2.0).max(0.0),
    };

    for py in y0..y1 {
        #[allow(clippy::cast_precision_loss)]
        let cy = py as f32 + 0.5;
        for px in x0..x1 {
            #[allow(clippy::cast_precision_loss)]
            let cx = px as f32 + 0.5;
            let box_cov = rounded_rect_coverage(cx, cy, bounds, clamped_outer);
            if box_cov <= 1e-4 {
                continue;
            }
            let hole_r = quadrant_radius(cx, cy, hole, clamped_outer, -spread);
            let hole_alpha = rounded_rect_shadow_alpha(cx, cy, hole, hole_r, sigma);
            let cov = box_cov * (1.0 - hole_alpha);
            if cov <= 1e-4 {
                continue;
            }
            let idx = ((py * width + px) * 4) as usize;
            if let Some(pixel) = buf.get_mut(idx..idx + 4) {
                blend_pixel_linear(pixel, shadow.color, cov);
            }
        }
    }
}

/// Renders a blurred glyph-mask [`TextShadow`] onto straight RGBA8 `buf`.
#[allow(clippy::too_many_arguments)]
pub fn paint_text_shadow(
    buf: &mut [u8],
    buf_w: u32,
    buf_h: u32,
    origin_x: i32,
    origin_y: i32,
    mask: &[u8],
    mask_w: u32,
    mask_h: u32,
    shadow: TextShadow,
) {
    if shadow.color.a <= 0.0 || mask_w == 0 || mask_h == 0 {
        return;
    }
    let sigma = shadow.blur.max(0.0) * 0.5;
    let blurred = gaussian_blur_alpha(mask, mask_w, mask_h, sigma);
    #[allow(clippy::cast_possible_truncation)]
    let ox = origin_x + shadow.offset_x.round() as i32;
    #[allow(clippy::cast_possible_truncation)]
    let oy = origin_y + shadow.offset_y.round() as i32;
    composite_tinted_alpha(buf, buf_w, buf_h, ox, oy, &blurred, mask_w, mask_h, shadow.color);
}

/// Renders a colored alpha-silhouette [`DropShadow`] behind an offscreen RGBA8 layer.
#[allow(clippy::too_many_arguments)]
pub fn paint_drop_shadow(
    buf: &mut [u8],
    buf_w: u32,
    buf_h: u32,
    origin_x: i32,
    origin_y: i32,
    src_rgba: &[u8],
    src_w: u32,
    src_h: u32,
    shadow: DropShadow,
) {
    if shadow.color.a <= 0.0 || src_w == 0 || src_h == 0 {
        return;
    }
    let count = (src_w * src_h) as usize;
    let mut alpha_plane = Vec::with_capacity(count);
    for i in 0..count {
        alpha_plane.push(src_rgba.get(i * 4 + 3).copied().unwrap_or(0));
    }
    let sigma = shadow.blur.max(0.0) * 0.5;
    let blurred = gaussian_blur_alpha(&alpha_plane, src_w, src_h, sigma);
    #[allow(clippy::cast_possible_truncation)]
    let ox = origin_x + shadow.offset_x.round() as i32;
    #[allow(clippy::cast_possible_truncation)]
    let oy = origin_y + shadow.offset_y.round() as i32;
    composite_tinted_alpha(buf, buf_w, buf_h, ox, oy, &blurred, src_w, src_h, shadow.color);
}

#[allow(clippy::too_many_arguments)]
fn composite_tinted_alpha(
    buf: &mut [u8],
    buf_w: u32,
    buf_h: u32,
    ox: i32,
    oy: i32,
    alpha: &[u8],
    aw: u32,
    ah: u32,
    color: Color,
) {
    for sy in 0..ah {
        #[allow(clippy::cast_possible_wrap)]
        let dy = oy + sy as i32;
        if dy < 0 {
            continue;
        }
        #[allow(clippy::cast_sign_loss)]
        let dst_y = dy as u32;
        if dst_y >= buf_h {
            continue;
        }
        for sx in 0..aw {
            let a = alpha.get((sy * aw + sx) as usize).copied().unwrap_or(0);
            if a == 0 {
                continue;
            }
            #[allow(clippy::cast_possible_wrap)]
            let dx = ox + sx as i32;
            if dx < 0 {
                continue;
            }
            #[allow(clippy::cast_sign_loss)]
            let dst_x = dx as u32;
            if dst_x >= buf_w {
                continue;
            }
            let idx = ((dst_y * buf_w + dst_x) * 4) as usize;
            if let Some(pixel) = buf.get_mut(idx..idx + 4) {
                blend_pixel_linear(pixel, color, f32::from(a) / 255.0);
            }
        }
    }
}
