//! Offscreen RGBA8 readback, scene encoding helpers, and GPU-or-CPU fallback entry point.

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

use vello_gpu::Scene;
use vello_gpu::color::{AlphaColor, Srgb};
use vello_gpu::kurbo::{Rect, RoundedRect, Shape};

use super::GpuBackendPreference;
use super::adapter::SelectedAdapterInfo;
use super::renderer::GpuRenderer;
use crate::error::{Result, RsswindError};
use crate::paint::{PaintBox, RenderedFrame, RgbaColor, render_boxes};

const MAP_PENDING: u8 = 0;
const MAP_READY: u8 = 1;
const MAP_FAILED: u8 = 2;

/// Execution path taken by [`render_scene_gpu_or_cpu`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RenderPath {
    /// Hardware GPU rendering through `vello_gpu` + `wgpu`.
    GpuHardware,
    /// Software Vulkan/DX12 rasterizer (e.g. `lavapipe` or `WARP`) through `vello_gpu`.
    GpuSoftware,
    /// Deterministic CPU rendering through `vello_cpu`.
    CpuFallback,
}

/// Output frame paired with the backend path and optional adapter metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SceneRenderOutput {
    pub frame: RenderedFrame,
    pub path: RenderPath,
    pub adapter: Option<SelectedAdapterInfo>,
}

/// Encodes filled sharp or rounded rectangles into a `vello_gpu::Scene`.
#[must_use]
pub fn encode_boxes_scene(width: u16, height: u16, boxes: &[PaintBox]) -> Scene {
    let mut scene = Scene::new(width, height);
    for item in boxes {
        let x0 = f64::from(item.rect.x);
        let y0 = f64::from(item.rect.y);
        let x1 = x0 + f64::from(item.rect.width.max(0.0));
        let y1 = y0 + f64::from(item.rect.height.max(0.0));
        let radius = f64::from(item.border_radius.max(0.0));
        scene.set_paint(AlphaColor::<Srgb>::from_rgba8(
            item.fill.r,
            item.fill.g,
            item.fill.b,
            item.fill.a,
        ));
        if radius > 0.0 {
            scene.fill_path(&RoundedRect::new(x0, y0, x1, y1, radius).to_path(0.1));
        } else {
            scene.fill_rect(&Rect::new(x0, y0, x1, y1));
        }
    }
    scene
}

/// Renders `boxes` with `vello_gpu` when an adapter is usable, falling back to `vello_cpu`.
///
/// # Errors
///
/// Returns [`RsswindError::InvalidCanvasSize`] on invalid dimensions, or [`RsswindError::Gpu`]
/// when GPU rendering fails and `preference.allow_cpu_fallback` is `false`.
pub fn render_scene_gpu_or_cpu(
    width: u32,
    height: u32,
    background: RgbaColor,
    boxes: &[PaintBox],
    preference: GpuBackendPreference,
) -> Result<SceneRenderOutput> {
    let _ = checked_axis(width, width, height)?;
    let _ = checked_axis(height, width, height)?;

    match GpuRenderer::new_headless(preference, width, height, None)
        .and_then(|mut gpu| gpu.render_boxes_offscreen(background, boxes).map(|frame| (frame, gpu)))
    {
        Ok((frame, gpu)) => Ok(SceneRenderOutput {
            frame,
            path: gpu.render_path(),
            adapter: Some(gpu.adapter_info().clone()),
        }),
        Err(_) if preference.allow_cpu_fallback => {
            let frame = render_boxes(width, height, background, boxes)?;
            Ok(SceneRenderOutput {
                frame,
                path: RenderPath::CpuFallback,
                adapter: None,
            })
        }
        Err(err) => Err(err),
    }
}

pub(crate) struct OffscreenTarget {
    pub(crate) texture: wgpu::Texture,
    pub(crate) view: wgpu::TextureView,
    pub(crate) readback: wgpu::Buffer,
    pub(crate) padded_bpr: u32,
    pub(crate) size: wgpu::Extent3d,
}

pub(crate) fn checked_readback_layout(width: u32, height: u32) -> Result<(usize, u32, u64)> {
    let raw_row_bytes = width.checked_mul(4).ok_or_else(|| RsswindError::Gpu {
        message: "row byte count overflow".to_owned(),
    })?;
    let align = u64::from(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let padded_u64 = u64::from(raw_row_bytes).checked_next_multiple_of(align).ok_or_else(|| {
        RsswindError::Gpu {
            message: "aligned row stride overflow".to_owned(),
        }
    })?;
    let padded_bpr = u32::try_from(padded_u64).map_err(|_| RsswindError::Gpu {
        message: "aligned row stride exceeds u32".to_owned(),
    })?;
    let buf_size = padded_u64.checked_mul(u64::from(height)).ok_or_else(|| RsswindError::Gpu {
        message: "readback buffer size overflow".to_owned(),
    })?;
    let row_bytes = usize::try_from(raw_row_bytes).map_err(|_| RsswindError::Gpu {
        message: "row byte count exceeds usize".to_owned(),
    })?;
    Ok((row_bytes, padded_bpr, buf_size))
}

pub(crate) fn create_offscreen_target(
    device: &wgpu::Device,
    width: u32,
    height: u32,
) -> Result<OffscreenTarget> {
    let size = wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("rsswind-offscreen-target"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    super::display_list_gpu_helpers::make_offscreen_target(device, texture, view, width, height)
}

pub(crate) fn submit_and_readback_rgba8(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    mut encoder: wgpu::CommandEncoder,
    target: &OffscreenTarget,
    width: u32,
    height: u32,
) -> Result<RenderedFrame> {
    encoder.copy_texture_to_buffer(
        target.texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &target.readback,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(target.padded_bpr),
                rows_per_image: None,
            },
        },
        target.size,
    );
    let state = Arc::new(AtomicU8::new(MAP_PENDING));
    let callback_state = Arc::clone(&state);
    encoder.map_buffer_on_submit(&target.readback, wgpu::MapMode::Read, .., move |res| {
        let next = if res.is_ok() {
            MAP_READY
        } else {
            MAP_FAILED
        };
        callback_state.store(next, Ordering::Release);
    });
    queue.submit([encoder.finish()]);
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .map_err(|err| RsswindError::Gpu {
            message: format!("device poll failed: {err}"),
        })?;
    if state.load(Ordering::Acquire) != MAP_READY {
        return Err(RsswindError::Gpu {
            message: "offscreen readback buffer mapping failed".to_owned(),
        });
    }

    let rgba = unpack_unpremultiplied_rgba8(&target.readback, width, height, target.padded_bpr)?;
    target.readback.unmap();
    Ok(RenderedFrame {
        width,
        height,
        rgba,
    })
}

pub(crate) fn unpack_unpremultiplied_rgba8(
    buffer: &wgpu::Buffer,
    width: u32,
    height: u32,
    padded_bpr: u32,
) -> Result<Vec<u8>> {
    let view = buffer.get_mapped_range(..).map_err(|err| RsswindError::Gpu {
        message: format!("get_mapped_range failed: {err}"),
    })?;
    let row_bytes =
        width.checked_mul(4).and_then(|n| usize::try_from(n).ok()).ok_or_else(|| {
            RsswindError::Gpu {
                message: "row byte count overflow".to_owned(),
            }
        })?;
    let stride = usize::try_from(padded_bpr).map_err(|_| RsswindError::Gpu {
        message: "stride overflow".to_owned(),
    })?;
    let total_rows = usize::try_from(height).map_err(|_| RsswindError::Gpu {
        message: "height overflow".to_owned(),
    })?;
    let total_bytes = row_bytes.checked_mul(total_rows).ok_or_else(|| RsswindError::Gpu {
        message: "readback pixel count overflow".to_owned(),
    })?;
    let mut out = Vec::new();
    out.try_reserve_exact(total_bytes).map_err(|_| RsswindError::Gpu {
        message: "failed to allocate readback buffer".to_owned(),
    })?;

    for row in 0..total_rows {
        let start = row.checked_mul(stride).ok_or_else(|| RsswindError::Gpu {
            message: "readback row offset overflow".to_owned(),
        })?;
        let end = start.checked_add(row_bytes).ok_or_else(|| RsswindError::Gpu {
            message: "readback row end overflow".to_owned(),
        })?;
        let src = view.get(start..end).ok_or_else(|| RsswindError::Gpu {
            message: "readback buffer smaller than expected".to_owned(),
        })?;
        let (chunks, _) = src.as_chunks::<4>();
        for &[r, g, b, a] in chunks {
            out.extend_from_slice(&unpremultiply_pixel(r, g, b, a));
        }
    }
    Ok(out)
}

fn unpremultiply_pixel(r: u8, g: u8, b: u8, a: u8) -> [u8; 4] {
    if a == 0 || a == 255 {
        return [r, g, b, a];
    }
    let alpha = u16::from(a);
    let conv = |c: u8| -> u8 {
        let val = (u16::from(c) * 255 + alpha / 2) / alpha;
        u8::try_from(val.min(255)).unwrap_or(255)
    };
    [conv(r), conv(g), conv(b), a]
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
