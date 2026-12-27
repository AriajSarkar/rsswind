//! Hardware-accelerated `wgpu` surface presenter powered by `vello_gpu`.

use std::path::PathBuf;
use std::sync::Arc;

use winit::window::Window;

use crate::error::{Result, RsswindError};
use crate::gpu::{
    GpuBackendPreference, GpuRenderer, RenderPath, SelectedAdapterInfo, acquire_adapter_on,
    create_instance,
};
use crate::ir::Color;
use crate::layout::text::sanitize_dpi_scale;
use crate::paint::build_display_list_with_scrollbars;
use crate::ui::AppState;

use super::window::FramePresenter;

/// Live window presenter rendering `DisplayList` frames directly on `wgpu` via `vello_gpu`.
pub struct ShellPresenter {
    preference: GpuBackendPreference,
    clear_color: Color,
    cache_path: Option<PathBuf>,
    surface: Option<wgpu::Surface<'static>>,
    surface_config: Option<wgpu::SurfaceConfiguration>,
    renderer: Option<GpuRenderer>,
    registered_font_count: usize,
    width: u32,
    height: u32,
    scale_factor: f64,
}

impl ShellPresenter {
    /// Creates a new `vello_gpu` window presenter with the preferred backend policy and clear color.
    #[must_use]
    pub const fn new(preference: GpuBackendPreference, clear_color: Color) -> Self {
        Self {
            preference,
            clear_color,
            cache_path: None,
            surface: None,
            surface_config: None,
            renderer: None,
            registered_font_count: 0,
            width: 1,
            height: 1,
            scale_factor: 1.0,
        }
    }

    /// Sets an optional path for persisting the Vulkan `wgpu::PipelineCache`.
    #[must_use]
    pub fn with_pipeline_cache(mut self, path: impl Into<PathBuf>) -> Self {
        self.cache_path = Some(path.into());
        self
    }

    /// Updates the frame clear color used when building the `DisplayList`.
    pub const fn set_clear_color(&mut self, color: Color) {
        self.clear_color = color;
    }

    /// Returns the active [`RenderPath`] once initialized.
    #[must_use]
    pub fn render_path(&self) -> Option<RenderPath> {
        self.renderer.as_ref().map(GpuRenderer::render_path)
    }

    /// Returns metadata for the selected GPU adapter once initialized.
    #[must_use]
    pub fn adapter_info(&self) -> Option<&SelectedAdapterInfo> {
        self.renderer.as_ref().map(GpuRenderer::adapter_info)
    }

    fn configure_surface(&mut self, force: bool) {
        if let (Some(surface), Some(config), Some(renderer)) =
            (&self.surface, &mut self.surface_config, &self.renderer)
        {
            let target_w = self.width.max(1);
            let target_h = self.height.max(1);
            if !force && config.width == target_w && config.height == target_h {
                return;
            }
            config.width = target_w;
            config.height = target_h;
            surface.configure(&renderer.device, config);
        }
    }
}

impl FramePresenter for ShellPresenter {
    fn attach_window(&mut self, window: Arc<Window>) -> Result<()> {
        let size = window.inner_size();
        self.width = size.width.max(1);
        self.height = size.height.max(1);
        self.scale_factor = window.scale_factor();

        let instance = create_instance(self.preference);
        let surface = instance.create_surface(window).map_err(|err| RsswindError::Gpu {
            message: format!("failed to create wgpu surface: {err}"),
        })?;
        let acquired =
            pollster::block_on(acquire_adapter_on(&instance, self.preference, Some(&surface)))?;
        let caps = surface.get_capabilities(&acquired.adapter);
        let format = pick_surface_format(&caps.formats).ok_or_else(|| RsswindError::Gpu {
            message: "surface exposes no compatible texture format".to_owned(),
        })?;
        let alpha_mode =
            caps.alpha_modes.first().copied().unwrap_or(wgpu::CompositeAlphaMode::Opaque);
        let w_u16 = u16::try_from(self.width).unwrap_or(u16::MAX);
        let h_u16 = u16::try_from(self.height).unwrap_or(u16::MAX);
        let renderer = GpuRenderer::new(acquired, w_u16, h_u16, format, self.cache_path.clone())?;
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            color_space: wgpu::SurfaceColorSpace::Auto,
            width: self.width,
            height: self.height,
            present_mode: wgpu::PresentMode::AutoVsync,
            desired_maximum_frame_latency: 2,
            alpha_mode,
            view_formats: vec![],
        };
        surface.configure(&renderer.device, &config);
        self.surface = Some(surface);
        self.surface_config = Some(config);
        self.renderer = Some(renderer);
        Ok(())
    }

    fn resize(&mut self, width: u32, height: u32, scale_factor: f64) -> Result<()> {
        self.width = width.max(1);
        self.height = height.max(1);
        self.scale_factor = scale_factor;
        self.configure_surface(false);
        Ok(())
    }

    fn present(
        &mut self,
        app: &AppState,
        width: u32,
        height: u32,
        scale_factor: f64,
    ) -> Result<()> {
        let Some(surface) = self.surface.as_ref() else {
            return Err(RsswindError::Shell {
                message: "ShellPresenter presented before attach_window".to_owned(),
            });
        };
        let Some(renderer) = self.renderer.as_mut() else {
            return Err(RsswindError::Gpu {
                message: "GpuRenderer not initialized".to_owned(),
            });
        };
        let Some(config) = self.surface_config.as_ref() else {
            return Err(RsswindError::Gpu {
                message: "SurfaceConfiguration missing".to_owned(),
            });
        };
        let fonts = app.registered_fonts();
        if self.registered_font_count < fonts.len() {
            for bytes in &fonts[self.registered_font_count..] {
                renderer.register_font_bytes(bytes.clone());
            }
            self.registered_font_count = fonts.len();
        }

        let frame = match surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(tex)
            | wgpu::CurrentSurfaceTexture::Suboptimal(tex) => tex,
            wgpu::CurrentSurfaceTexture::Lost | wgpu::CurrentSurfaceTexture::Outdated => {
                self.width = width.max(1);
                self.height = height.max(1);
                self.configure_surface(true);
                return Ok(());
            }
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => {
                return Ok(());
            }
            wgpu::CurrentSurfaceTexture::Validation => {
                return Err(RsswindError::Gpu {
                    message: "surface acquire failed with validation error".to_owned(),
                });
            }
        };

        let target_w = width.max(1);
        let target_h = height.max(1);
        #[allow(clippy::cast_possible_truncation)]
        let dpi_scale = sanitize_dpi_scale(scale_factor as f32);
        let fallback_clear = Some(self.clear_color);
        if let Some(cached) = app.last_display_list_for(target_w, target_h, dpi_scale) {
            renderer.render_display_list_to_surface_with_clear(
                cached,
                dpi_scale,
                fallback_clear,
                &frame,
                config.format,
            )?;
        } else {
            let dl = build_display_list_with_scrollbars(
                target_w,
                target_h,
                self.clear_color,
                app.resolved(),
                app.stacking(),
                app.hovered_scrollbar(),
                app.active_scrollbar(),
            );
            renderer.render_display_list_to_surface_with_clear(
                &dl,
                dpi_scale,
                fallback_clear,
                &frame,
                config.format,
            )?;
        }
        renderer.queue.present(frame);
        Ok(())
    }
}

impl Drop for ShellPresenter {
    fn drop(&mut self) {
        if let Some(renderer) = &self.renderer {
            let _ = renderer.save_pipeline_cache();
        }
    }
}

/// Picks a non-sRGB surface format matching `AlphaColor<Srgb>` output to prevent double gamma.
fn pick_surface_format(formats: &[wgpu::TextureFormat]) -> Option<wgpu::TextureFormat> {
    [
        wgpu::TextureFormat::Bgra8Unorm,
        wgpu::TextureFormat::Rgba8Unorm,
        wgpu::TextureFormat::Bgra8UnormSrgb,
        wgpu::TextureFormat::Rgba8UnormSrgb,
    ]
    .into_iter()
    .find(|fmt| formats.contains(fmt))
    .or_else(|| formats.first().copied())
}
