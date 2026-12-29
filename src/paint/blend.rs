//! CSS Compositing and Blending Level 1/2 separable, non-separable, and plus blend modes.

use crate::ir::{BlendMode, Color};

use super::color_math::{blend_pixel_linear, linear_to_srgb_u8, srgb_u8_to_linear};

/// Evaluates a separable CSS blend mode for a single normalized linear-light channel pair.
///
/// Non-separable (`Hue`, `Saturation`, `Color`, `Luminosity`) and compositing (`PlusDarker`,
/// `PlusLighter`) modes require full RGB triples; use [`blend_rgb_mode`] or [`blend_pixel_mode`]
/// for exact evaluation.
#[must_use]
pub fn blend_channel(backdrop: f32, source: f32, mode: BlendMode) -> f32 {
    let cb = backdrop.clamp(0.0, 1.0);
    let cs = source.clamp(0.0, 1.0);
    match mode {
        BlendMode::Normal
        | BlendMode::Hue
        | BlendMode::Saturation
        | BlendMode::Color
        | BlendMode::Luminosity => cs,
        BlendMode::Multiply => cb * cs,
        BlendMode::Screen => cb + cs - cb * cs,
        BlendMode::Overlay => hard_light(cs, cb),
        BlendMode::Darken => cb.min(cs),
        BlendMode::Lighten => cb.max(cs),
        BlendMode::ColorDodge => {
            if cb <= 0.0 {
                0.0
            } else if cs >= 1.0 {
                1.0
            } else {
                (cb / (1.0 - cs)).min(1.0)
            }
        }
        BlendMode::ColorBurn => {
            if cb >= 1.0 {
                1.0
            } else if cs <= 0.0 {
                0.0
            } else {
                1.0 - ((1.0 - cb) / cs).min(1.0)
            }
        }
        BlendMode::HardLight => hard_light(cb, cs),
        BlendMode::SoftLight => {
            if cs <= 0.5 {
                cb - (1.0 - 2.0 * cs) * cb * (1.0 - cb)
            } else {
                let d_val = if cb <= 0.25 {
                    ((16.0 * cb - 12.0) * cb + 4.0) * cb
                } else {
                    cb.sqrt()
                };
                cb + (2.0 * cs - 1.0) * (d_val - cb)
            }
        }
        BlendMode::Difference => (cb - cs).abs(),
        BlendMode::Exclusion => cb + cs - 2.0 * cb * cs,
        BlendMode::PlusLighter => (cb + cs).min(1.0),
        BlendMode::PlusDarker => (cb + cs - 1.0).max(0.0),
    }
}

/// Evaluates any CSS blend mode across linear-light RGB triples (including W3C L2 non-separable
/// `Hue`, `Saturation`, `Color`, and `Luminosity`).
#[must_use]
pub fn blend_rgb_mode(backdrop: [f32; 3], source: [f32; 3], mode: BlendMode) -> [f32; 3] {
    let cb =
        [backdrop[0].clamp(0.0, 1.0), backdrop[1].clamp(0.0, 1.0), backdrop[2].clamp(0.0, 1.0)];
    let cs = [source[0].clamp(0.0, 1.0), source[1].clamp(0.0, 1.0), source[2].clamp(0.0, 1.0)];
    match mode {
        BlendMode::Hue => set_lum(set_sat(cs, sat(cb)), lum(cb)),
        BlendMode::Saturation => set_lum(set_sat(cb, sat(cs)), lum(cb)),
        BlendMode::Color => set_lum(cs, lum(cb)),
        BlendMode::Luminosity => set_lum(cb, lum(cs)),
        _ => [
            blend_channel(cb[0], cs[0], mode),
            blend_channel(cb[1], cs[1], mode),
            blend_channel(cb[2], cs[2], mode),
        ],
    }
}

fn hard_light(cb: f32, cs: f32) -> f32 {
    if cs <= 0.5 {
        2.0 * cb * cs
    } else {
        1.0 - 2.0 * (1.0 - cb) * (1.0 - cs)
    }
}

fn lum(c: [f32; 3]) -> f32 {
    0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2]
}

fn sat(c: [f32; 3]) -> f32 {
    c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2])
}

fn clip_color(mut c: [f32; 3]) -> [f32; 3] {
    let l = lum(c);
    let lo = c[0].min(c[1]).min(c[2]);
    let hi = c[0].max(c[1]).max(c[2]);
    if lo < 0.0 && l > lo {
        let scale = l / (l - lo);
        for ch in &mut c {
            *ch = l + (*ch - l) * scale;
        }
    }
    if hi > 1.0 && hi > l {
        let scale = (1.0 - l) / (hi - l);
        for ch in &mut c {
            *ch = l + (*ch - l) * scale;
        }
    }
    c
}

fn set_lum(c: [f32; 3], target: f32) -> [f32; 3] {
    let delta = target - lum(c);
    clip_color([c[0] + delta, c[1] + delta, c[2] + delta])
}

fn set_sat(c: [f32; 3], target_sat: f32) -> [f32; 3] {
    let mut order = [0_usize, 1, 2];
    order.sort_by(|&a, &b| c[a].total_cmp(&c[b]));
    let (lo, mid, hi) = (order[0], order[1], order[2]);
    let mut out = [0.0_f32; 3];
    if c[hi] > c[lo] {
        out[mid] = ((c[mid] - c[lo]) * target_sat) / (c[hi] - c[lo]);
        out[hi] = target_sat;
    }
    out
}

/// Fills a rounded rectangle using linear-light compositing with any CSS [`BlendMode`].
#[allow(clippy::too_many_arguments)]
pub fn fill_rounded_rect_blended(
    buf: &mut [u8],
    buf_w: u32,
    buf_h: u32,
    rect: crate::ir::Rect,
    radii: crate::ir::CornerRadii,
    color: Color,
    blend_mode: BlendMode,
    clip: Option<crate::ir::Rect>,
) {
    if color.a <= 0.0 || rect.width <= 0.0 || rect.height <= 0.0 {
        return;
    }
    if blend_mode == BlendMode::Normal {
        super::scrollbar::fill_rounded_rect_linear(buf, buf_w, buf_h, rect, radii, color, clip);
        return;
    }
    let Some((x0, y0, x1, y1)) = super::border::intersect_pixel_bounds(buf_w, buf_h, rect, clip)
    else {
        return;
    };
    for py in y0..y1 {
        #[allow(clippy::cast_precision_loss)]
        let cy = py as f32 + 0.5;
        for px in x0..x1 {
            #[allow(clippy::cast_precision_loss)]
            let cx = px as f32 + 0.5;
            let cov = super::border::rounded_rect_coverage(cx, cy, rect, radii);
            if cov <= 1e-4 {
                continue;
            }
            let idx = ((py * buf_w + px) * 4) as usize;
            if let Some(pixel) = buf.get_mut(idx..idx + 4) {
                blend_pixel_mode(pixel, color, cov, blend_mode);
            }
        }
    }
}

/// Composites linear-light `src` with `coverage` and `mode` over straight RGBA8 `dst`.
pub fn blend_pixel_mode(dst: &mut [u8], src: Color, coverage: f32, mode: BlendMode) {
    if mode == BlendMode::Normal {
        blend_pixel_linear(dst, src, coverage);
        return;
    }
    let sa = (src.a * coverage).clamp(0.0, 1.0);
    if sa <= 0.0 || dst.len() < 4 {
        return;
    }
    let da = f32::from(dst[3]) / 255.0;
    let db = [srgb_u8_to_linear(dst[0]), srgb_u8_to_linear(dst[1]), srgb_u8_to_linear(dst[2])];
    let sb = [src.r.clamp(0.0, 1.0), src.g.clamp(0.0, 1.0), src.b.clamp(0.0, 1.0)];
    if mode == BlendMode::PlusLighter {
        let out_a = (sa + da).min(1.0);
        if out_a <= 1e-6 {
            dst[0..4].fill(0);
            return;
        }
        for idx in 0..3 {
            let premul = (sa * sb[idx] + da * db[idx]).min(out_a);
            dst[idx] = linear_to_srgb_u8((premul / out_a).clamp(0.0, 1.0));
        }
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        {
            dst[3] = (out_a * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
        }
        return;
    }
    if mode == BlendMode::PlusDarker {
        let out_a = (sa + da).min(1.0);
        if out_a <= 1e-6 {
            dst[0..4].fill(0);
            return;
        }
        for idx in 0..3 {
            let premul = (sa * sb[idx] + da * db[idx] - out_a).max(0.0);
            dst[idx] = linear_to_srgb_u8((premul / out_a).clamp(0.0, 1.0));
        }
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        {
            dst[3] = (out_a * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
        }
        return;
    }
    let out_a = sa + da * (1.0 - sa);
    if out_a <= 1e-6 {
        dst[0..4].fill(0);
        return;
    }
    let blended = blend_rgb_mode(db, sb, mode);
    let src_rem = 1.0 - sa;
    let dst_rem = 1.0 - da;
    for idx in 0..3 {
        let premul = sa * dst_rem * sb[idx] + da * src_rem * db[idx] + sa * da * blended[idx];
        dst[idx] = linear_to_srgb_u8((premul / out_a).clamp(0.0, 1.0));
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    {
        dst[3] = (out_a * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
    }
}
