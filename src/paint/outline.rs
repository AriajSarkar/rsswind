//! Layout-free CSS outlines and layered Tailwind focus/status rings.

use crate::ir::{Color, CornerRadii, LineStyle, Outline, Rect};

use super::border::{intersect_pixel_bounds, rounded_perimeter_along, rounded_rect_coverage};
use super::color_math::blend_pixel_linear;

pub(crate) fn wavy_stroke_alpha(along: f32, across: f32, amplitude: f32, stroke_w: f32) -> f32 {
    let amp = amplitude.max(0.75);
    let period = (amp * 4.5).max(4.0);
    let wave_y = amp * (along * core::f32::consts::TAU / period).sin();
    let half_r = (stroke_w * 0.5).max(0.5);
    (half_r + 0.5 - (across - wave_y).abs()).clamp(0.0, 1.0)
}

pub(crate) fn stroke_dash_alpha(style: LineStyle, along: f32, across: f32, width: f32) -> f32 {
    let w = width.max(1.0);
    match style {
        LineStyle::None => 0.0,
        LineStyle::Solid => 1.0,
        LineStyle::Double => {
            if w < 2.5 {
                0.85
            } else {
                (across.abs() - w / 6.0 + 0.5).clamp(0.0, 1.0)
            }
        }
        LineStyle::Wavy => {
            wavy_stroke_alpha(along, across, (w * 0.35).max(0.75), (w * 0.35).max(1.0))
        }
        LineStyle::Dashed => {
            let period = w * 4.0;
            let dash_len = w * 2.5;
            let pos = along.rem_euclid(period);
            let edge = if pos <= dash_len {
                pos.min(dash_len - pos)
            } else {
                -((pos - dash_len).min(period - pos))
            };
            (edge + 0.5).clamp(0.0, 1.0)
        }
        LineStyle::Dotted => {
            let period = w * 2.0;
            let pos = along.rem_euclid(period) - w * 0.5;
            let radius = w * 0.5;
            let d = pos.hypot(across) - radius;
            (0.5 - d).clamp(0.0, 1.0)
        }
    }
}

/// Tailwind-style focus ring painted outside the border box without affecting layout.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct RingSpec {
    pub width: f32,
    pub offset: f32,
    pub color: Color,
    pub offset_color: Option<Color>,
}

/// Paints a layout-free CSS [`Outline`] outside the border box.
pub fn paint_outline(
    buf: &mut [u8],
    width: u32,
    height: u32,
    bounds: Rect,
    radii: CornerRadii,
    outline: Outline,
    clip: Option<Rect>,
) {
    if outline.style == LineStyle::None || outline.width <= 0.0 || outline.color.a <= 0.0 {
        return;
    }
    let inner_out = outline.offset;
    let outer_out = outline.offset + outline.width;
    let expand_rect = |d: f32| Rect {
        x: bounds.x - d,
        y: bounds.y - d,
        width: (bounds.width + d * 2.0).max(0.0),
        height: (bounds.height + d * 2.0).max(0.0),
    };
    let expand_corner = |r: f32, d: f32| {
        if r > 0.0 {
            (r + d).max(0.0)
        } else {
            0.0
        }
    };
    let expand_radii = |d: f32| CornerRadii {
        top_left: expand_corner(radii.top_left, d),
        top_right: expand_corner(radii.top_right, d),
        bottom_right: expand_corner(radii.bottom_right, d),
        bottom_left: expand_corner(radii.bottom_left, d),
    };
    let outer_rect = expand_rect(outer_out);
    let inner_rect = expand_rect(inner_out);
    let outer_r = expand_radii(outer_out);
    let inner_r = expand_radii(inner_out);
    let Some((x0, y0, x1, y1)) = intersect_pixel_bounds(width, height, outer_rect, clip) else {
        return;
    };

    for py in y0..y1 {
        #[allow(clippy::cast_precision_loss)]
        let cy = py as f32 + 0.5;
        for px in x0..x1 {
            #[allow(clippy::cast_precision_loss)]
            let cx = px as f32 + 0.5;
            let cov = (rounded_rect_coverage(cx, cy, outer_rect, outer_r)
                - rounded_rect_coverage(cx, cy, inner_rect, inner_r))
            .max(0.0);
            if cov <= 1e-4 {
                continue;
            }
            let (along, across) =
                if let Some(arc) = rounded_perimeter_along(cx, cy, outer_rect, outer_r) {
                    let d_out = (outer_rect.x + outer_rect.width - cx)
                        .min(cx - outer_rect.x)
                        .min(cy - outer_rect.y)
                        .min(outer_rect.y + outer_rect.height - cy);
                    (arc, d_out - outline.width * 0.5)
                } else if (cy - outer_rect.y).abs() < outline.width {
                    (cx - outer_rect.x, cy - outer_rect.y - outline.width * 0.5)
                } else if (outer_rect.y + outer_rect.height - cy).abs() < outline.width {
                    (
                        outer_rect.x + outer_rect.width - cx,
                        outer_rect.y + outer_rect.height - cy - outline.width * 0.5,
                    )
                } else if (cx - outer_rect.x).abs() < outline.width {
                    (outer_rect.y + outer_rect.height - cy, cx - outer_rect.x - outline.width * 0.5)
                } else {
                    (cy - outer_rect.y, outer_rect.x + outer_rect.width - cx - outline.width * 0.5)
                };
            let masked = cov * stroke_dash_alpha(outline.style, along, across, outline.width);
            let idx = ((py * width + px) * 4) as usize;
            if masked > 1e-4
                && let Some(pixel) = buf.get_mut(idx..idx + 4)
            {
                blend_pixel_linear(pixel, outline.color, masked);
            }
        }
    }
}

/// Paints a layered Tailwind focus/status ring (optional offset gap + outer ring).
pub fn paint_ring(
    buf: &mut [u8],
    width: u32,
    height: u32,
    bounds: Rect,
    radii: CornerRadii,
    ring: RingSpec,
    clip: Option<Rect>,
) {
    if ring.offset > 0.0
        && let Some(gap_color) = ring.offset_color
    {
        let gap = Outline {
            width: ring.offset,
            offset: 0.0,
            color: gap_color,
            style: LineStyle::Solid,
        };
        paint_outline(buf, width, height, bounds, radii, gap, clip);
    }
    if ring.width > 0.0 && ring.color.a > 0.0 {
        let outer = Outline {
            width: ring.width,
            offset: ring.offset.max(0.0),
            color: ring.color,
            style: LineStyle::Solid,
        };
        paint_outline(buf, width, height, bounds, radii, outer, clip);
    }
}

/// Paints an IR [`crate::ir::RingSpec`] (outer or `inset`, with optional offset ring gap).
pub fn paint_ir_ring(
    buf: &mut [u8],
    width: u32,
    height: u32,
    bounds: Rect,
    radii: CornerRadii,
    ring: crate::ir::RingSpec,
    clip: Option<Rect>,
) {
    if ring.width <= 0.0 || ring.color.a <= 0.0 {
        return;
    }
    if !ring.inset {
        paint_ring(
            buf,
            width,
            height,
            bounds,
            radii,
            RingSpec {
                width: ring.width,
                offset: ring.offset_width.max(0.0),
                color: ring.color,
                offset_color: (ring.offset_color.a > 0.0).then_some(ring.offset_color),
            },
            clip,
        );
        return;
    }
    let inset_rect = |d: f32| Rect {
        x: bounds.x + d,
        y: bounds.y + d,
        width: (bounds.width - d * 2.0).max(0.0),
        height: (bounds.height - d * 2.0).max(0.0),
    };
    let shrink_radii = |d: f32| CornerRadii {
        top_left: (radii.top_left - d).max(0.0),
        top_right: (radii.top_right - d).max(0.0),
        bottom_right: (radii.bottom_right - d).max(0.0),
        bottom_left: (radii.bottom_left - d).max(0.0),
    };
    let off = ring.offset_width.max(0.0);
    let draw_band = |buf: &mut [u8], d_in: f32, band_w: f32, color: Color| {
        if band_w <= 0.0 || color.a <= 0.0 {
            return;
        }
        let outer = inset_rect(d_in);
        let inner = inset_rect(d_in + band_w);
        let outer_r = shrink_radii(d_in);
        let inner_r = shrink_radii(d_in + band_w);
        let Some((x0, y0, x1, y1)) = intersect_pixel_bounds(width, height, outer, clip) else {
            return;
        };
        for py in y0..y1 {
            #[allow(clippy::cast_precision_loss)]
            let cy = py as f32 + 0.5;
            for px in x0..x1 {
                #[allow(clippy::cast_precision_loss)]
                let cx = px as f32 + 0.5;
                let cov = (rounded_rect_coverage(cx, cy, outer, outer_r)
                    - rounded_rect_coverage(cx, cy, inner, inner_r))
                .max(0.0);
                let idx = ((py * width + px) * 4) as usize;
                if cov > 1e-4
                    && let Some(pixel) = buf.get_mut(idx..idx + 4)
                {
                    blend_pixel_linear(pixel, color, cov);
                }
            }
        }
    };
    if off > 0.0 && ring.offset_color.a > 0.0 {
        draw_band(buf, 0.0, off, ring.offset_color);
    }
    draw_band(buf, off, ring.width, ring.color);
}
