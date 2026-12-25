//! `parley` → `vello_cpu` glyph shaping and rasterization into linear-light composited masks.

use parley::{FontContext, LayoutContext, PositionedLayoutItem};
use vello_cpu::color::{AlphaColor, Srgb};
use vello_cpu::kurbo::Affine;
use vello_cpu::peniko::ImageAlphaType;
use vello_cpu::{Glyph, Pixmap, RenderContext, Resources};

use crate::ir::{Rect, TextAaMode, TextAlign, TextStyle, WhiteSpace};
use crate::layout::text::{TextDirection, resolve_text_layout, sanitize_dpi_scale};

pub use super::text_blend::{
    apply_stem_darkening, blend_glyph_coverage_linear, blend_glyph_lcd_linear, composite_text_mask,
    linear_luminance, stem_darkening_gain,
};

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
        buf, buf_w, buf_h, bounds, text, style, aa_mode, clip, font_ctx, layout_ctx, dpi_scale,
        direction, false,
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
    clip: Option<Rect>,
    font_ctx: &mut FontContext,
    layout_ctx: &mut LayoutContext<()>,
    dpi_scale: f32,
    direction: TextDirection,
) {
    render_text_impl(
        buf, buf_w, buf_h, bounds, text, style, aa_mode, clip, font_ctx, layout_ctx, dpi_scale,
        direction, true,
    );
}

#[allow(clippy::too_many_arguments)]
fn render_text_impl(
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

    let layout = resolve_text_layout(font_ctx, layout_ctx, text, style, bounds, direction, scale);
    let inv = 1.0 / scale;
    let layout_w = layout.width() * inv;
    let layout_h = layout.height() * inv;
    let line_count = layout.lines().count();

    let manual_x_offset = if matches!(style.white_space, WhiteSpace::Nowrap | WhiteSpace::Pre) {
        let free = (bounds.width - layout_w).max(0.0);
        match style.text_align {
            TextAlign::Left => 0.0,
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

    let mut ctx = RenderContext::new(mw, mh);
    let mut resources = Resources::new();
    ctx.set_paint(AlphaColor::<Srgb>::from_rgba8(255, 255, 255, 255));
    if !physical_target && (scale - 1.0).abs() > f32::EPSILON {
        ctx.set_transform(Affine::scale(f64::from(inv)));
    }
    let shift_x = manual_x_offset * scale;
    let shift_y = y_offset * scale;

    for line in layout.lines() {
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
    let mut pixmap = Pixmap::new(mw, mh);
    ctx.render(&mut pixmap, &mut resources);
    let rgba = pixmap.take_rgba8(ImageAlphaType::Alpha);
    let mask: Vec<u8> = rgba.as_chunks::<4>().0.iter().map(|p| p[3]).collect();
    #[allow(clippy::cast_possible_truncation)]
    let (ox, oy) =
        ((bounds.x * target_scale).round() as i32, (bounds.y * target_scale).round() as i32);
    let scaled_clip = if physical_target {
        clip.map(|c| Rect {
            x: c.x * scale,
            y: c.y * scale,
            width: c.width * scale,
            height: c.height * scale,
        })
    } else {
        clip
    };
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
}
