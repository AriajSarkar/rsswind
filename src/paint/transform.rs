//! 2D affine transform compositing (`translate`, `scale`, `rotate`) around an element origin.

use crate::ir::{BlendMode, CornerRadii, Rect, Transform2D};

use super::blend::blend_pixel_mode;
use super::border::{intersect_pixel_bounds, rounded_rect_coverage};
use super::color_math::srgb_u8_to_linear;
use super::effects::composite_layer_over;
use super::transform_3d::{
    has_3d_transform, invert_3x3, project_point_3x3, resolve_homography_3x3,
};

/// Resolves an element's 2D affine transform matrix `[a, b, c, d, tx, ty]` in pixel coordinates
/// around `(origin_x, origin_y)` of `origin_rect` (default `0.5, 0.5`).
///
/// Maps local point `(x, y)` to destination point `(a*x + c*y + tx, b*x + d*y + ty)`.
#[must_use]
pub fn resolve_transform_matrix(transform: Transform2D, origin_rect: Rect) -> [f32; 6] {
    let ox = if transform.origin_x.is_finite() {
        transform.origin_x
    } else {
        0.5
    };
    let oy = if transform.origin_y.is_finite() {
        transform.origin_y
    } else {
        0.5
    };
    let cx = origin_rect.x + origin_rect.width * ox;
    let cy = origin_rect.y + origin_rect.height * oy;
    let tx = transform.translate_x + transform.translate_x_pct * origin_rect.width;
    let ty = transform.translate_y + transform.translate_y_pct * origin_rect.height;
    let sx = if transform.scale_x.is_finite() {
        transform.scale_x
    } else {
        1.0
    };
    let sy = if transform.scale_y.is_finite() {
        transform.scale_y
    } else {
        1.0
    };
    let rad = if transform.rotate_deg.is_finite() {
        transform.rotate_deg.to_radians()
    } else {
        0.0
    };
    let horiz_skew = if transform.skew_x_deg.is_finite() {
        transform.skew_x_deg.clamp(-85.0, 85.0).to_radians().tan()
    } else {
        0.0
    };
    let vert_skew = if transform.skew_y_deg.is_finite() {
        transform.skew_y_deg.clamp(-85.0, 85.0).to_radians().tan()
    } else {
        0.0
    };
    let (sin_r, cos_r) = rad.sin_cos();
    // Apply Scale, then Skew, then Rotate around (cx, cy).
    let s00 = sx;
    let s01 = horiz_skew * sy;
    let s10 = vert_skew * sx;
    let s11 = sy;
    let m00 = cos_r * s00 - sin_r * s10;
    let m10 = sin_r * s00 + cos_r * s10;
    let m01 = cos_r * s01 - sin_r * s11;
    let m11 = sin_r * s01 + cos_r * s11;
    let off_x = cx + tx - (m00 * cx + m01 * cy);
    let off_y = cy + ty - (m10 * cx + m11 * cy);
    [m00, m10, m01, m11, off_x, off_y]
}

/// Applies rounded-rectangle clipping directly to an offscreen layer's alpha channel in place.
pub fn clip_layer_rounded_in_place(
    layer: &mut [u8],
    width: u32,
    height: u32,
    rect: Rect,
    radii: CornerRadii,
) {
    let inner = intersect_pixel_bounds(width, height, rect, None);
    let Some((x0, y0, x1, y1)) = inner else {
        for alpha in layer.iter_mut().skip(3).step_by(4) {
            *alpha = 0;
        }
        return;
    };
    for py in 0..height {
        let row_base = (py as usize) * (width as usize) * 4;
        if py < y0 || py >= y1 {
            for px in 0..width as usize {
                if let Some(alpha) = layer.get_mut(row_base + px * 4 + 3) {
                    *alpha = 0;
                }
            }
            continue;
        }
        #[allow(clippy::cast_precision_loss)]
        let cy = py as f32 + 0.5;
        for px in 0..x0 {
            if let Some(alpha) = layer.get_mut(row_base + (px as usize) * 4 + 3) {
                *alpha = 0;
            }
        }
        for px in x0..x1 {
            #[allow(clippy::cast_precision_loss)]
            let cx = px as f32 + 0.5;
            let cov = rounded_rect_coverage(cx, cy, rect, radii);
            if cov >= 0.999 {
                continue;
            }
            if let Some(alpha) = layer.get_mut(row_base + (px as usize) * 4 + 3) {
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                {
                    *alpha = (f32::from(*alpha) * cov + 0.5).clamp(0.0, 255.0) as u8;
                }
            }
        }
        for px in x1..width {
            if let Some(alpha) = layer.get_mut(row_base + (px as usize) * 4 + 3) {
                *alpha = 0;
            }
        }
    }
}

/// Composites an offscreen straight RGBA8 layer over `dst` applying `transform` around
/// `origin_rect`'s `origin_x/y` with bilinear premultiplied-alpha filtering (`BlendMode::Normal`).
#[allow(clippy::too_many_arguments)]
pub fn composite_layer_transformed(
    dst: &mut [u8],
    src: &[u8],
    width: u32,
    height: u32,
    opacity: f32,
    clip_rect: Option<Rect>,
    clip_radii: Option<(Rect, CornerRadii)>,
    transform: Transform2D,
    origin_rect: Rect,
) {
    composite_layer_transformed_blended(
        dst,
        src,
        width,
        height,
        opacity,
        clip_rect,
        clip_radii,
        transform,
        origin_rect,
        BlendMode::Normal,
    );
}

/// Composites an offscreen straight RGBA8 layer over `dst` applying `transform` and `blend_mode`.
#[allow(clippy::too_many_arguments)]
pub fn composite_layer_transformed_blended(
    dst: &mut [u8],
    src: &[u8],
    width: u32,
    height: u32,
    opacity: f32,
    clip_rect: Option<Rect>,
    clip_radii: Option<(Rect, CornerRadii)>,
    transform: Transform2D,
    origin_rect: Rect,
    blend_mode: BlendMode,
) {
    if transform.is_identity() && blend_mode == BlendMode::Normal {
        composite_layer_over(dst, src, width, height, opacity, clip_rect, clip_radii);
        return;
    }
    let op = opacity.clamp(0.0, 1.0);
    if op <= 0.0 || width == 0 || height == 0 {
        return;
    }
    let inv_h = if has_3d_transform(transform) {
        let Some(inv) = invert_3x3(resolve_homography_3x3(transform, origin_rect)) else {
            return;
        };
        inv
    } else {
        let [a, b, c, d, tx, ty] = resolve_transform_matrix(transform, origin_rect);
        let det = a * d - b * c;
        if !det.is_finite() || det.abs() <= 1e-6 {
            return;
        }
        let inv_det = 1.0 / det;
        let ia = d * inv_det;
        let ib = -b * inv_det;
        let ic = -c * inv_det;
        let id = a * inv_det;
        [ia, ic, -(ia * tx + ic * ty), ib, id, -(ib * tx + id * ty), 0.0, 0.0, 1.0]
    };

    let (x0, y0, x1, y1) = match clip_rect {
        Some(clip) => {
            let Some(bounds) = intersect_pixel_bounds(width, height, clip, None) else {
                return;
            };
            bounds
        }
        None => (0, 0, width, height),
    };
    for py in y0..y1 {
        #[allow(clippy::cast_precision_loss)]
        let dy = py as f32 + 0.5;
        for px in x0..x1 {
            #[allow(clippy::cast_precision_loss)]
            let dx = px as f32 + 0.5;
            if let Some(clip) = clip_rect
                && !clip.contains(dx, dy)
            {
                continue;
            }
            let clip_cov = clip_radii.map_or(1.0, |(r, rad)| rounded_rect_coverage(dx, dy, r, rad));
            if clip_cov <= 1e-4 {
                continue;
            }
            let Some([sx, sy]) = project_point_3x3(inv_h, dx, dy) else {
                continue;
            };
            let Some(sample) = sample_rgba_bilinear(src, width, height, sx, sy) else {
                continue;
            };
            let idx = ((py * width + px) * 4) as usize;
            if let Some(dp) = dst.get_mut(idx..idx + 4) {
                blend_pixel_mode(dp, sample, op * clip_cov, blend_mode);
            }
        }
    }
}

fn sample_rgba_bilinear(
    src: &[u8],
    width: u32,
    height: u32,
    px: f32,
    py: f32,
) -> Option<crate::ir::Color> {
    #[allow(clippy::cast_precision_loss)]
    let (wf, hf) = (width as f32, height as f32);
    if !px.is_finite()
        || !py.is_finite()
        || px <= -0.5
        || py <= -0.5
        || px >= wf + 0.5
        || py >= hf + 0.5
    {
        return None;
    }
    let gx = px - 0.5;
    let gy = py - 0.5;
    #[allow(clippy::cast_possible_truncation)]
    let (x0, y0) = (gx.floor() as i32, gy.floor() as i32);
    #[allow(clippy::cast_precision_loss)]
    let (fx, fy) = ((gx - x0 as f32).clamp(0.0, 1.0), (gy - y0 as f32).clamp(0.0, 1.0));

    let mut acc = [0.0_f32; 4];
    let weights = [
        ((x0, y0), (1.0 - fx) * (1.0 - fy)),
        ((x0 + 1, y0), fx * (1.0 - fy)),
        ((x0, y0 + 1), (1.0 - fx) * fy),
        ((x0 + 1, y0 + 1), fx * fy),
    ];
    for ((ix, iy), w) in weights {
        if w <= 0.0 {
            continue;
        }
        #[allow(clippy::cast_possible_wrap)]
        if ix < 0 || iy < 0 || ix >= width as i32 || iy >= height as i32 {
            continue;
        }
        #[allow(clippy::cast_sign_loss)]
        let idx = ((iy as u32 * width + ix as u32) * 4) as usize;
        let Some(p) = src.get(idx..idx + 4) else {
            continue;
        };
        let a = f32::from(p[3]) / 255.0;
        if a <= 0.0 {
            continue;
        }
        acc[0] += srgb_u8_to_linear(p[0]) * a * w;
        acc[1] += srgb_u8_to_linear(p[1]) * a * w;
        acc[2] += srgb_u8_to_linear(p[2]) * a * w;
        acc[3] += a * w;
    }
    if acc[3] <= 1e-6 {
        return None;
    }
    Some(crate::ir::Color::from_linear_srgb(
        (acc[0] / acc[3]).clamp(0.0, 1.0),
        (acc[1] / acc[3]).clamp(0.0, 1.0),
        (acc[2] / acc[3]).clamp(0.0, 1.0),
        acc[3].clamp(0.0, 1.0),
    ))
}
