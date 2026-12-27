//! Background image painting (`background-size`, `background-position`, `background-repeat`,
//! `background-origin`, `background-attachment`, `background-blend-mode`) and `background-clip: text`.

use crate::ir::{
    BgAttachment, BgRepeat, BgSize, BlendMode, Color, CornerRadii, Gradient, Rect, RgbaImage,
};

use super::blend::blend_pixel_mode;
use super::border::{intersect_pixel_bounds, rounded_rect_coverage};
use super::color_math::HueArc;
use super::gradient::sample_gradient_in_rect;
use super::image::sample_image_bilinear;
use super::mask::{resolve_bg_tile_size, sample_repeat_axis};

/// Paints a tiled/positioned/blended CSS `background-image` layer into `rect`.
#[allow(clippy::too_many_arguments)]
pub fn paint_background_image(
    buf: &mut [u8],
    buf_w: u32,
    buf_h: u32,
    rect: Rect,
    radii: CornerRadii,
    origin_rect: Rect,
    image: &RgbaImage,
    size: BgSize,
    position: [f32; 2],
    repeat: BgRepeat,
    attachment: BgAttachment,
    blend_mode: BlendMode,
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
    let pos_area = match attachment {
        BgAttachment::Fixed => Rect {
            x: 0.0,
            y: 0.0,
            #[allow(clippy::cast_precision_loss)]
            width: buf_w as f32,
            #[allow(clippy::cast_precision_loss)]
            height: buf_h as f32,
        },
        BgAttachment::Scroll | BgAttachment::Local => origin_rect,
    };
    #[allow(clippy::cast_precision_loss)]
    let (tw, th) = resolve_bg_tile_size(
        size,
        pos_area.width,
        pos_area.height,
        Some((image.width as f32, image.height as f32)),
    );
    for py in y0..y1 {
        #[allow(clippy::cast_precision_loss)]
        let cy = py as f32 + 0.5;
        let Some(v) =
            sample_repeat_axis(cy, pos_area.y, pos_area.height, position[1], th, repeat, false)
        else {
            continue;
        };
        for px in x0..x1 {
            #[allow(clippy::cast_precision_loss)]
            let cx = px as f32 + 0.5;
            let cov = rounded_rect_coverage(cx, cy, rect, radii);
            if cov <= 1e-4 {
                continue;
            }
            let Some(u) =
                sample_repeat_axis(cx, pos_area.x, pos_area.width, position[0], tw, repeat, true)
            else {
                continue;
            };
            let Some(sample) = sample_image_bilinear(image, u, v) else {
                continue;
            };
            let idx = ((py * buf_w + px) * 4) as usize;
            if let Some(pixel) = buf.get_mut(idx..idx + 4) {
                blend_pixel_mode(pixel, sample, cov, blend_mode);
            }
        }
    }
}

/// Renders a solid color and/or gradient background clipped strictly to shaped glyph coverage
/// (`background-clip: text`).
#[allow(clippy::too_many_arguments)]
pub fn render_bg_clipped_text_physical(
    buf: &mut [u8],
    buf_w: u32,
    buf_h: u32,
    bg_rect: Rect,
    color: Color,
    gradients: &[Gradient],
    bounds: Rect,
    text: &str,
    style: &crate::ir::TextStyle,
    text_indent: f32,
    clip: Option<Rect>,
    font_ctx: &mut parley::FontContext,
    layout_ctx: &mut parley::LayoutContext<()>,
    dpi_scale: f32,
    direction: crate::layout::text::TextDirection,
) {
    use crate::layout::text::{resolve_text_layout_with_indent, sanitize_dpi_scale};
    if text.is_empty() || bounds.width <= 0.0 || bounds.height <= 0.0 {
        return;
    }
    let scale = sanitize_dpi_scale(dpi_scale);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let mw = (bounds.width * scale).ceil().clamp(1.0, f32::from(u16::MAX)) as u16;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let mh = (bounds.height * scale).ceil().clamp(1.0, f32::from(u16::MAX)) as u16;
    let layout = resolve_text_layout_with_indent(
        font_ctx,
        layout_ctx,
        text,
        style,
        bounds,
        direction,
        scale,
        text_indent,
    );
    let inv = 1.0 / scale;
    let (manual_x, per_line_align, y_off) = super::text_paint::compute_text_offsets(
        layout.width() * inv,
        layout.height() * inv,
        bounds,
        style,
        layout.lines().count(),
    );
    #[allow(clippy::cast_possible_truncation)]
    let (ox, oy) = ((bounds.x * scale).round() as i32, (bounds.y * scale).round() as i32);
    let (_, mask) = super::text_paint_branches::rasterize_gray_mask(
        &layout,
        mw,
        mh,
        bounds,
        style,
        scale,
        true,
        per_line_align,
        manual_x * scale,
        y_off * scale,
    );
    let scaled_clip = clip.map(|c| Rect {
        x: c.x * scale,
        y: c.y * scale,
        width: c.width * scale,
        height: c.height * scale,
    });
    composite_background_clipped_to_text(
        buf,
        buf_w,
        buf_h,
        bg_rect,
        color,
        gradients,
        ox,
        oy,
        &mask,
        u32::from(mw),
        u32::from(mh),
        scaled_clip,
    );
}

/// Composites solid background color and CSS gradients masked strictly by a text glyph alpha plane.
#[allow(clippy::too_many_arguments)]
pub fn composite_background_clipped_to_text(
    buf: &mut [u8],
    buf_w: u32,
    buf_h: u32,
    bg_rect: Rect,
    color: Color,
    gradients: &[Gradient],
    origin_x: i32,
    origin_y: i32,
    mask: &[u8],
    mask_w: u32,
    mask_h: u32,
    clip: Option<Rect>,
) {
    let rw = bg_rect.width.max(1e-4);
    let rh = bg_rect.height.max(1e-4);
    for my in 0..mask_h {
        #[allow(clippy::cast_possible_wrap)]
        let dy = origin_y + my as i32;
        if dy < 0 || dy >= buf_h.cast_signed() {
            continue;
        }
        #[allow(clippy::cast_sign_loss)]
        let dst_y = dy as u32;
        #[allow(clippy::cast_precision_loss)]
        let cy = dst_y as f32 + 0.5;
        let v = ((cy - bg_rect.y) / rh).clamp(0.0, 1.0);
        for mx in 0..mask_w {
            let a_u8 = mask[(my * mask_w + mx) as usize];
            if a_u8 == 0 {
                continue;
            }
            #[allow(clippy::cast_possible_wrap)]
            let dx = origin_x + mx as i32;
            if dx < 0 || dx >= buf_w.cast_signed() {
                continue;
            }
            #[allow(clippy::cast_sign_loss)]
            let dst_x = dx as u32;
            #[allow(clippy::cast_precision_loss)]
            let cx = dst_x as f32 + 0.5;
            if clip.is_some_and(|c| !c.contains(cx, cy)) {
                continue;
            }
            let cov = f32::from(a_u8) / 255.0;
            let u = ((cx - bg_rect.x) / rw).clamp(0.0, 1.0);
            let idx = ((dst_y * buf_w + dst_x) * 4) as usize;
            let Some(pixel) = buf.get_mut(idx..idx + 4) else {
                continue;
            };
            if color.a > 0.0 {
                blend_pixel_mode(pixel, color, cov, BlendMode::Normal);
            }
            for grad in gradients {
                let sample = sample_gradient_in_rect(grad, u, v, rw, rh, HueArc::Shorter);
                blend_pixel_mode(pixel, sample, cov, BlendMode::Normal);
            }
        }
    }
}
