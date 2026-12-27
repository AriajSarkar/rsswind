//! True 3x horizontally oversampled RGB subpixel glyph coverage masks with 5-tap FIR filtering.
//!
//! **Upstream gap bridge (`vello_cpu 0.5.0` / `vello_gpu 0.5.0`):** `vello_cpu` and `vello_gpu`
//! rasterize grayscale glyph coverage masks only (no native LCD/RGB subpixel glyph run mode).
//! This module stays strictly on public `vello_cpu` APIs (zero `unsafe`, no fork) by scaling vector
//! glyph outlines 3x horizontally into an alpha plane and applying a balanced `[1, 2, 3, 2, 1] / 9`
//! FIR filter into `[cov_r, cov_g, cov_b, max_cov]`. Remove this bridge once upstream `vello` /
//! `glifo` exposes native RGB subpixel glyph masks.

use parley::{Layout, PositionedLayoutItem};
use vello_cpu::color::{AlphaColor, Srgb};
use vello_cpu::kurbo::Affine;
use vello_cpu::peniko::ImageAlphaType;
use vello_cpu::{Glyph, Pixmap, RenderContext, Resources};

use crate::ir::Color;

use super::text_blend::blend_glyph_lcd_linear;

/// True 3x horizontally oversampled RGB subpixel glyph coverage mask.
///
/// Each pixel stores `[cov_r, cov_g, cov_b, max_cov]` in `0..=255` so both CPU linear-light LCD
/// compositing and GPU `wgpu` dual-source / backdrop-sample passes share the exact same mask.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RgbSubpixelMask {
    /// Mask width in physical pixels.
    pub width: u32,
    /// Mask height in physical pixels.
    pub height: u32,
    /// Row-major `width * height * 4` bytes: `[cov_r, cov_g, cov_b, max_cov]`.
    pub rgba: Vec<u8>,
}

/// Applies a balanced 5-tap FIR color-fringe filter (`[1, 2, 3, 2, 1] / 9`) to a 3x horizontally
/// oversampled single-channel coverage plane of size `(width * 3) x height`.
#[must_use]
pub fn fir_filter_3x_to_rgb(subpixel_alpha: &[u8], width: u32, height: u32) -> RgbSubpixelMask {
    let sub_w = (width as usize).saturating_mul(3);
    let mut out = vec![0_u8; (width as usize).saturating_mul(height as usize).saturating_mul(4)];
    if width == 0 || height == 0 || subpixel_alpha.len() < sub_w.saturating_mul(height as usize) {
        return RgbSubpixelMask {
            width,
            height,
            rgba: out,
        };
    }
    let w = width as usize;
    let h = height as usize;
    let max_sx = sub_w - 1;
    let weights: [(isize, u32); 5] = [(-2, 1), (-1, 2), (0, 3), (1, 2), (2, 1)];
    for py in 0..h {
        let row = py * sub_w;
        for px in 0..w {
            let mut rgb = [0_u8; 3];
            for (ch, slot) in rgb.iter_mut().enumerate() {
                let center = px * 3 + ch;
                let mut acc = 0_u32;
                for (offset, weight) in weights {
                    #[allow(clippy::cast_possible_wrap)]
                    let idx = (center as isize + offset).clamp(0, max_sx as isize);
                    #[allow(clippy::cast_sign_loss)]
                    let sample = u32::from(subpixel_alpha[row + idx as usize]);
                    acc += sample * weight;
                }
                #[allow(clippy::cast_possible_truncation)]
                {
                    *slot = ((acc + 4) / 9).min(255) as u8;
                }
            }
            let max_cov = rgb[0].max(rgb[1]).max(rgb[2]);
            let dst = (py * w + px) * 4;
            out[dst] = rgb[0];
            out[dst + 1] = rgb[1];
            out[dst + 2] = rgb[2];
            out[dst + 3] = max_cov;
        }
    }
    RgbSubpixelMask {
        width,
        height,
        rgba: out,
    }
}

/// Rasterizes a shaped `parley::Layout` into a real 3x horizontally oversampled
/// [`RgbSubpixelMask`] using `vello_cpu` glyph outline scaling (no grayscale-shift approximation).
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn rasterize_rgb_subpixel_mask(
    layout: &Layout<()>,
    mask_w: u16,
    mask_h: u16,
    scale: f32,
    physical_target: bool,
    line_offsets: &[(f32, f32)],
) -> RgbSubpixelMask {
    let sub_w_u32 = u32::from(mask_w).saturating_mul(3);
    let inv_scale = if physical_target {
        1.0
    } else {
        1.0 / scale
    };
    let Ok(sub_w) = u16::try_from(sub_w_u32) else {
        // Fall back to 1x grayscale mask when 3x width exceeds `u16::MAX` (avoids blank output).
        let alpha = render_glyph_alpha(layout, mask_w, mask_h, inv_scale, inv_scale, line_offsets);
        let mut rgba = Vec::with_capacity(alpha.len() * 4);
        for a in alpha {
            rgba.extend_from_slice(&[a, a, a, a]);
        }
        return RgbSubpixelMask {
            width: u32::from(mask_w),
            height: u32::from(mask_h),
            rgba,
        };
    };
    let sub_alpha =
        render_glyph_alpha(layout, sub_w, mask_h, 3.0 * inv_scale, inv_scale, line_offsets);
    fir_filter_3x_to_rgb(&sub_alpha, u32::from(mask_w), u32::from(mask_h))
}

fn render_glyph_alpha(
    layout: &Layout<()>,
    width: u16,
    height: u16,
    scale_x: f32,
    scale_y: f32,
    line_offsets: &[(f32, f32)],
) -> Vec<u8> {
    let mut ctx = RenderContext::new(width, height);
    let mut resources = Resources::new();
    ctx.set_paint(AlphaColor::<Srgb>::from_rgba8(255, 255, 255, 255));
    ctx.set_transform(Affine::scale_non_uniform(f64::from(scale_x), f64::from(scale_y)));
    for (idx, line) in layout.lines().enumerate() {
        let (shift_x, shift_y) = line_offsets.get(idx).copied().unwrap_or((0.0, 0.0));
        for item in line.items() {
            let PositionedLayoutItem::GlyphRun(run) = item else {
                continue;
            };
            let run_ref = run.run();
            let glyphs = run.positioned_glyphs().map(|g| Glyph {
                id: g.id,
                x: g.x + shift_x,
                y: g.y + shift_y,
            });
            let coords: Vec<i16> =
                run_ref.normalized_coords().iter().map(|c| c.to_bits()).collect();
            let mut gb = ctx
                .glyph_run(&mut resources, run_ref.font())
                .font_size(run_ref.font_size())
                .hint(true)
                .normalized_coords(&coords);
            if let Some(skew) = run_ref.synthesis().skew() {
                gb = gb.glyph_transform(Affine::skew(f64::from(skew.tan()), 0.0));
            }
            let _ = gb.fill_glyphs(glyphs);
        }
    }
    ctx.flush();
    let mut pixmap = Pixmap::new(width, height);
    ctx.render(&mut pixmap, &mut resources);
    let rgba = pixmap.take_rgba8(ImageAlphaType::Alpha);
    rgba.as_chunks::<4>().0.iter().map(|p| p[3]).collect()
}

/// Composites a true 3x [`RgbSubpixelMask`] onto an opaque straight-RGBA8 destination buffer.
#[allow(clippy::too_many_arguments)]
pub fn composite_rgb_subpixel_mask(
    buf: &mut [u8],
    buf_w: u32,
    buf_h: u32,
    origin_x: i32,
    origin_y: i32,
    mask: &RgbSubpixelMask,
    fg: Color,
    ppem: f32,
    clip: Option<crate::ir::Rect>,
) {
    for sy in 0..mask.height {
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
        for sx in 0..mask.width {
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
            let midx = ((sy * mask.width + sx) * 4) as usize;
            let Some(mpx) = mask.rgba.get(midx..midx + 4) else {
                continue;
            };
            if mpx[3] == 0 {
                continue;
            }
            let idx = ((dst_y * buf_w + dst_x) * 4) as usize;
            let Some(pixel) = buf.get_mut(idx..idx + 4) else {
                continue;
            };
            if pixel[3] == 255 {
                let cov_rgb = [
                    f32::from(mpx[0]) / 255.0,
                    f32::from(mpx[1]) / 255.0,
                    f32::from(mpx[2]) / 255.0,
                ];
                blend_glyph_lcd_linear(pixel, fg, cov_rgb, ppem);
            } else {
                super::text_blend::blend_glyph_coverage_linear(
                    pixel,
                    fg,
                    f32::from(mpx[3]) / 255.0,
                    ppem,
                );
            }
        }
    }
}
