//! Direct `DisplayList` -> `vello_gpu::Scene` encoder and `GpuRenderer` display-list APIs.

use vello_gpu::kurbo::Affine;
use vello_gpu::{Scene, TextureBindings};

use super::display_list_gpu_encode::encode_commands;
use super::display_list_gpu_helpers::run_render_pass;
use super::readback::{checked_axis, submit_and_readback_rgba8};
use super::renderer::GpuRenderer;
use crate::error::Result;
use crate::ir::Color;
use crate::layout::text::{register_font_bytes, sanitize_dpi_scale};
use crate::paint::{DisplayList, RenderedFrame};

impl GpuRenderer {
    /// Registers custom or icon font bytes (TTF/OTF/TTC) for GPU text shaping and clears cached runs.
    pub fn register_font_bytes(&mut self, bytes: Vec<u8>) -> usize {
        let count = register_font_bytes(&mut self.font_ctx, bytes);
        if count > 0 {
            self.text_cache.clear();
            if let Some(s) = self.backdrop.as_mut() {
                s.subpixel_cache.clear();
            }
        }
        count
    }

    /// Renders a [`DisplayList`] directly on `vello_gpu` offscreen and reads back RGBA8 pixels.
    ///
    /// # Errors
    ///
    /// Returns [`crate::RsswindError::InvalidCanvasSize`] or [`crate::RsswindError::Gpu`].
    pub fn render_display_list_offscreen(
        &mut self,
        display_list: &DisplayList,
        dpi_scale: f32,
    ) -> Result<RenderedFrame> {
        let w = checked_axis(display_list.width, display_list.width, display_list.height)?;
        let h = checked_axis(display_list.height, display_list.width, display_list.height)?;
        if super::display_list_gpu_backdrop::has_intermediate_pass(&display_list.commands) {
            return super::display_list_gpu_backdrop::render_with_backdrop_offscreen(
                self,
                w,
                h,
                display_list,
                dpi_scale,
            );
        }
        self.reconfigure(w, h, wgpu::TextureFormat::Rgba8Unorm)?;
        let (scene, clear) = self.encode_display_list_scene(w, h, display_list, dpi_scale, None);
        let target =
            self.take_or_create_offscreen_target(display_list.width, display_list.height)?;
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("rsswind-gpu-dl-offscreen"),
        });
        let pass_res = run_render_pass(
            &mut self.renderer,
            &mut self.resources,
            &scene,
            clear,
            &target.view,
            &self.cached_bindings,
            &mut encoder,
        );
        self.scene = Some(scene);
        if let Err(err) = pass_res {
            self.offscreen_target = Some(target);
            return Err(err);
        }
        let res = submit_and_readback_rgba8(
            &self.device,
            &self.queue,
            encoder,
            &target,
            display_list.width,
            display_list.height,
        );
        self.offscreen_target = Some(target);
        res
    }

    /// Renders a [`DisplayList`] directly into a window `wgpu::SurfaceTexture`.
    ///
    /// # Errors
    ///
    /// Returns [`crate::RsswindError::InvalidCanvasSize`] or [`crate::RsswindError::Gpu`].
    pub fn render_display_list_to_surface(
        &mut self,
        display_list: &DisplayList,
        dpi_scale: f32,
        surface_texture: &wgpu::SurfaceTexture,
        format: wgpu::TextureFormat,
    ) -> Result<()> {
        self.render_display_list_to_surface_with_clear(
            display_list,
            dpi_scale,
            None,
            surface_texture,
            format,
        )
    }

    pub(crate) fn render_display_list_to_surface_with_clear(
        &mut self,
        display_list: &DisplayList,
        dpi_scale: f32,
        fallback_clear: Option<Color>,
        surface_texture: &wgpu::SurfaceTexture,
        format: wgpu::TextureFormat,
    ) -> Result<()> {
        let tex_w = surface_texture.texture.width();
        let tex_h = surface_texture.texture.height();
        let w = checked_axis(tex_w, tex_w, tex_h)?;
        let h = checked_axis(tex_h, tex_w, tex_h)?;
        if super::display_list_gpu_backdrop::has_intermediate_pass(&display_list.commands) {
            return super::display_list_gpu_backdrop::render_with_backdrop_surface(
                self,
                w,
                h,
                display_list,
                dpi_scale,
                fallback_clear,
                surface_texture,
                format,
            );
        }
        self.reconfigure(w, h, format)?;
        let (scene, clear) =
            self.encode_display_list_scene(w, h, display_list, dpi_scale, fallback_clear);
        let view = surface_texture.texture.create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("rsswind-gpu-dl-surface"),
        });
        let pass_res = run_render_pass(
            &mut self.renderer,
            &mut self.resources,
            &scene,
            clear,
            &view,
            &self.cached_bindings,
            &mut encoder,
        );
        self.scene = Some(scene);
        pass_res?;
        self.queue.submit([encoder.finish()]);
        Ok(())
    }

    fn encode_display_list_scene(
        &mut self,
        width: u16,
        height: u16,
        display_list: &DisplayList,
        dpi_scale: f32,
        fallback_clear: Option<Color>,
    ) -> (Scene, Color) {
        let scale = sanitize_dpi_scale(dpi_scale);
        self.frame_gen = self.frame_gen.saturating_add(1);
        if self.frame_gen.is_multiple_of(60) {
            self.trim_idle();
        }
        self.mark_pipeline_cache_dirty();
        // Reset cached bindings only at frame start so textures evicted in the previous frame
        // stay bound until after its GPU submission completes.
        if self.image_cache.take_evicted() {
            self.cached_bindings = TextureBindings::new();
            self.bound_ids.clear();
        }
        let mut scene = match self.scene.take() {
            Some(mut reused) if reused.width() == width && reused.height() == height => {
                reused.reset();
                reused
            }
            _ => Scene::new(width, height),
        };
        let mut clear = fallback_clear.unwrap_or(Color::TRANSPARENT);
        let mut current_transform = Affine::scale(f64::from(scale));
        scene.set_transform(current_transform);
        let viewport = crate::ir::Rect {
            x: 0.0,
            y: 0.0,
            width: f32::from(width) / scale,
            height: f32::from(height) / scale,
        };
        let mut layer_stack = Vec::new();
        encode_commands(
            self,
            &display_list.commands,
            scale,
            viewport,
            fallback_clear,
            &mut scene,
            &mut clear,
            &mut current_transform,
            &mut layer_stack,
        );
        while let Some(frame) = layer_stack.pop() {
            for _ in 0..frame.pushed_layers {
                scene.pop_layer();
            }
            for _ in 0..frame.pushed_clips {
                scene.pop_clip();
            }
        }
        (scene, clear)
    }
}
