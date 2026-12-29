//! Multi-pass GPU `backdrop-filter` entry points for `vello_gpu`.
//!
//! Upstream gap (`vello_gpu 0.5.0`): no built-in backdrop-sampling/backdrop-filter primitive.
//! Implemented with lazily allocated scratch textures + pooled offscreen render targets on public
//! `wgpu` APIs (zero fork, zero `unsafe`; normal frames pay zero extra VRAM). Remove once
//! `vello_gpu` ships native backdrop-filter support.

use vello_gpu::kurbo::Affine;
use vello_gpu::peniko::{ImageQuality, ImageSampler};
use vello_gpu::{
    Image, ImageSource, RenderOptions, RenderTarget, Scene, TextureBindings, TextureRegion,
};

use super::display_list_gpu_backdrop_pass::{BACKDROP_TEXTURE_ID, BackdropScratch, gpu_err};
use super::pooled_pass::{PassCtx, needs_pooled_pass, render_slice_to};
use super::readback::submit_and_readback_rgba8;
use super::renderer::GpuRenderer;
use crate::error::Result;
use crate::ir::{Color, Rect};
use crate::layout::text::sanitize_dpi_scale;
use crate::paint::{DisplayList, DrawCommand, RenderedFrame};

pub(super) fn has_intermediate_pass(commands: &[DrawCommand]) -> bool {
    needs_pooled_pass(commands)
}

pub(super) fn render_with_backdrop_offscreen(
    gpu: &mut GpuRenderer,
    width: u16,
    height: u16,
    display_list: &DisplayList,
    dpi_scale: f32,
) -> Result<RenderedFrame> {
    let target_fmt = wgpu::TextureFormat::Rgba8Unorm;
    gpu.reconfigure(width, height, target_fmt)?;
    let (tex, view) =
        render_intermediate(gpu, width, height, target_fmt, display_list, dpi_scale, None)?;
    let mut target = gpu.take_or_create_offscreen_target(u32::from(width), u32::from(height))?;
    target.texture = tex;
    target.view = view;
    let encoder = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("rsswind-backdrop-readback"),
    });
    let res = submit_and_readback_rgba8(
        &gpu.device,
        &gpu.queue,
        encoder,
        &target,
        width.into(),
        height.into(),
    );
    gpu.offscreen_target = Some(target);
    res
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
    let scratch_fmt = if format.is_srgb() {
        wgpu::TextureFormat::Rgba8Unorm
    } else {
        format
    };
    let _ = render_intermediate(
        gpu,
        width,
        height,
        scratch_fmt,
        display_list,
        dpi_scale,
        fallback_clear,
    )?;
    if scratch_fmt == format {
        gpu.reconfigure(width, height, scratch_fmt)?;
    } else {
        gpu.reconfigure(width, height, format)?;
    }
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
    format: wgpu::TextureFormat,
    display_list: &DisplayList,
    dpi_scale: f32,
    fallback_clear: Option<Color>,
) -> Result<(wgpu::Texture, wgpu::TextureView)> {
    let scale = sanitize_dpi_scale(dpi_scale);
    gpu.frame_gen = gpu.frame_gen.saturating_add(1);
    if gpu.frame_gen.is_multiple_of(60) {
        gpu.trim_idle();
    }
    gpu.mark_pipeline_cache_dirty();
    if gpu.image_cache.take_evicted() {
        gpu.cached_bindings = TextureBindings::new();
        gpu.bound_ids.clear();
    }
    if !gpu
        .backdrop
        .as_ref()
        .is_some_and(|s| s.width == width && s.height == height && s.format == format)
    {
        gpu.backdrop = Some(BackdropScratch::new(&gpu.device, width, height, format));
    }
    let (inter_tex, inter_view) = {
        let s = gpu.backdrop.as_ref().ok_or_else(|| gpu_err("backdrop scratch missing"))?;
        (s.inter_tex.clone(), s.inter_view.clone())
    };
    let clear = fallback_clear.unwrap_or(Color::TRANSPARENT);
    let ctx = PassCtx {
        width,
        height,
        scale,
        vp: Rect {
            x: 0.0,
            y: 0.0,
            width: f32::from(width) / scale,
            height: f32::from(height) / scale,
        },
        fallback_clear,
    };
    render_slice_to(
        gpu,
        &ctx,
        &display_list.commands,
        &inter_tex,
        &inter_view,
        Affine::scale(f64::from(scale)),
        clear,
        true,
        0,
    )?;
    Ok((inter_tex, inter_view))
}
