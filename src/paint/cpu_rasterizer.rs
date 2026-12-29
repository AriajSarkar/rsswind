//! Reusable CPU rasterizer holding persistent `parley` font/layout contexts and layer scratch.

use parley::{FontContext, LayoutContext};
use vello_cpu::color::{AlphaColor, Srgb};
use vello_cpu::kurbo::Rect as KurboRect;
use vello_cpu::peniko::ImageAlphaType;
use vello_cpu::{Pixmap, RenderContext, Resources};

use crate::error::Result;
use crate::layout::text::{register_font_bytes, sanitize_dpi_scale};

use super::RenderedFrame;
use super::checked_axis;
use super::display_list::{DisplayList, DrawCommand};
use super::scene::{RasterOptions, checked_frame_bytes};
use super::scene_draw::draw_command;
use super::scene_layer::{LayerState, pop_layer_state, push_layer_state_tight};
use super::scene_layer_bbox::{compute_layer_bbox, find_matching_end, shift_command};

/// Reusable `vello_cpu` rasterizer avoiding per-frame `FontContext` system-font re-scans and
/// shrinking offscreen `LayerState` buffers to tight clipped bounding boxes.
pub struct CpuRasterizer {
    font_ctx: FontContext,
    layout_ctx: LayoutContext<()>,
    resources: Resources,
    registered_font_count: usize,
    layer_bytes_in_use: usize,
    last_layer_peak_bytes: usize,
}

impl Default for CpuRasterizer {
    fn default() -> Self {
        Self::new()
    }
}

impl CpuRasterizer {
    /// Creates a new reusable CPU rasterizer with an initialized system `FontContext`.
    #[must_use]
    pub fn new() -> Self {
        Self {
            font_ctx: FontContext::new(),
            layout_ctx: LayoutContext::new(),
            resources: Resources::new(),
            registered_font_count: 0,
            layer_bytes_in_use: 0,
            last_layer_peak_bytes: 0,
        }
    }

    /// Registers custom/icon font bytes (TTF/OTF/TTC) once into the persistent `FontContext`.
    pub fn register_font_bytes(&mut self, bytes: Vec<u8>) -> usize {
        let count = register_font_bytes(&mut self.font_ctx, bytes);
        if count > 0 {
            self.registered_font_count = self.registered_font_count.saturating_add(1);
        }
        count
    }

    /// Peak cumulative offscreen layer bytes allocated during the most recent frame.
    #[must_use]
    pub const fn last_layer_peak_bytes(&self) -> usize {
        self.last_layer_peak_bytes
    }

    /// Rasterizes `display_list` reusing persistent font/layout contexts and tight-bbox layers.
    ///
    /// # Errors
    ///
    /// Returns [`crate::RsswindError::InvalidCanvasSize`] on invalid dimensions or budget overflow.
    pub fn rasterize(
        &mut self,
        display_list: &DisplayList,
        options: &RasterOptions<'_>,
    ) -> Result<RenderedFrame> {
        let frame_bytes = checked_frame_bytes(display_list.width, display_list.height)?;
        let w_u16 = checked_axis(display_list.width, display_list.width, display_list.height)?;
        let h_u16 = checked_axis(display_list.height, display_list.width, display_list.height)?;
        while self.registered_font_count < options.fonts.len() {
            let _ = register_font_bytes(
                &mut self.font_ctx,
                options.fonts[self.registered_font_count].clone(),
            );
            self.registered_font_count += 1;
        }
        let clear = match display_list.commands.first() {
            Some(DrawCommand::Clear(c)) => c.to_rgba8_straight(),
            _ => [0, 0, 0, 0],
        };
        let mut ctx = RenderContext::new(w_u16, h_u16);
        ctx.set_paint(AlphaColor::<Srgb>::from_rgba8(clear[0], clear[1], clear[2], clear[3]));
        ctx.fill_rect(&KurboRect::new(0.0, 0.0, f64::from(w_u16), f64::from(h_u16)));
        ctx.flush();
        let mut pixmap = Pixmap::new(w_u16, h_u16);
        ctx.render(&mut pixmap, &mut self.resources);

        let dpi_scale = sanitize_dpi_scale(options.dpi_scale);
        let mut root_buf = pixmap.take_rgba8(ImageAlphaType::Alpha);
        let mut stack: Vec<LayerState> = Vec::new();
        self.layer_bytes_in_use = frame_bytes;
        self.last_layer_peak_bytes = 0;
        let cmds = &display_list.commands;
        for (idx, cmd) in cmds.iter().enumerate() {
            self.execute_cmd(
                cmds,
                idx,
                cmd,
                &mut stack,
                &mut root_buf,
                display_list.width,
                display_list.height,
                frame_bytes,
                dpi_scale,
            )?;
        }
        Ok(RenderedFrame {
            width: display_list.width,
            height: display_list.height,
            rgba: root_buf,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn execute_cmd(
        &mut self,
        cmds: &[DrawCommand],
        idx: usize,
        cmd: &DrawCommand,
        stack: &mut Vec<LayerState>,
        root_buf: &mut [u8],
        width: u32,
        height: u32,
        frame_bytes: usize,
        dpi_scale: f32,
    ) -> Result<()> {
        if matches!(cmd, DrawCommand::Clear(_)) {
            return Ok(());
        }
        if matches!(cmd, DrawCommand::EndLayer) {
            if let Some(top) = stack.last() {
                self.layer_bytes_in_use = self.layer_bytes_in_use.saturating_sub(top.alloc_bytes);
            }
            pop_layer_state(stack, root_buf, width, height, frame_bytes);
            return Ok(());
        }
        if matches!(cmd, DrawCommand::BeginLayer { .. }) {
            let end = find_matching_end(cmds, idx);
            let lb = compute_layer_bbox(cmds, idx, end, width, height, dpi_scale);
            let added = push_layer_state_tight(
                stack,
                width,
                height,
                self.layer_bytes_in_use,
                lb,
                dpi_scale,
                cmd,
            )?;
            self.layer_bytes_in_use = self.layer_bytes_in_use.saturating_add(added);
            self.last_layer_peak_bytes = self
                .last_layer_peak_bytes
                .max(self.layer_bytes_in_use.saturating_sub(frame_bytes));
            return Ok(());
        }
        #[allow(clippy::cast_precision_loss)]
        let vp = crate::ir::Rect {
            x: 0.0,
            y: 0.0,
            width: (width as f32) / dpi_scale,
            height: (height as f32) / dpi_scale,
        };
        if stack.iter().all(|l| l.transform.is_identity()) && !cmd.is_visible_in(vp) {
            return Ok(());
        }
        self.paint_into_target(stack, root_buf, width, height, cmd, dpi_scale);
        Ok(())
    }

    fn paint_into_target(
        &mut self,
        stack: &mut [LayerState],
        root_buf: &mut [u8],
        width: u32,
        height: u32,
        cmd: &DrawCommand,
        dpi_scale: f32,
    ) {
        let Some(top) = stack.last_mut() else {
            draw_command(
                root_buf,
                width,
                height,
                cmd,
                &mut self.font_ctx,
                &mut self.layout_ctx,
                dpi_scale,
            );
            return;
        };
        if top.origin_x != 0 || top.origin_y != 0 {
            #[allow(clippy::cast_precision_loss)]
            let shifted = shift_command(
                cmd,
                (top.origin_x as f32) / dpi_scale,
                (top.origin_y as f32) / dpi_scale,
            );
            draw_command(
                &mut top.buf,
                top.buf_w,
                top.buf_h,
                &shifted,
                &mut self.font_ctx,
                &mut self.layout_ctx,
                dpi_scale,
            );
        } else {
            draw_command(
                &mut top.buf,
                top.buf_w,
                top.buf_h,
                cmd,
                &mut self.font_ctx,
                &mut self.layout_ctx,
                dpi_scale,
            );
        }
    }
}
