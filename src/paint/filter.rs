//! CSS Filter Effects 1 linear-light color transforms and backdrop filtering.

use crate::ir::{Color, CornerRadii, FilterOps, Rect};

use super::blur::gaussian_blur_rgba;
use super::border::{intersect_pixel_bounds, rounded_rect_coverage};
use super::color_math::{blend_pixel_linear, linear_to_srgb_u8, srgb_u8_to_linear};

/// Merges a legacy scalar `blur_radius` with a structured [`FilterOps`] record.
#[must_use]
pub fn merge_filter_ops(blur_radius: f32, ops: FilterOps) -> FilterOps {
    let b = blur_radius.max(0.0);
    FilterOps {
        blur: ops.blur.max(b),
        ..ops
    }
}

/// Scales only pixel-length fields of [`FilterOps`] (i.e. `blur`) by `dpi_scale`.
#[must_use]
pub fn scale_filter_ops(ops: FilterOps, scale: f32) -> FilterOps {
    FilterOps {
        blur: ops.blur.max(0.0) * scale,
        ..ops
    }
}

/// Applies a [`FilterOps`] pipeline (blur + color matrix) to a straight RGBA8 buffer in place.
pub fn apply_filter_ops_rgba(buf: &mut [u8], width: u32, height: u32, ops: FilterOps) {
    if width == 0 || height == 0 || ops.is_identity() {
        return;
    }
    if ops.blur > 0.05 {
        let blurred = gaussian_blur_rgba(buf, width, height, ops.blur * 0.5);
        if blurred.len() == buf.len() {
            buf.copy_from_slice(&blurred);
        }
    }
    if !ops.has_color_matrix() {
        return;
    }
    let matrix = ColorFilterParams::from_ops(ops);
    let has_opacity = (matrix.opacity - 1.0).abs() > 1e-4;
    for pixel in buf.as_chunks_mut::<4>().0 {
        if pixel[3] == 0 {
            continue;
        }
        let rgb =
            [srgb_u8_to_linear(pixel[0]), srgb_u8_to_linear(pixel[1]), srgb_u8_to_linear(pixel[2])];
        let out = matrix.apply_linear(rgb);
        pixel[0] = linear_to_srgb_u8(out[0]);
        pixel[1] = linear_to_srgb_u8(out[1]);
        pixel[2] = linear_to_srgb_u8(out[2]);
        if has_opacity {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            {
                pixel[3] = (f32::from(pixel[3]) * matrix.opacity + 0.5).clamp(0.0, 255.0) as u8;
            }
        }
    }
}

/// Applies CSS `backdrop-filter` (`blur` + color transforms) behind `rect` inside `radii`.
pub fn apply_backdrop_filters(
    buf: &mut [u8],
    width: u32,
    height: u32,
    rect: Rect,
    radii: CornerRadii,
    ops: FilterOps,
    clip: Option<Rect>,
) {
    if ops.is_identity() || rect.width <= 0.0 || rect.height <= 0.0 {
        return;
    }
    let Some((dx0, dy0, dx1, dy1)) = intersect_pixel_bounds(width, height, rect, clip) else {
        return;
    };
    let sigma = ops.blur.max(0.0) * 0.5;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let pad = if sigma > 0.05 {
        (sigma * 3.0).ceil().clamp(1.0, 48.0) as u32
    } else {
        0
    };
    let sx0 = dx0.saturating_sub(pad);
    let sy0 = dy0.saturating_sub(pad);
    let sx1 = (dx1 + pad).min(width);
    let sy1 = (dy1 + pad).min(height);
    let sw = sx1.saturating_sub(sx0);
    let sh = sy1.saturating_sub(sy0);
    let Some(region_bytes) = (sw as usize).checked_mul(sh as usize).and_then(|p| p.checked_mul(4))
    else {
        return;
    };
    if sw == 0 || sh == 0 {
        return;
    }
    let mut region = Vec::new();
    if region.try_reserve_exact(region_bytes).is_err() {
        return;
    }
    region.resize(region_bytes, 0_u8);
    let row_bytes = (sw as usize) * 4;
    for ry in 0..sh {
        let src_start = (((sy0 + ry) * width + sx0) * 4) as usize;
        let dst_start = (ry * sw * 4) as usize;
        if let (Some(src_row), Some(dst_row)) = (
            buf.get(src_start..src_start + row_bytes),
            region.get_mut(dst_start..dst_start + row_bytes),
        ) {
            dst_row.copy_from_slice(src_row);
        }
    }
    apply_filter_ops_rgba(&mut region, sw, sh, ops);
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
                (region.get(b_idx..b_idx + 4), buf.get_mut(d_idx..d_idx + 4))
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

struct ColorFilterParams {
    brightness: f32,
    contrast: f32,
    grayscale: f32,
    saturate: f32,
    invert: f32,
    sepia: f32,
    opacity: f32,
    hue_cos: f32,
    hue_sin: f32,
    has_hue: bool,
}

impl ColorFilterParams {
    fn from_ops(ops: FilterOps) -> Self {
        let hue_rad = ops.hue_rotate_deg.to_radians();
        let (hue_sin, hue_cos) = hue_rad.sin_cos();
        Self {
            brightness: ops.brightness.max(0.0),
            contrast: ops.contrast.max(0.0),
            grayscale: ops.grayscale.clamp(0.0, 1.0),
            saturate: ops.saturate.max(0.0),
            invert: ops.invert.clamp(0.0, 1.0),
            sepia: ops.sepia.clamp(0.0, 1.0),
            opacity: ops.opacity.clamp(0.0, 1.0),
            hue_cos,
            hue_sin,
            has_hue: ops.hue_rotate_deg.abs() > 1e-4,
        }
    }

    fn apply_linear(&self, mut rgb: [f32; 3]) -> [f32; 3] {
        if (self.grayscale - 0.0).abs() > 1e-4 {
            let lum = 0.212_6 * rgb[0] + 0.715_2 * rgb[1] + 0.072_2 * rgb[2];
            let amount = self.grayscale;
            for ch in &mut rgb {
                *ch = *ch + (lum - *ch) * amount;
            }
        }
        if (self.sepia - 0.0).abs() > 1e-4 {
            let [red, green, blue] = rgb;
            let sr = 0.393 * red + 0.769 * green + 0.189 * blue;
            let sg = 0.349 * red + 0.686 * green + 0.168 * blue;
            let sb = 0.272 * red + 0.534 * green + 0.131 * blue;
            let amount = self.sepia;
            rgb = [
                red + (sr - red) * amount,
                green + (sg - green) * amount,
                blue + (sb - blue) * amount,
            ];
        }
        if (self.saturate - 1.0).abs() > 1e-4 {
            let lum = 0.212_6 * rgb[0] + 0.715_2 * rgb[1] + 0.072_2 * rgb[2];
            for ch in &mut rgb {
                *ch = lum + (*ch - lum) * self.saturate;
            }
        }
        if self.has_hue {
            let [red, green, blue] = rgb;
            let c = self.hue_cos;
            let s = self.hue_sin;
            rgb = [
                red * (0.213 + c * 0.787 - s * 0.213)
                    + green * (0.715 - c * 0.715 - s * 0.715)
                    + blue * (0.072 - c * 0.072 + s * 0.928),
                red * (0.213 - c * 0.213 + s * 0.143)
                    + green * (0.715 + c * 0.285 + s * 0.140)
                    + blue * (0.072 - c * 0.072 - s * 0.283),
                red * (0.213 - c * 0.213 - s * 0.787)
                    + green * (0.715 - c * 0.715 + s * 0.715)
                    + blue * (0.072 + c * 0.928 + s * 0.072),
            ];
        }
        if (self.brightness - 1.0).abs() > 1e-4 {
            for ch in &mut rgb {
                *ch *= self.brightness;
            }
        }
        if (self.contrast - 1.0).abs() > 1e-4 {
            for ch in &mut rgb {
                *ch = (*ch - 0.5) * self.contrast + 0.5;
            }
        }
        if (self.invert - 0.0).abs() > 1e-4 {
            let amount = self.invert;
            for ch in &mut rgb {
                let inv = 1.0 - ch.clamp(0.0, 1.0);
                *ch = *ch + (inv - *ch) * amount;
            }
        }
        [rgb[0].clamp(0.0, 1.0), rgb[1].clamp(0.0, 1.0), rgb[2].clamp(0.0, 1.0)]
    }
}
