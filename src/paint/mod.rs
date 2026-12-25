//! Deterministic `vello_cpu` renderer, backend-agnostic `DisplayList`, and visual effects pipeline.

pub mod blur;
pub mod border;
pub mod color_math;
pub mod display_list;
mod display_list_geom;
mod display_list_stack;
pub mod effects;
pub mod gradient;
pub mod image;
pub mod outline;
pub mod scene;
mod scene_draw;
pub mod scrollbar;
pub mod shadow;
pub mod text_blend;
pub mod text_paint;
pub mod transform;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_layers;
#[cfg(test)]
mod tests_text;

use vello_cpu::color::{AlphaColor, Srgb};
use vello_cpu::kurbo::{Rect, RoundedRect, Shape};
use vello_cpu::peniko::ImageAlphaType;
use vello_cpu::{Pixmap, RenderContext, Resources};

use crate::error::{Result, RsswindError};
use crate::layout::LayoutRect;

pub use self::blur::{gaussian_blur_alpha, gaussian_blur_rgba};
pub use self::border::{
    clamp_corner_radii, inner_border_box, paint_borders, rounded_rect_coverage, sdf_rounded_rect,
};
pub use self::color_math::{
    HueArc, blend_pixel_linear, color_to_oklab, color_to_oklch, gamut_map_oklch, interpolate_color,
    interpolate_hue, linear_to_srgb_channel, linear_to_srgb_u8, oklab_to_gamut_color,
    srgb_to_linear_channel, srgb_u8_to_linear,
};
pub use self::display_list::{DisplayList, DrawCommand, build_display_list};
pub use self::effects::{
    apply_backdrop_blur, apply_mask_to_layer, composite_layer_over, evaluate_mask_alpha,
};
pub use self::gradient::{paint_gradient_rect, sample_gradient, sample_stops};
pub use self::image::{paint_image_rect, resolve_object_fit};
pub use self::outline::{RingSpec, paint_outline, paint_ring};
pub use self::scene::{
    MAX_FRAME_PIXELS, MAX_LAYER_BUDGET_BYTES, MAX_LAYER_DEPTH, RasterOptions, checked_frame_bytes,
    rasterize_display_list, rasterize_display_list_with_options, render_scene,
};
pub use self::scrollbar::{
    ScrollbarDrawGeometry, compute_vertical_scrollbar, effective_scrollbar_thickness,
    fill_rounded_rect_linear, paint_vertical_scrollbar,
};
pub use self::shadow::{
    erf, paint_box_shadow, paint_drop_shadow, paint_text_shadow, rounded_rect_shadow_alpha,
};
pub use self::text_blend::{
    apply_stem_darkening, blend_glyph_coverage_linear, blend_glyph_lcd_linear, composite_text_mask,
    linear_luminance, stem_darkening_gain,
};
pub use self::text_paint::{
    render_styled_text, render_styled_text_physical, render_styled_text_scaled,
};
pub use self::transform::{
    clip_layer_rounded_in_place, composite_layer_transformed, resolve_transform_matrix,
};

/// Straight (unpremultiplied) 8-bit sRGBA color.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RgbaColor {
    /// Red channel (`0..=255`).
    pub r: u8,
    /// Green channel (`0..=255`).
    pub g: u8,
    /// Blue channel (`0..=255`).
    pub b: u8,
    /// Alpha channel (`0..=255`).
    pub a: u8,
}

impl RgbaColor {
    /// Creates an RGBA color from 8-bit channel values.
    #[must_use]
    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self {
            r,
            g,
            b,
            a,
        }
    }

    /// Creates an opaque RGB color (`a = 255`).
    #[must_use]
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self {
            r,
            g,
            b,
            a: 255,
        }
    }

    const fn to_alpha_color(self) -> AlphaColor<Srgb> {
        AlphaColor::from_rgba8(self.r, self.g, self.b, self.a)
    }
}

/// A laid-out filled rectangle with optional uniform corner radius.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PaintBox {
    /// Destination bounds in pixel coordinates.
    pub rect: LayoutRect,
    /// Fill color.
    pub fill: RgbaColor,
    /// Uniform border radius in pixels (clamped to `>= 0.0`).
    pub border_radius: f32,
}

impl PaintBox {
    /// Creates a sharp-cornered box ready to paint.
    #[must_use]
    pub const fn new(rect: LayoutRect, fill: RgbaColor) -> Self {
        Self {
            rect,
            fill,
            border_radius: 0.0,
        }
    }

    /// Sets the uniform corner radius in pixels.
    #[must_use]
    pub const fn with_radius(mut self, border_radius: f32) -> Self {
        self.border_radius = border_radius;
        self
    }
}

/// Rendered straight-alpha RGBA8 frame produced by `vello_cpu`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderedFrame {
    /// Frame width in pixels.
    pub width: u32,
    /// Frame height in pixels.
    pub height: u32,
    /// Row-major straight RGBA8 bytes (`width * height * 4`).
    pub rgba: Vec<u8>,
}

/// Renders a solid background and rounded boxes into a deterministic RGBA8 buffer.
///
/// # Errors
///
/// Returns [`RsswindError::InvalidCanvasSize`] when `width` or `height` is `0` or
/// exceeds `u16::MAX`.
pub fn render_boxes(
    width: u32,
    height: u32,
    background: RgbaColor,
    boxes: &[PaintBox],
) -> Result<RenderedFrame> {
    let _ = checked_frame_bytes(width, height)?;
    let width_u16 = checked_axis(width, width, height)?;
    let height_u16 = checked_axis(height, width, height)?;

    let mut ctx = RenderContext::new(width_u16, height_u16);
    ctx.set_paint(background.to_alpha_color());
    ctx.fill_rect(&Rect::new(0.0, 0.0, f64::from(width_u16), f64::from(height_u16)));

    for item in boxes {
        let x0 = f64::from(item.rect.x);
        let y0 = f64::from(item.rect.y);
        let x1 = x0 + f64::from(item.rect.width.max(0.0));
        let y1 = y0 + f64::from(item.rect.height.max(0.0));
        let radius = f64::from(item.border_radius.max(0.0));

        ctx.set_paint(item.fill.to_alpha_color());
        if radius > 0.0 {
            let rounded = RoundedRect::new(x0, y0, x1, y1, radius);
            ctx.fill_path(&rounded.to_path(0.1));
        } else {
            ctx.fill_rect(&Rect::new(x0, y0, x1, y1));
        }
    }

    ctx.flush();
    let mut resources = Resources::new();
    let mut pixmap = Pixmap::new(width_u16, height_u16);
    ctx.render(&mut pixmap, &mut resources);

    Ok(RenderedFrame {
        width,
        height,
        rgba: pixmap.take_rgba8(ImageAlphaType::Alpha),
    })
}

pub(crate) fn checked_axis(axis: u32, width: u32, height: u32) -> Result<u16> {
    if axis == 0 {
        return Err(RsswindError::InvalidCanvasSize {
            width,
            height,
        });
    }
    u16::try_from(axis).map_err(|_| RsswindError::InvalidCanvasSize {
        width,
        height,
    })
}
