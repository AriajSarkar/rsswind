//! Direct `vello_gpu` renderer supporting headless readback and window surface presentation.

use std::collections::HashSet;
use std::path::PathBuf;

use parley::{FontContext, LayoutContext};
use vello_gpu::{RenderTargetConfig, Renderer, Resources, Scene, TextureBindings, TextureId};

use super::GpuBackendPreference;
use super::adapter::{AcquiredAdapter, AdapterKind, SelectedAdapterInfo, acquire_adapter_blocking};
use super::display_list_gpu_helpers::{render_settings_with_cache, run_render_pass};
use super::image_cache::GpuImageCache;
use super::pipeline_cache;
pub use super::readback::{
    RenderPath, SceneRenderOutput, encode_boxes_scene, render_scene_gpu_or_cpu,
};
use super::readback::{checked_axis, submit_and_readback_rgba8};
use super::text_cache::GpuTextCache;
use crate::error::{Result, RsswindError};
use crate::ir::Color;
use crate::paint::{PaintBox, RenderedFrame, RgbaColor};

/// Stateful `vello_gpu 0.5.0` renderer backed by a `wgpu 30` device and optional pipeline cache.
pub struct GpuRenderer {
    pub(crate) device: wgpu::Device,
    pub(crate) queue: wgpu::Queue,
    adapter_info: SelectedAdapterInfo,
    raw_adapter_info: wgpu::AdapterInfo,
    pub(crate) pipeline_cache: Option<wgpu::PipelineCache>,
    cache_path: Option<PathBuf>,
    pub(crate) renderer: Renderer,
    pub(crate) resources: Resources,
    pub(crate) target_config: RenderTargetConfig,
    pub(crate) font_ctx: FontContext,
    pub(crate) layout_ctx: LayoutContext<()>,
    pub(crate) text_cache: GpuTextCache,
    pub(crate) image_cache: GpuImageCache,
    pub(crate) scene: Option<Scene>,
    pub(crate) backdrop: Option<super::backdrop_scratch::BackdropScratch>,
    pub(crate) cached_bindings: TextureBindings,
    pub(crate) bound_ids: HashSet<TextureId>,
    pub(crate) frame_gen: u64,
    pub(crate) offscreen_target: Option<super::readback::OffscreenTarget>,
    pub(crate) pipeline_cache_dirty: bool,
}

impl GpuRenderer {
    /// Initializes a `vello_gpu` renderer from an already acquired adapter.
    ///
    /// # Errors
    ///
    /// Returns [`RsswindError::InvalidCanvasSize`] if `width` or `height` is `0`, or
    /// [`RsswindError::Gpu`] if device creation fails.
    pub fn new(
        acquired: AcquiredAdapter,
        width: u16,
        height: u16,
        format: wgpu::TextureFormat,
        cache_path: Option<PathBuf>,
    ) -> Result<Self> {
        if width == 0 || height == 0 {
            return Err(RsswindError::InvalidCanvasSize {
                width: width.into(),
                height: height.into(),
            });
        }
        let required_features = pipeline_cache::device_features_for_adapter(&acquired.adapter);
        let desc = wgpu::DeviceDescriptor {
            label: Some("rsswind-gpu-device"),
            required_features,
            required_limits: acquired.adapter.limits(),
            experimental_features: wgpu::ExperimentalFeatures::disabled(),
            // Favor compact sub-allocation slabs for 2D UI workloads (especially shared iGPU RAM).
            memory_hints: wgpu::MemoryHints::Manual {
                suballocated_device_memory_block_size: (4 * 1024 * 1024)..(16 * 1024 * 1024),
            },
            trace: wgpu::Trace::Off,
        };
        let (device, queue) =
            pollster::block_on(acquired.adapter.request_device(&desc)).map_err(|err| {
                RsswindError::Gpu {
                    message: format!("request_device failed: {err}"),
                }
            })?;
        let cache =
            pipeline_cache::load_pipeline_cache(&acquired.adapter, &device, cache_path.as_deref());
        let settings = render_settings_with_cache(cache.as_ref());
        let target_config = RenderTargetConfig {
            format,
            width,
            height,
        };
        let (renderer, resources) = Renderer::new_with(&device, &queue, &target_config, settings);
        Ok(Self {
            device,
            queue,
            adapter_info: acquired.info,
            raw_adapter_info: acquired.raw_info,
            pipeline_cache: cache,
            cache_path,
            renderer,
            resources,
            target_config,
            font_ctx: FontContext::new(),
            layout_ctx: LayoutContext::new(),
            text_cache: GpuTextCache::default(),
            image_cache: GpuImageCache::default(),
            scene: None,
            backdrop: None,
            cached_bindings: TextureBindings::new(),
            bound_ids: HashSet::new(),
            frame_gen: 0,
            offscreen_target: None,
            pipeline_cache_dirty: false,
        })
    }

    /// Creates a headless offscreen `Rgba8Unorm` renderer using `preference`.
    ///
    /// # Errors
    ///
    /// Returns [`RsswindError::InvalidCanvasSize`] on invalid dimensions or
    /// [`RsswindError::Gpu`] when no compatible adapter or device is available.
    pub fn new_headless(
        preference: GpuBackendPreference,
        width: u32,
        height: u32,
        cache_path: Option<PathBuf>,
    ) -> Result<Self> {
        let w = checked_axis(width, width, height)?;
        let h = checked_axis(height, width, height)?;
        let acquired = acquire_adapter_blocking(preference)?;
        Self::new(acquired, w, h, wgpu::TextureFormat::Rgba8Unorm, cache_path)
    }

    /// Returns metadata for the active GPU adapter.
    #[must_use]
    pub const fn adapter_info(&self) -> &SelectedAdapterInfo {
        &self.adapter_info
    }

    /// Returns `GpuHardware` or `GpuSoftware` for the active adapter.
    #[must_use]
    pub const fn render_path(&self) -> RenderPath {
        if matches!(self.adapter_info.kind, AdapterKind::SoftwareCpu) {
            RenderPath::GpuSoftware
        } else {
            RenderPath::GpuHardware
        }
    }

    /// Rebuilds target-dependent pipelines/resources only when size or surface format changes.
    ///
    /// # Errors
    ///
    /// Returns [`RsswindError::InvalidCanvasSize`] if `width` or `height` is `0`.
    pub fn reconfigure(
        &mut self,
        width: u16,
        height: u16,
        format: wgpu::TextureFormat,
    ) -> Result<()> {
        if width == 0 || height == 0 {
            return Err(RsswindError::InvalidCanvasSize {
                width: width.into(),
                height: height.into(),
            });
        }
        if self.target_config.width == width
            && self.target_config.height == height
            && self.target_config.format == format
        {
            return Ok(());
        }
        let settings = render_settings_with_cache(self.pipeline_cache.as_ref());
        let config = RenderTargetConfig {
            format,
            width,
            height,
        };
        let (renderer, resources) =
            Renderer::new_with(&self.device, &self.queue, &config, settings);
        self.renderer = renderer;
        self.resources = resources;
        self.target_config = config;
        self.scene = None;
        Ok(())
    }

    /// Persists the active `wgpu::PipelineCache` to disk if enabled and configured with a path.
    ///
    /// # Errors
    ///
    /// Returns [`RsswindError::Gpu`] if saving fails.
    pub fn save_pipeline_cache(&self) -> Result<()> {
        if let (Some(cache), Some(path)) = (&self.pipeline_cache, &self.cache_path) {
            pipeline_cache::save_pipeline_cache(cache, &self.raw_adapter_info, path)?;
        }
        Ok(())
    }

    /// Renders `boxes` offscreen and reads back straight RGBA8 pixels.
    ///
    /// # Errors
    /// Returns [`RsswindError::Gpu`] if rendering or readback mapping fails.
    pub fn render_boxes_offscreen(
        &mut self,
        background: RgbaColor,
        boxes: &[PaintBox],
    ) -> Result<RenderedFrame> {
        let scene = encode_boxes_scene(self.target_config.width, self.target_config.height, boxes);
        self.render_scene_offscreen(&scene, background)
    }

    /// Renders an arbitrary `vello_gpu::Scene` offscreen and reads back straight RGBA8 pixels.
    ///
    /// # Errors
    ///
    /// Returns [`RsswindError::Gpu`] if rendering or buffer readback fails.
    pub fn render_scene_offscreen(
        &mut self,
        scene: &Scene,
        background: RgbaColor,
    ) -> Result<RenderedFrame> {
        let width = u32::from(self.target_config.width);
        let height = u32::from(self.target_config.height);
        self.reconfigure(
            self.target_config.width,
            self.target_config.height,
            wgpu::TextureFormat::Rgba8Unorm,
        )?;
        let target = self.take_or_create_offscreen_target(width, height)?;
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("rsswind-offscreen-encoder"),
        });
        let color = Color::from_srgb_u8(background.r, background.g, background.b, background.a);
        run_render_pass(
            &mut self.renderer,
            &mut self.resources,
            scene,
            color,
            &target.view,
            &TextureBindings::new(),
            &mut encoder,
        )?;
        let res =
            submit_and_readback_rgba8(&self.device, &self.queue, encoder, &target, width, height);
        self.offscreen_target = Some(target);
        res
    }

    /// Renders `boxes` into an acquired window `wgpu::SurfaceTexture` (caller calls `.present()`).
    ///
    /// # Errors
    ///
    /// Returns [`RsswindError::InvalidCanvasSize`] or [`RsswindError::Gpu`] on failure.
    pub fn render_to_surface_texture(
        &mut self,
        surface_texture: &wgpu::SurfaceTexture,
        format: wgpu::TextureFormat,
        background: RgbaColor,
        boxes: &[PaintBox],
    ) -> Result<()> {
        let (tw, th) = (surface_texture.texture.width(), surface_texture.texture.height());
        let scene = encode_boxes_scene(checked_axis(tw, tw, th)?, checked_axis(th, tw, th)?, boxes);
        self.render_scene_to_surface(&scene, background, surface_texture, format)
    }

    /// Renders an arbitrary `vello_gpu::Scene` into a window `wgpu::SurfaceTexture`.
    ///
    /// # Errors
    ///
    /// Returns [`RsswindError::InvalidCanvasSize`] or [`RsswindError::Gpu`] on failure.
    pub fn render_scene_to_surface(
        &mut self,
        scene: &Scene,
        background: RgbaColor,
        surface_texture: &wgpu::SurfaceTexture,
        format: wgpu::TextureFormat,
    ) -> Result<()> {
        let (tw, th) = (surface_texture.texture.width(), surface_texture.texture.height());
        self.reconfigure(checked_axis(tw, tw, th)?, checked_axis(th, tw, th)?, format)?;
        let view = surface_texture.texture.create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("rsswind-surface-encoder"),
        });
        let color = Color::from_srgb_u8(background.r, background.g, background.b, background.a);
        run_render_pass(
            &mut self.renderer,
            &mut self.resources,
            scene,
            color,
            &view,
            &TextureBindings::new(),
            &mut encoder,
        )?;
        self.queue.submit([encoder.finish()]);
        Ok(())
    }
}
