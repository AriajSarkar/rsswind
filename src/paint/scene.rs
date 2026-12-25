//! Deterministic `vello_cpu` rasterizer for [`DisplayList`] frames.

use parley::{FontContext, LayoutContext};
use vello_cpu::color::{AlphaColor, Srgb};
use vello_cpu::kurbo::Rect as KurboRect;
use vello_cpu::peniko::ImageAlphaType;
use vello_cpu::{Pixmap, RenderContext, Resources};

use crate::error::{Result, RsswindError};
use crate::ir::{
    Color, CornerRadii, DropShadow, MaskSpec, Rect, ResolvedNode, StackingItem, Transform2D,
};
use crate::layout::text::{register_font_bytes, sanitize_dpi_scale};

use super::effects::{apply_mask_to_layer, gaussian_blur_rgba};
use super::scene_draw::{draw_command, scale_radii, scale_rect, scale_transform};
use super::shadow::paint_drop_shadow;
use super::transform::{clip_layer_rounded_in_place, composite_layer_transformed};
use super::{RenderedFrame, checked_axis};

pub use super::display_list::{DisplayList, DrawCommand, build_display_list};

/// Maximum single-frame pixel count (`8192 x 4096` = 32 MP = 128 MiB RGBA8).
pub const MAX_FRAME_PIXELS: usize = 33_554_432;

/// Maximum cumulative RGBA8 byte budget across the root framebuffer and active offscreen layers.
pub const MAX_LAYER_BUDGET_BYTES: usize = 256 * 1024 * 1024;

/// Maximum nested `BeginLayer` stack depth before refusing allocation.
pub const MAX_LAYER_DEPTH: usize = 32;

/// Runtime options passed to [`rasterize_display_list_with_options`].
#[derive(Debug, Clone, Copy)]
pub struct RasterOptions<'a> {
    /// Fractional display scale factor (`0.5..=4.0`) matched with `LayoutTree::set_dpi_scale`.
    pub dpi_scale: f32,
    /// Optional custom/icon font byte slices (TTF/OTF/TTC) registered into `parley::FontContext`.
    pub fonts: &'a [Vec<u8>],
}

impl Default for RasterOptions<'_> {
    fn default() -> Self {
        Self {
            dpi_scale: 1.0,
            fonts: &[],
        }
    }
}

/// Validates canvas dimensions against `u16::MAX` and [`MAX_FRAME_PIXELS`], returning the exact
/// RGBA8 byte length via checked multiplication.
///
/// # Errors
///
/// Returns [`RsswindError::InvalidCanvasSize`] if either axis is `0`, `> u16::MAX`, or exceeds
/// [`MAX_FRAME_PIXELS`].
pub fn checked_frame_bytes(width: u32, height: u32) -> Result<usize> {
    let w = checked_axis(width, width, height)?;
    let h = checked_axis(height, width, height)?;
    let pixels =
        usize::from(w)
            .checked_mul(usize::from(h))
            .ok_or(RsswindError::InvalidCanvasSize {
                width,
                height,
            })?;
    if pixels > MAX_FRAME_PIXELS {
        return Err(RsswindError::InvalidCanvasSize {
            width,
            height,
        });
    }
    pixels.checked_mul(4).ok_or(RsswindError::InvalidCanvasSize {
        width,
        height,
    })
}

struct LayerState {
    buf: Vec<u8>,
    opacity: f32,
    blur_radius: f32,
    mask: MaskSpec,
    mask_rect: Rect,
    drop_shadows: Vec<DropShadow>,
    clip_rect: Option<Rect>,
    clip_radii: Option<(Rect, CornerRadii)>,
    transform: Transform2D,
}

struct RasterState {
    width: u32,
    height: u32,
    frame_bytes: usize,
    dpi_scale: f32,
    root_buf: Vec<u8>,
    stack: Vec<LayerState>,
    font_ctx: FontContext,
    layout_ctx: LayoutContext<()>,
}

impl RasterState {
    fn execute(&mut self, cmd: &DrawCommand) -> Result<()> {
        if matches!(cmd, DrawCommand::Clear(_)) {
            return Ok(());
        }
        if matches!(cmd, DrawCommand::EndLayer) {
            self.pop_layer();
            return Ok(());
        }
        if matches!(cmd, DrawCommand::BeginLayer { .. }) {
            return self.push_layer(cmd);
        }
        let (w, h, scale) = (self.width, self.height, self.dpi_scale);
        #[allow(clippy::cast_precision_loss)]
        let vp = Rect {
            x: 0.0,
            y: 0.0,
            width: (w as f32) / scale,
            height: (h as f32) / scale,
        };
        if self.stack.iter().all(|l| l.transform.is_identity()) && !cmd.is_visible_in(vp) {
            return Ok(());
        }
        let target = self.stack.last_mut().map_or(&mut self.root_buf, |l| &mut l.buf);
        draw_command(target, w, h, cmd, &mut self.font_ctx, &mut self.layout_ctx, scale);
        Ok(())
    }

    fn push_layer(&mut self, cmd: &DrawCommand) -> Result<()> {
        let DrawCommand::BeginLayer {
            opacity,
            blur_radius,
            mask,
            mask_rect,
            drop_shadows,
            clip_rect,
            clip_radii,
            transform,
        } = cmd
        else {
            return Ok(());
        };
        let next_depth = self.stack.len().saturating_add(1);
        let total_layers = next_depth.saturating_add(1);
        let total_bytes = total_layers.checked_mul(self.frame_bytes);
        if next_depth > MAX_LAYER_DEPTH || total_bytes.is_none_or(|b| b > MAX_LAYER_BUDGET_BYTES) {
            return Err(RsswindError::InvalidCanvasSize {
                width: self.width,
                height: self.height,
            });
        }
        let mut buf = Vec::new();
        buf.try_reserve_exact(self.frame_bytes)
            .map_err(|_| RsswindError::InvalidCanvasSize {
                width: self.width,
                height: self.height,
            })?;
        buf.resize(self.frame_bytes, 0_u8);
        let scale = self.dpi_scale;
        let scaled_shadows: Vec<DropShadow> = drop_shadows
            .iter()
            .map(|ds| DropShadow {
                offset_x: ds.offset_x * scale,
                offset_y: ds.offset_y * scale,
                blur: ds.blur * scale,
                color: ds.color,
            })
            .collect();
        self.stack.push(LayerState {
            buf,
            opacity: *opacity,
            blur_radius: *blur_radius * scale,
            mask: mask.clone(),
            mask_rect: scale_rect(*mask_rect, scale),
            drop_shadows: scaled_shadows,
            clip_rect: clip_rect.map(|c| scale_rect(c, scale)),
            clip_radii: clip_radii.map(|(r, rad)| (scale_rect(r, scale), scale_radii(rad, scale))),
            transform: scale_transform(*transform, scale),
        });
        Ok(())
    }

    fn pop_layer(&mut self) {
        let Some(mut layer) = self.stack.pop() else {
            return;
        };
        let (w, h) = (self.width, self.height);
        if layer.blur_radius > 0.05 {
            layer.buf = gaussian_blur_rgba(&layer.buf, w, h, layer.blur_radius * 0.5);
        }
        apply_mask_to_layer(&mut layer.buf, w, h, &layer.mask, layer.mask_rect);
        if let Some((cr, rad)) = layer.clip_radii {
            clip_layer_rounded_in_place(&mut layer.buf, w, h, cr, rad);
        }
        let dst = self.stack.last_mut().map_or(&mut self.root_buf, |l| &mut l.buf);
        for ds in &layer.drop_shadows {
            paint_drop_shadow(dst, w, h, 0, 0, &layer.buf, w, h, *ds);
        }
        composite_layer_transformed(
            dst,
            &layer.buf,
            w,
            h,
            layer.opacity,
            layer.clip_rect,
            None,
            layer.transform,
            layer.mask_rect,
        );
    }
}

/// Rasterizes a [`DisplayList`] deterministically using `vello_cpu` and linear-light passes.
///
/// # Errors
///
/// Returns [`RsswindError::InvalidCanvasSize`] if dimensions are `0`, `> u16::MAX`, or exceed
/// [`MAX_FRAME_PIXELS`] / [`MAX_LAYER_BUDGET_BYTES`] / [`MAX_LAYER_DEPTH`].
pub fn rasterize_display_list(display_list: &DisplayList) -> Result<RenderedFrame> {
    rasterize_display_list_with_options(display_list, &RasterOptions::default())
}

/// Rasterizes a [`DisplayList`] with custom DPI scale and runtime-registered font bytes.
///
/// # Errors
///
/// Returns [`RsswindError::InvalidCanvasSize`] if dimensions are `0`, `> u16::MAX`, or exceed
/// [`MAX_FRAME_PIXELS`] / [`MAX_LAYER_BUDGET_BYTES`] / [`MAX_LAYER_DEPTH`].
pub fn rasterize_display_list_with_options(
    display_list: &DisplayList,
    options: &RasterOptions<'_>,
) -> Result<RenderedFrame> {
    let frame_bytes = checked_frame_bytes(display_list.width, display_list.height)?;
    let w_u16 = checked_axis(display_list.width, display_list.width, display_list.height)?;
    let h_u16 = checked_axis(display_list.height, display_list.width, display_list.height)?;
    let clear = match display_list.commands.first() {
        Some(DrawCommand::Clear(c)) => c.to_rgba8_straight(),
        _ => [0, 0, 0, 0],
    };

    let mut ctx = RenderContext::new(w_u16, h_u16);
    ctx.set_paint(AlphaColor::<Srgb>::from_rgba8(clear[0], clear[1], clear[2], clear[3]));
    ctx.fill_rect(&KurboRect::new(0.0, 0.0, f64::from(w_u16), f64::from(h_u16)));
    ctx.flush();
    let mut resources = Resources::new();
    let mut pixmap = Pixmap::new(w_u16, h_u16);
    ctx.render(&mut pixmap, &mut resources);

    let mut font_ctx = FontContext::new();
    for font in options.fonts {
        let _ = register_font_bytes(&mut font_ctx, font.clone());
    }

    let mut state = RasterState {
        width: display_list.width,
        height: display_list.height,
        frame_bytes,
        dpi_scale: sanitize_dpi_scale(options.dpi_scale),
        root_buf: pixmap.take_rgba8(ImageAlphaType::Alpha),
        stack: Vec::new(),
        font_ctx,
        layout_ctx: LayoutContext::<()>::new(),
    };
    for cmd in &display_list.commands {
        state.execute(cmd)?;
    }

    Ok(RenderedFrame {
        width: state.width,
        height: state.height,
        rgba: state.root_buf,
    })
}

/// Convenience helper: builds a [`DisplayList`] and rasterizes it deterministically.
///
/// # Errors
///
/// Returns [`RsswindError::InvalidCanvasSize`] if dimensions are `0`, `> u16::MAX`, or exceed
/// [`MAX_FRAME_PIXELS`] / [`MAX_LAYER_BUDGET_BYTES`] / [`MAX_LAYER_DEPTH`].
pub fn render_scene(
    width: u32,
    height: u32,
    clear_color: Color,
    nodes: &[ResolvedNode],
    stacking_order: &[StackingItem],
) -> Result<RenderedFrame> {
    let dl = build_display_list(width, height, clear_color, nodes, stacking_order, &[]);
    rasterize_display_list(&dl)
}
