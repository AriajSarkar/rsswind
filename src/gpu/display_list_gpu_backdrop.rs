//! Multi-pass GPU `backdrop-filter: blur()` entry points for `vello_gpu`.
//!
//! Lazily allocates intermediate textures only when a [`DisplayList`] contains a
//! [`DrawCommand::BackdropBlur`], leaving normal frames at zero extra cost.

use vello_gpu::kurbo::Affine;
use vello_gpu::peniko::{ImageQuality, ImageSampler};
use vello_gpu::{
    Image, ImageSource, RenderOptions, RenderTarget, Scene, TextureBindings, TextureRegion,
};

use super::display_list_gpu_backdrop_pass::{
    BACKDROP_TEXTURE_ID, BackdropScratch, apply_blur_pass, flush_chunk, gpu_err,
};
use super::display_list_gpu_helpers::make_offscreen_target;
use super::display_list_gpu_text::encode_command;
use super::readback::submit_and_readback_rgba8;
use super::renderer::GpuRenderer;
use crate::error::Result;
use crate::ir::{Color, Rect};
use crate::layout::text::sanitize_dpi_scale;
use crate::paint::{DisplayList, DrawCommand, RenderedFrame};

pub(super) fn has_backdrop_blur(commands: &[DrawCommand]) -> bool {
    commands.iter().any(|cmd| {
        matches!(cmd, DrawCommand::BackdropBlur { blur_radius, rect, .. }
            if *blur_radius * 0.5 > 0.05 && rect.width > 0.0 && rect.height > 0.0)
    })
}

pub(super) fn render_with_backdrop_offscreen(
    gpu: &mut GpuRenderer,
    width: u16,
    height: u16,
    display_list: &DisplayList,
    dpi_scale: f32,
) -> Result<RenderedFrame> {
    gpu.reconfigure(width, height, wgpu::TextureFormat::Rgba8Unorm)?;
    let (tex, view) = render_intermediate(gpu, width, height, display_list, dpi_scale, None)?;
    let target =
        make_offscreen_target(&gpu.device, tex, view, u32::from(width), u32::from(height))?;
    let encoder = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("rsswind-backdrop-readback"),
    });
    submit_and_readback_rgba8(
        &gpu.device,
        &gpu.queue,
        encoder,
        &target,
        width.into(),
        height.into(),
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_with_backdrop_surface(
    gpu: &mut GpuRenderer,
    width: u16,
    height: u16,
    display_list: &DisplayList,
    dpi_scale: f32,
    fallback_clear: Option<Color>,
    surface_texture: &wgpu::SurfaceTexture,
    format: wgpu::TextureFormat,
) -> Result<()> {
    gpu.reconfigure(width, height, wgpu::TextureFormat::Rgba8Unorm)?;
    let _ = render_intermediate(gpu, width, height, display_list, dpi_scale, fallback_clear)?;
    gpu.reconfigure(width, height, format)?;
    let scratch = gpu.backdrop.as_ref().ok_or_else(|| gpu_err("backdrop scratch missing"))?;
    let mut blit = Scene::new(width, height);
    blit.set_paint(Image {
        image: ImageSource::external_texture(BACKDROP_TEXTURE_ID, TextureRegion::Full, true),
        sampler: ImageSampler::new().with_quality(ImageQuality::Low),
    });
    blit.fill_rect(&vello_gpu::kurbo::Rect::new(0.0, 0.0, f64::from(width), f64::from(height)));
    let view = surface_texture.texture.create_view(&wgpu::TextureViewDescriptor::default());
    let mut enc = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("rsswind-backdrop-blit"),
    });
    let target = RenderTarget {
        view: &view,
        depth_view: None,
    };
    gpu.renderer
        .render(
            &blit,
            &mut gpu.resources,
            &mut enc,
            target,
            &scratch.blit_bindings,
            RenderOptions::default(),
        )
        .map_err(|e| gpu_err(&format!("backdrop blit failed: {e}")))?;
    gpu.queue.submit([enc.finish()]);
    Ok(())
}

fn render_intermediate(
    gpu: &mut GpuRenderer,
    width: u16,
    height: u16,
    display_list: &DisplayList,
    dpi_scale: f32,
    fallback_clear: Option<Color>,
) -> Result<(wgpu::Texture, wgpu::TextureView)> {
    let scale = sanitize_dpi_scale(dpi_scale);
    gpu.frame_gen = gpu.frame_gen.saturating_add(1);
    if gpu.image_cache.take_evicted() {
        gpu.cached_bindings = TextureBindings::new();
        gpu.bound_ids.clear();
    }
    if !gpu.backdrop.as_ref().is_some_and(|s| s.width == width && s.height == height) {
        gpu.backdrop = Some(BackdropScratch::new(&gpu.device, width, height));
    }
    let mut scene = Scene::new(width, height);
    let mut clear = fallback_clear.unwrap_or(Color::TRANSPARENT);
    let mut current_transform = Affine::scale(f64::from(scale));
    scene.set_transform(current_transform);
    let vp = Rect {
        x: 0.0,
        y: 0.0,
        width: f32::from(width) / scale,
        height: f32::from(height) / scale,
    };
    let (mut layer_stack, mut is_first) = (Vec::new(), true);
    for cmd in &display_list.commands {
        if let DrawCommand::BackdropBlur {
            rect,
            radii,
            blur_radius,
            clip,
        } = cmd
            && layer_stack.is_empty()
        {
            flush_chunk(gpu, &scene, clear, is_first)?;
            is_first = false;
            apply_blur_pass(gpu, width, height, scale, *rect, *radii, *blur_radius, *clip)?;
            scene.reset();
            scene.set_transform(current_transform);
            continue;
        }
        encode_command(
            gpu,
            cmd,
            scale,
            vp,
            fallback_clear,
            &mut scene,
            &mut clear,
            &mut current_transform,
            &mut layer_stack,
        );
    }
    while let Some(frame) = layer_stack.pop() {
        for _ in 0..frame.pushed_layers {
            scene.pop_layer();
        }
        for _ in 0..frame.pushed_clips {
            scene.pop_clip();
        }
    }
    flush_chunk(gpu, &scene, clear, is_first)?;
    let s = gpu.backdrop.as_ref().ok_or_else(|| gpu_err("backdrop scratch missing"))?;
    Ok((s.inter_tex.clone(), s.inter_view.clone()))
}
