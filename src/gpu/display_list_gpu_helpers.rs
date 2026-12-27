//! Geometry, color, border, gradient, transform, and render-pass helpers for `vello_gpu`.

use vello_gpu::color::{AlphaColor, Srgb};
use vello_gpu::kurbo::{Affine, BezPath, Rect as KurboRect, RoundedRect, RoundedRectRadii, Shape};
use vello_gpu::peniko::{BlendMode as PenikoBlendMode, Compose, Mix};

use super::readback::{OffscreenTarget, checked_readback_layout};
use crate::ir::{BlendMode, Color, CornerRadii, Rect, Transform2D};

pub(super) fn to_peniko_blend(mode: BlendMode) -> Option<PenikoBlendMode> {
    let mix = match mode {
        BlendMode::Normal => return None,
        BlendMode::Multiply => Mix::Multiply,
        BlendMode::Screen => Mix::Screen,
        BlendMode::Overlay => Mix::Overlay,
        BlendMode::Darken => Mix::Darken,
        BlendMode::Lighten => Mix::Lighten,
        BlendMode::ColorDodge => Mix::ColorDodge,
        BlendMode::ColorBurn => Mix::ColorBurn,
        BlendMode::HardLight => Mix::HardLight,
        BlendMode::SoftLight => Mix::SoftLight,
        BlendMode::Difference => Mix::Difference,
        BlendMode::Exclusion => Mix::Exclusion,
        BlendMode::Hue => Mix::Hue,
        BlendMode::Saturation => Mix::Saturation,
        BlendMode::Color => Mix::Color,
        BlendMode::Luminosity => Mix::Luminosity,
        BlendMode::PlusDarker | BlendMode::PlusLighter => {
            return Some(PenikoBlendMode::new(
                Mix::Normal,
                if mode == BlendMode::PlusLighter {
                    Compose::Plus
                } else {
                    Compose::SrcOver
                },
            ));
        }
    };
    Some(PenikoBlendMode::new(mix, Compose::SrcOver))
}

pub(super) fn is_wgsl_blend_mode(mode: BlendMode) -> bool {
    matches!(
        mode,
        BlendMode::Hue
            | BlendMode::Saturation
            | BlendMode::Color
            | BlendMode::Luminosity
            | BlendMode::PlusDarker
            | BlendMode::PlusLighter
    )
}

pub(crate) fn to_alpha_color(color: Color) -> AlphaColor<Srgb> {
    let [r, g, b, a] = color.to_rgba8_straight();
    AlphaColor::from_rgba8(r, g, b, a)
}

pub(crate) fn to_kurbo_rect(rect: Rect) -> KurboRect {
    let x0 = f64::from(rect.x);
    let y0 = f64::from(rect.y);
    KurboRect::new(
        x0,
        y0,
        x0 + f64::from(rect.width.max(0.0)),
        y0 + f64::from(rect.height.max(0.0)),
    )
}

pub(crate) fn has_radius(radii: CornerRadii) -> bool {
    radii.top_left > 0.05
        || radii.top_right > 0.05
        || radii.bottom_right > 0.05
        || radii.bottom_left > 0.05
}

pub(crate) fn rounded_path(rect: Rect, radii: CornerRadii) -> BezPath {
    let kr = to_kurbo_rect(rect);
    let max_r = (rect.width.min(rect.height) * 0.5).max(0.0);
    let clamp = |r: f32| f64::from(r.clamp(0.0, max_r));
    RoundedRect::from_rect(
        kr,
        RoundedRectRadii::new(
            clamp(radii.top_left),
            clamp(radii.top_right),
            clamp(radii.bottom_right),
            clamp(radii.bottom_left),
        ),
    )
    .to_path(0.1)
}

pub(crate) fn transform_to_affine(t: Transform2D, rect: Rect) -> Affine {
    let tx = f64::from(t.translate_x + t.translate_x_pct * rect.width);
    let ty = f64::from(t.translate_y + t.translate_y_pct * rect.height);
    let ox = f64::from(rect.x + rect.width * t.origin_x);
    let oy = f64::from(rect.y + rect.height * t.origin_y);
    let skew_x = f64::from(t.skew_x_deg).to_radians().tan();
    let skew_y = f64::from(t.skew_y_deg).to_radians().tan();
    let base = Affine::translate((ox + tx, oy + ty))
        * Affine::rotate(f64::from(t.rotate_deg).to_radians())
        * Affine::skew(skew_x, skew_y)
        * Affine::scale_non_uniform(f64::from(t.scale_x), f64::from(t.scale_y));
    let m3d = if let Some(m) = t.matrix3d {
        Affine::new([
            f64::from(m[0]),
            f64::from(m[1]),
            f64::from(m[4]),
            f64::from(m[5]),
            f64::from(m[12]),
            f64::from(m[13]),
        ])
    } else if t.rotate_x_deg.abs() > 1e-4
        || t.rotate_y_deg.abs() > 1e-4
        || t.translate_z.abs() > 1e-4
    {
        let p = if t.perspective_px > 1.0 {
            f64::from(t.perspective_px)
        } else {
            f64::INFINITY
        };
        let sx = f64::from(t.rotate_y_deg).to_radians().cos();
        let sy = f64::from(t.rotate_x_deg).to_radians().cos();
        let persp_scale = if p.is_finite() {
            (p / (p - f64::from(t.translate_z)).max(1.0)).clamp(0.1, 10.0)
        } else {
            1.0
        };
        Affine::scale_non_uniform(sx * persp_scale, sy * persp_scale)
    } else {
        Affine::IDENTITY
    };
    base * m3d * Affine::translate((-ox, -oy))
}

pub(crate) fn render_settings_with_cache(
    cache: Option<&wgpu::PipelineCache>,
) -> vello_gpu::RenderSettings {
    let mut settings = vello_gpu::RenderSettings::default();
    if let Some(handle) = cache {
        settings = settings.with_pipeline_cache(handle.clone());
    }
    settings
}

pub(super) fn make_offscreen_target(
    device: &wgpu::Device,
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    width: u32,
    height: u32,
) -> crate::error::Result<OffscreenTarget> {
    let (_, padded_bpr, buf_size) = checked_readback_layout(width, height)?;
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("rsswind-offscreen-readback"),
        size: buf_size,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    Ok(OffscreenTarget {
        texture,
        view,
        readback,
        padded_bpr,
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    })
}

pub(crate) fn run_render_pass(
    renderer: &mut vello_gpu::Renderer,
    resources: &mut vello_gpu::Resources,
    scene: &vello_gpu::Scene,
    background: Color,
    view: &wgpu::TextureView,
    bindings: &vello_gpu::TextureBindings,
    encoder: &mut wgpu::CommandEncoder,
) -> crate::error::Result<()> {
    let [r, g, b, a] = background.to_rgba8_straight();
    let clear = AlphaColor::<Srgb>::from_rgba8(r, g, b, a);
    let target = vello_gpu::RenderTarget {
        view,
        depth_view: None,
    };
    let mut options = vello_gpu::RenderOptions::default();
    options.target_init = vello_gpu::TargetInit::Clear(vello_gpu::ClearSettings::Viewport {
        color: clear,
    });
    options.offset = (0, 0);
    renderer
        .render(scene, resources, encoder, target, bindings, options)
        .map_err(|err| crate::error::RsswindError::Gpu {
            message: format!("vello_gpu render failed: {err}"),
        })
}
