//! Alpha-composited RGBA8 image/icon blitting with `object-fit` and rounded clipping.

use crate::ir::{Color, CornerRadii, ObjectFit, Rect, RgbaImage};

use super::border::{intersect_pixel_bounds, rounded_rect_coverage};
use super::color_math::{blend_pixel_linear, srgb_u8_to_linear};

/// Paints an [`RgbaImage`] into `rect` with `object_fit`, centered `[0.5, 0.5]` position,
/// rounded corners, and `clip`.
#[allow(clippy::too_many_arguments)]
pub fn paint_image_rect(
    buf: &mut [u8],
    buf_w: u32,
    buf_h: u32,
    rect: Rect,
    radii: CornerRadii,
    image: &RgbaImage,
    object_fit: ObjectFit,
    clip: Option<Rect>,
) {
    paint_image_rect_pos(buf, buf_w, buf_h, rect, radii, image, object_fit, [0.5, 0.5], clip);
}

/// Paints an [`RgbaImage`] into `rect` with `object_fit`, `object_position`, rounded corners, and
/// `clip`.
#[allow(clippy::too_many_arguments)]
pub fn paint_image_rect_pos(
    buf: &mut [u8],
    buf_w: u32,
    buf_h: u32,
    rect: Rect,
    radii: CornerRadii,
    image: &RgbaImage,
    object_fit: ObjectFit,
    object_position: [f32; 2],
    clip: Option<Rect>,
) {
    if image.width == 0 || image.height == 0 || rect.width <= 0.0 || rect.height <= 0.0 {
        return;
    }
    let Some(expected) = (image.width as usize)
        .checked_mul(image.height as usize)
        .and_then(|px| px.checked_mul(4))
    else {
        return;
    };
    if image.rgba.len() < expected {
        return;
    }
    let Some((x0, y0, x1, y1)) = intersect_pixel_bounds(buf_w, buf_h, rect, clip) else {
        return;
    };
    let (draw_rect, uv_rect) =
        resolve_object_fit_pos(rect, image.width, image.height, object_fit, object_position);
    if draw_rect.width <= 0.0 || draw_rect.height <= 0.0 {
        return;
    }
    #[allow(clippy::cast_precision_loss)]
    let exact_1to1 = (draw_rect.width - image.width as f32).abs() < 0.01
        && (draw_rect.height - image.height as f32).abs() < 0.01
        && (draw_rect.x - draw_rect.x.round()).abs() < 0.01
        && (draw_rect.y - draw_rect.y.round()).abs() < 0.01;

    for py in y0..y1 {
        #[allow(clippy::cast_precision_loss)]
        let cy = py as f32 + 0.5;
        if cy < draw_rect.y || cy > draw_rect.y + draw_rect.height {
            continue;
        }
        let v_norm = ((cy - draw_rect.y) / draw_rect.height).clamp(0.0, 1.0);
        let sv = uv_rect[1] + v_norm * uv_rect[3];
        for px in x0..x1 {
            #[allow(clippy::cast_precision_loss)]
            let cx = px as f32 + 0.5;
            if cx < draw_rect.x || cx > draw_rect.x + draw_rect.width {
                continue;
            }
            let cov = rounded_rect_coverage(cx, cy, rect, radii);
            if cov <= 1e-4 {
                continue;
            }
            let u_norm = ((cx - draw_rect.x) / draw_rect.width).clamp(0.0, 1.0);
            let su = uv_rect[0] + u_norm * uv_rect[2];
            let sample = if exact_1to1 {
                sample_nearest(image, su, sv)
            } else {
                sample_bilinear(image, su, sv)
            };
            let Some(color) = sample else {
                continue;
            };
            let idx = ((py * buf_w + px) * 4) as usize;
            if let Some(pixel) = buf.get_mut(idx..idx + 4) {
                blend_pixel_linear(pixel, color, cov);
            }
        }
    }
}

/// Computes `(destination_rect, [u0, v0, uw, vh])` for CSS `object-fit` centered at `[0.5, 0.5]`.
#[must_use]
pub fn resolve_object_fit(
    bounds: Rect,
    src_w: u32,
    src_h: u32,
    fit: ObjectFit,
) -> (Rect, [f32; 4]) {
    resolve_object_fit_pos(bounds, src_w, src_h, fit, [0.5, 0.5])
}

/// Computes `(destination_rect, [u0, v0, uw, vh])` for CSS `object-fit` + `object-position`.
#[must_use]
pub fn resolve_object_fit_pos(
    bounds: Rect,
    src_w: u32,
    src_h: u32,
    fit: ObjectFit,
    position: [f32; 2],
) -> (Rect, [f32; 4]) {
    #[allow(clippy::cast_precision_loss)]
    let (sw, sh) = (src_w.max(1) as f32, src_h.max(1) as f32);
    let px = if position[0].is_finite() {
        position[0].clamp(0.0, 1.0)
    } else {
        0.5
    };
    let py = if position[1].is_finite() {
        position[1].clamp(0.0, 1.0)
    } else {
        0.5
    };
    let src_aspect = sw / sh;
    let dst_aspect = bounds.width / bounds.height.max(1e-4);
    match fit {
        ObjectFit::Fill => (bounds, [0.0, 0.0, 1.0, 1.0]),
        ObjectFit::Contain => {
            let (w, h) = if src_aspect > dst_aspect {
                (bounds.width, bounds.width / src_aspect)
            } else {
                (bounds.height * src_aspect, bounds.height)
            };
            (
                Rect {
                    x: bounds.x + (bounds.width - w) * px,
                    y: bounds.y + (bounds.height - h) * py,
                    width: w,
                    height: h,
                },
                [0.0, 0.0, 1.0, 1.0],
            )
        }
        ObjectFit::Cover => {
            let (uw, vh) = if src_aspect > dst_aspect {
                (dst_aspect / src_aspect, 1.0)
            } else {
                (1.0, src_aspect / dst_aspect)
            };
            (bounds, [(1.0 - uw) * px, (1.0 - vh) * py, uw, vh])
        }
        ObjectFit::None => {
            let vis_w = bounds.width.min(sw);
            let vis_h = bounds.height.min(sh);
            let (dst_x, u0, uw) = if sw <= bounds.width {
                (bounds.x + (bounds.width - sw) * px, 0.0, 1.0)
            } else {
                let frac = vis_w / sw;
                (bounds.x, (1.0 - frac) * px, frac)
            };
            let (dst_y, v0, vh) = if sh <= bounds.height {
                (bounds.y + (bounds.height - sh) * py, 0.0, 1.0)
            } else {
                let frac = vis_h / sh;
                (bounds.y, (1.0 - frac) * py, frac)
            };
            (
                Rect {
                    x: dst_x,
                    y: dst_y,
                    width: vis_w,
                    height: vis_h,
                },
                [u0, v0, uw, vh],
            )
        }
        ObjectFit::ScaleDown => {
            let chosen = if sw <= bounds.width && sh <= bounds.height {
                ObjectFit::None
            } else {
                ObjectFit::Contain
            };
            resolve_object_fit_pos(bounds, src_w, src_h, chosen, [px, py])
        }
    }
}

fn sample_nearest(image: &RgbaImage, tex_u: f32, tex_v: f32) -> Option<Color> {
    #[allow(clippy::cast_precision_loss)]
    let sx = (tex_u * image.width as f32)
        .floor()
        .clamp(0.0, image.width.saturating_sub(1) as f32);
    #[allow(clippy::cast_precision_loss)]
    let sy = (tex_v * image.height as f32)
        .floor()
        .clamp(0.0, image.height.saturating_sub(1) as f32);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let idx = ((sy as u32 * image.width + sx as u32) * 4) as usize;
    let pixel = image.rgba.get(idx..idx + 4)?;
    (pixel[3] > 0).then(|| Color::from_srgb_u8(pixel[0], pixel[1], pixel[2], pixel[3]))
}

pub(super) fn sample_image_bilinear(image: &RgbaImage, u: f32, v: f32) -> Option<Color> {
    sample_bilinear(image, u, v)
}

fn sample_bilinear(image: &RgbaImage, u: f32, v: f32) -> Option<Color> {
    #[allow(clippy::cast_precision_loss)]
    let max_x = image.width.saturating_sub(1) as f32;
    #[allow(clippy::cast_precision_loss)]
    let max_y = image.height.saturating_sub(1) as f32;
    #[allow(clippy::cast_precision_loss)]
    let gx = (u * image.width as f32 - 0.5).clamp(0.0, max_x);
    #[allow(clippy::cast_precision_loss)]
    let gy = (v * image.height as f32 - 0.5).clamp(0.0, max_y);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let (x0, y0) = (gx.floor() as u32, gy.floor() as u32);
    let x1 = (x0 + 1).min(image.width.saturating_sub(1));
    let y1 = (y0 + 1).min(image.height.saturating_sub(1));
    #[allow(clippy::cast_precision_loss)]
    let (fx, fy) = (gx - x0 as f32, gy - y0 as f32);

    let mut acc = [0.0_f32; 4];
    for (ix, iy, w) in [
        (x0, y0, (1.0 - fx) * (1.0 - fy)),
        (x1, y0, fx * (1.0 - fy)),
        (x0, y1, (1.0 - fx) * fy),
        (x1, y1, fx * fy),
    ] {
        let idx = ((iy * image.width + ix) * 4) as usize;
        let Some(p) = image.rgba.get(idx..idx + 4) else {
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
    Some(Color::from_linear_srgb(
        (acc[0] / acc[3]).clamp(0.0, 1.0),
        (acc[1] / acc[3]).clamp(0.0, 1.0),
        (acc[2] / acc[3]).clamp(0.0, 1.0),
        acc[3].clamp(0.0, 1.0),
    ))
}
