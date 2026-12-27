//! Grayscale and true 3x RGB LCD glyph rasterization branches for [`super::text_paint`].

use parley::PositionedLayoutItem;
use vello_cpu::color::{AlphaColor, Srgb};
use vello_cpu::kurbo::Affine;
use vello_cpu::peniko::ImageAlphaType;
use vello_cpu::{Glyph, Pixmap, RenderContext, Resources};

use crate::ir::{Rect, TextAaMode, TextAlign, TextStyle};

use super::shadow::paint_text_shadow;
use super::text_blend::composite_text_mask;
use super::text_subpixel::{composite_rgb_subpixel_mask, rasterize_rgb_subpixel_mask};

#[allow(clippy::too_many_arguments)]
pub(super) fn paint_lcd_text_branch(
    buf: &mut [u8],
    buf_w: u32,
    buf_h: u32,
    layout: &parley::Layout<()>,
    mw: u16,
    mh: u16,
    bounds: Rect,
    style: &TextStyle,
    scale: f32,
    physical_target: bool,
    per_line_align: bool,
    shift_x: f32,
    shift_y: f32,
    ox: i32,
    oy: i32,
    target_scale: f32,
    scaled_clip: Option<Rect>,
) -> (Vec<(f32, f32)>, Vec<u8>) {
    let offsets =
        collect_line_offsets(layout, bounds, style, scale, per_line_align, shift_x, shift_y);
    let rgb_mask = rasterize_rgb_subpixel_mask(layout, mw, mh, scale, physical_target, &offsets);
    let alpha_plane: Vec<u8> = rgb_mask.rgba.as_chunks::<4>().0.iter().map(|p| p[3]).collect();
    if !style.shadows.is_empty() {
        for &shadow in &style.shadows {
            paint_text_shadow(
                buf,
                buf_w,
                buf_h,
                ox,
                oy,
                &alpha_plane,
                rgb_mask.width,
                rgb_mask.height,
                shadow,
            );
        }
    }
    composite_rgb_subpixel_mask(
        buf,
        buf_w,
        buf_h,
        ox,
        oy,
        &rgb_mask,
        style.color,
        style.font_size * target_scale,
        scaled_clip,
    );
    (offsets, alpha_plane)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn paint_gray_text_branch(
    buf: &mut [u8],
    buf_w: u32,
    buf_h: u32,
    layout: &parley::Layout<()>,
    mw: u16,
    mh: u16,
    bounds: Rect,
    style: &TextStyle,
    aa_mode: TextAaMode,
    scale: f32,
    physical_target: bool,
    per_line_align: bool,
    shift_x: f32,
    shift_y: f32,
    ox: i32,
    oy: i32,
    target_scale: f32,
    scaled_clip: Option<Rect>,
) -> (Vec<(f32, f32)>, Vec<u8>) {
    let (offsets, mask) = rasterize_gray_mask(
        layout,
        mw,
        mh,
        bounds,
        style,
        scale,
        physical_target,
        per_line_align,
        shift_x,
        shift_y,
    );
    composite_text_mask(
        buf,
        buf_w,
        buf_h,
        ox,
        oy,
        &mask,
        u32::from(mw),
        u32::from(mh),
        style.color,
        style.font_size * target_scale,
        aa_mode,
        &style.shadows,
        scaled_clip,
    );
    (offsets, mask)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn rasterize_gray_mask(
    layout: &parley::Layout<()>,
    mw: u16,
    mh: u16,
    bounds: Rect,
    style: &TextStyle,
    scale: f32,
    physical_target: bool,
    per_line_align: bool,
    shift_x: f32,
    shift_y: f32,
) -> (Vec<(f32, f32)>, Vec<u8>) {
    let mut ctx = RenderContext::new(mw, mh);
    let mut resources = Resources::new();
    ctx.set_paint(AlphaColor::<Srgb>::from_rgba8(255, 255, 255, 255));
    if !physical_target && (scale - 1.0).abs() > f32::EPSILON {
        ctx.set_transform(Affine::scale(f64::from(1.0 / scale)));
    }
    let offsets = rasterize_layout_glyphs(
        &mut ctx,
        &mut resources,
        layout,
        bounds,
        style,
        scale,
        per_line_align,
        shift_x,
        shift_y,
    );
    ctx.flush();
    let mut pixmap = Pixmap::new(mw, mh);
    ctx.render(&mut pixmap, &mut resources);
    let rgba = pixmap.take_rgba8(ImageAlphaType::Alpha);
    let mask: Vec<u8> = rgba.as_chunks::<4>().0.iter().map(|p| p[3]).collect();
    (offsets, mask)
}

fn collect_line_offsets(
    layout: &parley::Layout<()>,
    bounds: Rect,
    style: &TextStyle,
    scale: f32,
    per_line_align: bool,
    shift_x: f32,
    shift_y: f32,
) -> Vec<(f32, f32)> {
    let inv = 1.0 / scale;
    layout
        .lines()
        .map(|line| {
            let line_shift_x = if per_line_align {
                let line_w = line.metrics().advance * inv;
                let free = (bounds.width - line_w).max(0.0);
                match style.text_align {
                    TextAlign::Left | TextAlign::Justify => 0.0,
                    TextAlign::Center => free * 0.5 * scale,
                    TextAlign::Right => free * scale,
                }
            } else {
                shift_x
            };
            (line_shift_x, shift_y)
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn rasterize_layout_glyphs(
    ctx: &mut RenderContext,
    resources: &mut Resources,
    layout: &parley::Layout<()>,
    bounds: Rect,
    style: &TextStyle,
    scale: f32,
    per_line_align: bool,
    shift_x: f32,
    shift_y: f32,
) -> Vec<(f32, f32)> {
    let line_offsets =
        collect_line_offsets(layout, bounds, style, scale, per_line_align, shift_x, shift_y);
    for (idx, line) in layout.lines().enumerate() {
        let (line_shift_x, _) = line_offsets.get(idx).copied().unwrap_or((shift_x, shift_y));
        for item in line.items() {
            let PositionedLayoutItem::GlyphRun(run) = item else {
                continue;
            };
            let run_ref = run.run();
            let glyphs = run.positioned_glyphs().map(|g| Glyph {
                id: g.id,
                x: g.x + line_shift_x,
                y: g.y + shift_y,
            });
            let coords: Vec<i16> =
                run_ref.normalized_coords().iter().map(|c| c.to_bits()).collect();
            let mut gb = ctx
                .glyph_run(resources, run_ref.font())
                .font_size(run_ref.font_size())
                .hint(true)
                .normalized_coords(&coords);
            if let Some(skew) = run_ref.synthesis().skew() {
                gb = gb.glyph_transform(Affine::skew(f64::from(skew.tan()), 0.0));
            }
            let _ = gb.fill_glyphs(glyphs);
        }
    }
    line_offsets
}
