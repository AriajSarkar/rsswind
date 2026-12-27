//! `parley` → `vello_cpu` glyph shaping and rasterization into linear-light composited masks.

use parley::{FontContext, LayoutContext};

use crate::ir::{Rect, TextAaMode, TextAlign, TextStyle, WhiteSpace};
use crate::layout::text::{TextDirection, resolve_text_layout_with_indent, sanitize_dpi_scale};

pub use super::bg_image::render_bg_clipped_text_physical;
pub use super::text_blend::{
    apply_stem_darkening, blend_glyph_coverage_linear, blend_glyph_lcd_linear, composite_text_mask,
    linear_luminance, stem_darkening_gain,
};
use super::text_deco::paint_text_decorations;
use super::text_paint_branches::{paint_gray_text_branch, paint_lcd_text_branch};

/// Shapes `text` with `parley` at `1.0x` scale, rasterizes glyphs via `vello_cpu`, and composites
/// onto `buf` with linear-light gamma blending and stem darkening.
#[allow(clippy::too_many_arguments)]
pub fn render_styled_text(
    buf: &mut [u8],
    buf_w: u32,
    buf_h: u32,
    bounds: Rect,
    text: &str,
    style: &TextStyle,
    aa_mode: TextAaMode,
    clip: Option<Rect>,
    font_ctx: &mut FontContext,
    layout_ctx: &mut LayoutContext<()>,
) {
    render_text_impl(
        buf,
        buf_w,
        buf_h,
        bounds,
        text,
        style,
        aa_mode,
        0.0,
        clip,
        font_ctx,
        layout_ctx,
        1.0,
        TextDirection::Auto,
        false,
    );
}

/// Shapes `text` identically to [`crate::layout::TextMeasurer`] into a logical-pixel target buffer.
#[allow(clippy::too_many_arguments)]
pub fn render_styled_text_scaled(
    buf: &mut [u8],
    buf_w: u32,
    buf_h: u32,
    bounds: Rect,
    text: &str,
    style: &TextStyle,
    aa_mode: TextAaMode,
    clip: Option<Rect>,
    font_ctx: &mut FontContext,
    layout_ctx: &mut LayoutContext<()>,
    dpi_scale: f32,
    direction: TextDirection,
) {
    render_text_impl(
        buf, buf_w, buf_h, bounds, text, style, aa_mode, 0.0, clip, font_ctx, layout_ctx,
        dpi_scale, direction, false,
    );
}

/// Shapes `text` from logical `bounds`/`clip`/`style` directly into a physical-pixel target buffer
/// scaled by `dpi_scale` (matching `vello_gpu`'s `Affine::scale(dpi_scale)` `HiDPI` pipeline).
#[allow(clippy::too_many_arguments)]
pub fn render_styled_text_physical(
    buf: &mut [u8],
    buf_w: u32,
    buf_h: u32,
    bounds: Rect,
    text: &str,
    style: &TextStyle,
    aa_mode: TextAaMode,
    text_indent: f32,
    clip: Option<Rect>,
    font_ctx: &mut FontContext,
    layout_ctx: &mut LayoutContext<()>,
    dpi_scale: f32,
    direction: TextDirection,
) {
    render_text_impl(
        buf,
        buf_w,
        buf_h,
        bounds,
        text,
        style,
        aa_mode,
        text_indent,
        clip,
        font_ctx,
        layout_ctx,
        dpi_scale,
        direction,
        true,
    );
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn render_text_impl(
    buf: &mut [u8],
    buf_w: u32,
    buf_h: u32,
    bounds: Rect,
    text: &str,
    style: &TextStyle,
    aa_mode: TextAaMode,
    text_indent: f32,
    clip: Option<Rect>,
    font_ctx: &mut FontContext,
    layout_ctx: &mut LayoutContext<()>,
    dpi_scale: f32,
    direction: TextDirection,
    physical_target: bool,
) {
    if text.is_empty() || bounds.width <= 0.0 || bounds.height <= 0.0 {
        return;
    }
    let scale = sanitize_dpi_scale(dpi_scale);
    let target_scale = if physical_target {
        scale
    } else {
        1.0
    };
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let mw = (bounds.width * target_scale).ceil().clamp(1.0, f32::from(u16::MAX)) as u16;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let mh = (bounds.height * target_scale).ceil().clamp(1.0, f32::from(u16::MAX)) as u16;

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
    let layout_w = layout.width() * inv;
    let layout_h = layout.height() * inv;
    let line_count = layout.lines().count();
    let (manual_x_offset, per_line_align, y_offset) =
        compute_text_offsets(layout_w, layout_h, bounds, style, line_count);
    let (trim_top, _) =
        crate::layout::compute_text_box_trim(&layout, style.text_box_trim, style.text_box_edge);
    let y_offset = y_offset - trim_top * inv;

    let (ox, oy) = scaled_origin(bounds, target_scale);
    let scaled_clip = scale_opt_clip(clip, scale, physical_target);
    let shift = (manual_x_offset * scale, y_offset * scale);
    let (line_offsets, glyph_mask) = if aa_mode == TextAaMode::LcdSubpixelOpaque {
        paint_lcd_text_branch(
            buf,
            buf_w,
            buf_h,
            &layout,
            mw,
            mh,
            bounds,
            style,
            scale,
            physical_target,
            per_line_align,
            shift.0,
            shift.1,
            ox,
            oy,
            target_scale,
            scaled_clip,
        )
    } else {
        paint_gray_text_branch(
            buf,
            buf_w,
            buf_h,
            &layout,
            mw,
            mh,
            bounds,
            style,
            aa_mode,
            scale,
            physical_target,
            per_line_align,
            shift.0,
            shift.1,
            ox,
            oy,
            target_scale,
            scaled_clip,
        )
    };
    if style.decoration_line != 0 {
        let deco_scale = if physical_target {
            1.0
        } else {
            inv
        };
        let scaled_offsets: Vec<(f32, f32)> = line_offsets
            .iter()
            .map(|&(dx, dy)| (dx * deco_scale, dy * deco_scale))
            .collect();
        paint_text_decorations(
            buf,
            buf_w,
            buf_h,
            bounds.x * target_scale,
            bounds.y * target_scale,
            &layout,
            &scaled_offsets,
            style,
            deco_scale,
            target_scale,
            scaled_clip,
            Some((&glyph_mask, ox, oy, u32::from(mw), u32::from(mh))),
        );
    }
}

pub(super) fn compute_text_offsets(
    layout_w: f32,
    layout_h: f32,
    bounds: Rect,
    style: &TextStyle,
    line_count: usize,
) -> (f32, bool, f32) {
    let per_line_align = matches!(style.white_space, WhiteSpace::Pre) && line_count > 1;
    let manual_x_offset = if matches!(style.white_space, WhiteSpace::Nowrap)
        || (matches!(style.white_space, WhiteSpace::Pre) && !per_line_align)
    {
        let free = (bounds.width - layout_w).max(0.0);
        match style.text_align {
            TextAlign::Left | TextAlign::Justify => 0.0,
            TextAlign::Center => free * 0.5,
            TextAlign::Right => free,
        }
    } else {
        0.0
    };
    let y_offset = if line_count == 1 && bounds.height > layout_h {
        (bounds.height - layout_h) * 0.5
    } else {
        0.0
    };
    (manual_x_offset, per_line_align, y_offset)
}

#[allow(clippy::cast_possible_truncation)]
fn scaled_origin(bounds: Rect, target_scale: f32) -> (i32, i32) {
    ((bounds.x * target_scale).round() as i32, (bounds.y * target_scale).round() as i32)
}

fn scale_opt_clip(clip: Option<Rect>, scale: f32, physical_target: bool) -> Option<Rect> {
    if physical_target {
        clip.map(|c| Rect {
            x: c.x * scale,
            y: c.y * scale,
            width: c.width * scale,
            height: c.height * scale,
        })
    } else {
        clip
    }
}
