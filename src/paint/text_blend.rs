//! Linear-light gamma-correct glyph coverage blending and stem darkening.

use crate::ir::{Color, Rect, TextAaMode, TextShadow};

use super::color_math::{linear_to_srgb_u8, srgb_u8_to_linear};
use super::shadow::paint_text_shadow;

/// Relative luminance of a linear-light sRGB [`Color`].
#[must_use]
pub fn linear_luminance(c: Color) -> f32 {
    0.212_6 * c.r.clamp(0.0, 1.0) + 0.715_2 * c.g.clamp(0.0, 1.0) + 0.072_2 * c.b.clamp(0.0, 1.0)
}

/// Computes stem-darkening boost for `ppem`, phasing out smoothly to `0.0` at `72.0` PPEM.
#[must_use]
pub fn stem_darkening_gain(ppem: f32, is_dark_on_light: bool) -> f32 {
    if !is_dark_on_light || ppem >= 72.0 {
        return 0.0;
    }
    let clamped = ppem.clamp(8.0, 72.0);
    let t = ((clamped - 10.0) / 62.0).clamp(0.0, 1.0);
    0.38 * (1.0 - t) * (1.0 - t)
}

/// Applies subtle coverage stem darkening for small PPEM dark-on-light text.
#[must_use]
pub fn apply_stem_darkening(coverage: f32, ppem: f32, fg: Color, bg_linear: [f32; 3]) -> f32 {
    let cov = coverage.clamp(0.0, 1.0);
    let bg_lum = 0.212_6 * bg_linear[0] + 0.715_2 * bg_linear[1] + 0.072_2 * bg_linear[2];
    let gain = stem_darkening_gain(ppem, linear_luminance(fg) < bg_lum);
    if gain <= 0.0 {
        return cov;
    }
    (cov * (1.0 + gain * (1.0 - cov))).clamp(0.0, 1.0)
}

/// Gamma-correct linear-light glyph coverage blend over straight RGBA8 `dst`.
///
/// Blending 50% black over white yields `~188` sRGB (physical 50% energy).
pub fn blend_glyph_coverage_linear(dst: &mut [u8], fg: Color, coverage: f32, ppem: f32) {
    let raw_cov = coverage.clamp(0.0, 1.0);
    if raw_cov <= 0.0 || fg.a <= 0.0 || dst.len() < 4 {
        return;
    }
    let bg = [srgb_u8_to_linear(dst[0]), srgb_u8_to_linear(dst[1]), srgb_u8_to_linear(dst[2])];
    let da = f32::from(dst[3]) / 255.0;
    let sa = (fg.a * apply_stem_darkening(raw_cov, ppem, fg, bg)).clamp(0.0, 1.0);
    let out_a = sa + da * (1.0 - sa);
    if out_a <= 1e-6 {
        return;
    }
    let inv = 1.0 - sa;
    dst[0] = linear_to_srgb_u8((fg.r.clamp(0.0, 1.0) * sa + bg[0] * da * inv) / out_a);
    dst[1] = linear_to_srgb_u8((fg.g.clamp(0.0, 1.0) * sa + bg[1] * da * inv) / out_a);
    dst[2] = linear_to_srgb_u8((fg.b.clamp(0.0, 1.0) * sa + bg[2] * da * inv) / out_a);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    {
        dst[3] = (out_a * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
    }
}

/// Opt-in R/G/B subpixel coverage blend strictly for opaque destinations (`LcdSubpixelOpaque`).
pub fn blend_glyph_lcd_linear(dst: &mut [u8], fg: Color, cov_rgb: [f32; 3], ppem: f32) {
    if fg.a <= 0.0 || dst.len() < 4 {
        return;
    }
    let bg = [srgb_u8_to_linear(dst[0]), srgb_u8_to_linear(dst[1]), srgb_u8_to_linear(dst[2])];
    let fg_ch = [fg.r.clamp(0.0, 1.0), fg.g.clamp(0.0, 1.0), fg.b.clamp(0.0, 1.0)];
    for i in 0..3 {
        let sa = (fg.a * apply_stem_darkening(cov_rgb[i], ppem, fg, bg)).clamp(0.0, 1.0);
        dst[i] = linear_to_srgb_u8(fg_ch[i] * sa + bg[i] * (1.0 - sa));
    }
    dst[3] = 255;
}

fn sample_mask_bilinear(mask: &[u8], w: u32, h: u32, x: f32, y: u32) -> f32 {
    if w == 0 || y >= h {
        return 0.0;
    }
    #[allow(clippy::cast_precision_loss)]
    let max_x = w.saturating_sub(1) as f32;
    let cx = x.clamp(0.0, max_x);
    let x0f = cx.floor();
    let frac = cx - x0f;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let x0 = x0f as u32;
    let x1 = (x0 + 1).min(w - 1);
    let row = (y * w) as usize;
    let v0 = f32::from(mask.get(row + x0 as usize).copied().unwrap_or(0)) / 255.0;
    let v1 = f32::from(mask.get(row + x1 as usize).copied().unwrap_or(0)) / 255.0;
    v0 + (v1 - v0) * frac
}

/// Composites a grayscale glyph coverage mask with optional shadows, stem darkening, and AA mode.
#[allow(clippy::too_many_arguments)]
pub fn composite_text_mask(
    buf: &mut [u8],
    buf_w: u32,
    buf_h: u32,
    origin_x: i32,
    origin_y: i32,
    mask: &[u8],
    mask_w: u32,
    mask_h: u32,
    fg: Color,
    ppem: f32,
    aa_mode: TextAaMode,
    shadows: &[TextShadow],
    clip: Option<Rect>,
) {
    for &shadow in shadows {
        paint_text_shadow(buf, buf_w, buf_h, origin_x, origin_y, mask, mask_w, mask_h, shadow);
    }

    for sy in 0..mask_h {
        #[allow(clippy::cast_possible_wrap)]
        let dy = origin_y + sy as i32;
        if dy < 0 {
            continue;
        }
        #[allow(clippy::cast_sign_loss)]
        let dst_y = dy as u32;
        if dst_y >= buf_h {
            continue;
        }
        for sx in 0..mask_w {
            #[allow(clippy::cast_possible_wrap)]
            let dx = origin_x + sx as i32;
            if dx < 0 {
                continue;
            }
            #[allow(clippy::cast_sign_loss)]
            let dst_x = dx as u32;
            if dst_x >= buf_w {
                continue;
            }
            #[allow(clippy::cast_precision_loss)]
            if let Some(c) = clip
                && !c.contains(dst_x as f32 + 0.5, dst_y as f32 + 0.5)
            {
                continue;
            }
            let idx = ((dst_y * buf_w + dst_x) * 4) as usize;
            let Some(pixel) = buf.get_mut(idx..idx + 4) else {
                continue;
            };
            blend_mask_pixel(pixel, mask, mask_w, mask_h, sx, sy, fg, ppem, aa_mode);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn blend_mask_pixel(
    pixel: &mut [u8],
    mask: &[u8],
    mask_w: u32,
    mask_h: u32,
    sx: u32,
    sy: u32,
    fg: Color,
    ppem: f32,
    aa_mode: TextAaMode,
) {
    if aa_mode == TextAaMode::LcdSubpixelOpaque && pixel[3] == 255 {
        #[allow(clippy::cast_precision_loss)]
        let fx = sx as f32;
        let cr = sample_mask_bilinear(mask, mask_w, mask_h, fx - 0.333, sy);
        let cg = sample_mask_bilinear(mask, mask_w, mask_h, fx, sy);
        let cb = sample_mask_bilinear(mask, mask_w, mask_h, fx + 0.333, sy);
        if cr > 0.0 || cg > 0.0 || cb > 0.0 {
            blend_glyph_lcd_linear(pixel, fg, [cr, cg, cb], ppem);
        }
    } else {
        let cov = f32::from(mask.get((sy * mask_w + sx) as usize).copied().unwrap_or(0)) / 255.0;
        if cov > 0.0 {
            blend_glyph_coverage_linear(pixel, fg, cov, ppem);
        }
    }
}
