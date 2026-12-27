//! Backdrop-filter readback, rounded clipping, alpha masking, and opacity layer compositing.

use crate::ir::{Color, CornerRadii, MaskMode, MaskSpec, Rect};

use super::border::{intersect_pixel_bounds, rounded_rect_coverage};
use super::color_math::blend_pixel_linear;
use super::mask::{MaskGeometry, evaluate_mask_factor_ex};

pub use super::blur::{gaussian_blur_alpha, gaussian_blur_rgba};

/// Reads back background pixels behind `rect`, applies 2-pass Gaussian blur, and writes back
/// inside the rounded-rectangle coverage mask (CSS `backdrop-filter: blur()`).
pub fn apply_backdrop_blur(
    buf: &mut [u8],
    width: u32,
    height: u32,
    rect: Rect,
    radii: CornerRadii,
    blur_radius: f32,
    clip: Option<Rect>,
) {
    let sigma = blur_radius.max(0.0) * 0.5;
    if sigma <= 0.05 || rect.width <= 0.0 || rect.height <= 0.0 {
        return;
    }
    let Some((dx0, dy0, dx1, dy1)) = intersect_pixel_bounds(width, height, rect, clip) else {
        return;
    };
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let pad = (sigma * 3.0).ceil().clamp(1.0, 48.0) as u32;
    let sx0 = dx0.saturating_sub(pad);
    let sy0 = dy0.saturating_sub(pad);
    let sx1 = (dx1 + pad).min(width);
    let sy1 = (dy1 + pad).min(height);
    let sw = sx1.saturating_sub(sx0);
    let sh = sy1.saturating_sub(sy0);
    if sw == 0 || sh == 0 {
        return;
    }

    let mut region = vec![0_u8; (sw as usize) * (sh as usize) * 4];
    for ry in 0..sh {
        let src_start = (((sy0 + ry) * width + sx0) * 4) as usize;
        let dst_start = (ry * sw * 4) as usize;
        let row_bytes = (sw as usize) * 4;
        if let (Some(src_row), Some(dst_row)) = (
            buf.get(src_start..src_start + row_bytes),
            region.get_mut(dst_start..dst_start + row_bytes),
        ) {
            dst_row.copy_from_slice(src_row);
        }
    }

    let blurred = gaussian_blur_rgba(&region, sw, sh, sigma);
    for py in dy0..dy1 {
        #[allow(clippy::cast_precision_loss)]
        let cy = py as f32 + 0.5;
        let ry = py - sy0;
        for px in dx0..dx1 {
            #[allow(clippy::cast_precision_loss)]
            let cx = px as f32 + 0.5;
            let cov = rounded_rect_coverage(cx, cy, rect, radii);
            if cov <= 1e-4 {
                continue;
            }
            let b_idx = ((ry * sw + (px - sx0)) * 4) as usize;
            let d_idx = ((py * width + px) * 4) as usize;
            if let (Some(bp), Some(dp)) =
                (blurred.get(b_idx..b_idx + 4), buf.get_mut(d_idx..d_idx + 4))
            {
                if cov >= 0.999 {
                    dp.copy_from_slice(bp);
                } else {
                    blend_pixel_linear(dp, Color::from_srgb_u8(bp[0], bp[1], bp[2], bp[3]), cov);
                }
            }
        }
    }
}

/// Evaluates mask attenuation (`0.0..=1.0`) for Tailwind v4.1 `mask-*` specifications using
/// [`MaskMode::Alpha`] (default) or WCAG Rec. 709 [`MaskMode::Luminance`].
#[must_use]
pub fn evaluate_mask_alpha(mask: &MaskSpec, rect: Rect, px: f32, py: f32) -> f32 {
    evaluate_mask_factor(mask, MaskMode::Alpha, rect, px, py)
}

/// Evaluates mask attenuation (`0.0..=1.0`) respecting `mask_mode` (`Alpha` or `Luminance`).
#[must_use]
pub fn evaluate_mask_factor(mask: &MaskSpec, mode: MaskMode, rect: Rect, px: f32, py: f32) -> f32 {
    evaluate_mask_factor_ex(mask, mode, rect, MaskGeometry::default(), px, py)
}

/// Multiplies a layer's RGBA8 alpha channel in place by a [`MaskSpec`] in `MaskMode::Alpha`.
pub fn apply_mask_to_layer(
    layer: &mut [u8],
    width: u32,
    height: u32,
    mask: &MaskSpec,
    mask_rect: Rect,
) {
    apply_mask_to_layer_ex(
        layer,
        width,
        height,
        mask,
        MaskMode::Alpha,
        mask_rect,
        MaskGeometry::default(),
    );
}

/// Multiplies a layer's RGBA8 alpha channel in place by a [`MaskSpec`] using `mode`.
pub fn apply_mask_to_layer_with_mode(
    layer: &mut [u8],
    width: u32,
    height: u32,
    mask: &MaskSpec,
    mode: MaskMode,
    mask_rect: Rect,
) {
    apply_mask_to_layer_ex(layer, width, height, mask, mode, mask_rect, MaskGeometry::default());
}

/// Multiplies a layer's RGBA8 alpha channel in place honoring `mode` and [`MaskGeometry`].
pub fn apply_mask_to_layer_ex(
    layer: &mut [u8],
    width: u32,
    height: u32,
    mask: &MaskSpec,
    mode: MaskMode,
    mask_rect: Rect,
    geom: MaskGeometry,
) {
    if matches!(mask, MaskSpec::None) {
        return;
    }
    for py in 0..height {
        #[allow(clippy::cast_precision_loss)]
        let cy = py as f32 + 0.5;
        for px in 0..width {
            #[allow(clippy::cast_precision_loss)]
            let cx = px as f32 + 0.5;
            let idx = ((py * width + px) * 4 + 3) as usize;
            if let Some(alpha) = layer.get_mut(idx) {
                let factor = evaluate_mask_factor_ex(mask, mode, mask_rect, geom, cx, cy);
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                {
                    *alpha = (f32::from(*alpha) * factor + 0.5).clamp(0.0, 255.0) as u8;
                }
            }
        }
    }
}

/// Composites an offscreen straight RGBA8 layer over `dst` with `opacity` and rounded clip.
pub fn composite_layer_over(
    dst: &mut [u8],
    src: &[u8],
    width: u32,
    height: u32,
    opacity: f32,
    clip_rect: Option<Rect>,
    clip_radii: Option<(Rect, CornerRadii)>,
) {
    let op = opacity.clamp(0.0, 1.0);
    if op <= 0.0 {
        return;
    }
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
        let cy = py as f32 + 0.5;
        for px in x0..x1 {
            #[allow(clippy::cast_precision_loss)]
            let cx = px as f32 + 0.5;
            if let Some(c) = clip_rect
                && !c.contains(cx, cy)
            {
                continue;
            }
            let clip_cov = clip_radii.map_or(1.0, |(r, rad)| rounded_rect_coverage(cx, cy, r, rad));
            if clip_cov <= 1e-4 {
                continue;
            }
            let idx = ((py * width + px) * 4) as usize;
            let (Some(sp), Some(dp)) = (src.get(idx..idx + 4), dst.get_mut(idx..idx + 4)) else {
                continue;
            };
            if sp[3] == 0 {
                continue;
            }
            blend_pixel_linear(dp, Color::from_srgb_u8(sp[0], sp[1], sp[2], sp[3]), op * clip_cov);
        }
    }
}
