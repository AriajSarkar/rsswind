//! CSS `text-decoration` line painting (`underline`, `line-through`, `overline`) with
//! `from-font` metrics and `text-decoration-skip-ink` descender clearing.

use parley::Layout;

use crate::ir::{
    LineStyle, Rect, TEXT_DECO_LINE_THROUGH, TEXT_DECO_OVERLINE, TEXT_DECO_UNDERLINE, TextStyle,
};

use super::border::intersect_pixel_bounds;
use super::color_math::blend_pixel_linear;
use super::outline::{stroke_dash_alpha, wavy_stroke_alpha};

/// Draws active `text-decoration` lines aligned to each shaped `parley` line's metrics.
#[allow(clippy::too_many_arguments)]
pub(super) fn paint_text_decorations(
    buf: &mut [u8],
    buf_w: u32,
    buf_h: u32,
    origin_x: f32,
    origin_y: f32,
    layout: &Layout<()>,
    line_offsets: &[(f32, f32)],
    style: &TextStyle,
    layout_scale: f32,
    target_scale: f32,
    clip: Option<Rect>,
    glyph_mask: Option<(&[u8], i32, i32, u32, u32)>,
) {
    let flags = style.decoration_line;
    if flags == 0 {
        return;
    }
    let color = style.decoration_color.unwrap_or(style.color);
    if color.a <= 0.0 {
        return;
    }
    let font_metrics =
        layout.lines().next().and_then(|l| l.runs().next()).map(|r| *r.font_metrics());
    let thickness = if style.decoration_thickness_from_font {
        font_metrics.map_or_else(
            || (style.font_size / 14.0).max(1.0) * target_scale,
            |fm| fm.underline_size.max(1.0) * layout_scale,
        )
    } else {
        style
            .decoration_thickness
            .filter(|t| t.is_finite() && *t > 0.0)
            .unwrap_or_else(|| (style.font_size / 14.0).max(1.0))
            * target_scale
    };
    let underline_offset = style.decoration_offset.map_or_else(
        || {
            font_metrics
                .map_or(2.0 * target_scale, |fm| (-fm.underline_offset).max(1.0) * layout_scale)
        },
        |off| off * target_scale,
    );
    let skip_mask = style.decoration_skip_ink.then_some(glyph_mask).flatten();

    for (idx, line) in layout.lines().enumerate() {
        let lm = line.metrics();
        let (shift_x, shift_y) = line_offsets.get(idx).copied().unwrap_or((0.0, 0.0));
        let width = lm.advance * layout_scale;
        if width <= 0.0 {
            continue;
        }
        let baseline = origin_y + lm.baseline * layout_scale + shift_y;
        let ascent = (lm.baseline - lm.block_min_coord).max(0.0) * layout_scale;
        let x0 = origin_x + lm.offset * layout_scale + shift_x;
        if flags & TEXT_DECO_UNDERLINE != 0 {
            let line_y = baseline + underline_offset;
            draw_deco_stroke(
                buf,
                buf_w,
                buf_h,
                x0,
                line_y,
                width,
                thickness,
                style.decoration_style,
                color,
                clip,
                skip_mask,
            );
        }
        if flags & TEXT_DECO_LINE_THROUGH != 0 {
            let line_y = baseline - ascent * 0.32;
            draw_deco_stroke(
                buf,
                buf_w,
                buf_h,
                x0,
                line_y,
                width,
                thickness,
                style.decoration_style,
                color,
                clip,
                None,
            );
        }
        if flags & TEXT_DECO_OVERLINE != 0 {
            let line_y = baseline - ascent;
            draw_deco_stroke(
                buf,
                buf_w,
                buf_h,
                x0,
                line_y,
                width,
                thickness,
                style.decoration_style,
                color,
                clip,
                None,
            );
        }
    }
}

/// Computes non-ink horizontal `[start, end]` segments along an underline band `(y_center, span_h)`
/// so both CPU and GPU backends can stroke identical `text-decoration-skip-ink` gaps.
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn compute_skip_ink_segments(
    x_start: f32,
    width: f32,
    y_center: f32,
    span_h: f32,
    glyph_mask: (&[u8], i32, i32, u32, u32),
) -> Vec<(f32, f32)> {
    if width <= 0.0 || span_h <= 0.0 {
        return Vec::new();
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let x0 = x_start.floor().max(0.0) as u32;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let x1 = (x_start + width).ceil().max(0.0) as u32;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let y0 = (y_center - span_h * 0.5).floor().max(0.0) as u32;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let y1 = (y_center + span_h * 0.5).ceil().max(0.0) as u32;
    let mut segments = Vec::new();
    let mut open: Option<u32> = None;
    for px in x0..x1 {
        let hits = (y0..y1.max(y0 + 1)).any(|py| mask_hits_ink(glyph_mask, px, py));
        match (open, hits) {
            (None, false) => open = Some(px),
            (Some(s), true) => {
                #[allow(clippy::cast_precision_loss)]
                segments.push((s as f32, px as f32));
                open = None;
            }
            _ => {}
        }
    }
    if let Some(s) = open {
        #[allow(clippy::cast_precision_loss)]
        segments.push((s as f32, x1 as f32));
    }
    segments
}

fn mask_hits_ink(mask: (&[u8], i32, i32, u32, u32), px: u32, py: u32) -> bool {
    let (data, ox, oy, mw, mh) = mask;
    #[allow(clippy::cast_possible_wrap)]
    let (rx, ry) = (px as i32 - ox, py as i32 - oy);
    for dy in -1..=1_i32 {
        let sy = ry + dy;
        if sy < 0 || sy >= mh.cast_signed() {
            continue;
        }
        for dx in -1..=1_i32 {
            let sx = rx + dx;
            if sx < 0 || sx >= mw.cast_signed() {
                continue;
            }
            #[allow(clippy::cast_sign_loss)]
            let idx = (sy as u32 * mw + sx as u32) as usize;
            if data.get(idx).copied().unwrap_or(0) > 48 {
                return true;
            }
        }
    }
    false
}

#[allow(clippy::too_many_arguments)]
fn draw_deco_stroke(
    buf: &mut [u8],
    buf_w: u32,
    buf_h: u32,
    x: f32,
    y_center: f32,
    width: f32,
    thickness: f32,
    line_style: LineStyle,
    color: crate::ir::Color,
    clip: Option<Rect>,
    skip_mask: Option<(&[u8], i32, i32, u32, u32)>,
) {
    let (span_h, eff_width) = match line_style {
        LineStyle::Double => {
            let dw = (thickness * 3.0).max(3.0);
            (dw, dw)
        }
        LineStyle::Wavy => {
            let amp = (thickness * 1.1).max(1.5);
            ((amp * 2.0 + thickness).max(4.0), thickness.max(1.0))
        }
        _ => (thickness.max(1.0), thickness.max(1.0)),
    };
    let rect = Rect {
        x,
        y: y_center - span_h * 0.5,
        width,
        height: span_h,
    };
    let Some((x0, y0, x1, y1)) = intersect_pixel_bounds(buf_w, buf_h, rect, clip) else {
        return;
    };
    for py in y0..y1 {
        #[allow(clippy::cast_precision_loss)]
        let cy = py as f32 + 0.5;
        let across = cy - y_center;
        let vert_cov = (span_h * 0.5 + 0.5 - across.abs()).clamp(0.0, 1.0);
        if vert_cov <= 1e-4 {
            continue;
        }
        for px in x0..x1 {
            if let Some(mask) = skip_mask
                && mask_hits_ink(mask, px, py)
            {
                continue;
            }
            #[allow(clippy::cast_precision_loss)]
            let cx = px as f32 + 0.5;
            let along = cx - x;
            let pattern_cov = if line_style == LineStyle::Wavy {
                wavy_stroke_alpha(along, across, (thickness * 1.1).max(1.5), thickness.max(1.0))
            } else {
                stroke_dash_alpha(line_style, along, across, eff_width)
            };
            let cov = vert_cov * pattern_cov;
            if cov <= 1e-4 {
                continue;
            }
            let idx = ((py * buf_w + px) * 4) as usize;
            if let Some(pixel) = buf.get_mut(idx..idx + 4) {
                blend_pixel_linear(pixel, color, cov);
            }
        }
    }
}
