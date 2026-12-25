//! Geometry, color, border, gradient, transform, and render-pass helpers for `vello_gpu`.

use vello_gpu::color::{AlphaColor, Srgb};
use vello_gpu::kurbo::{
    Affine, BezPath, Point, Rect as KurboRect, RoundedRect, RoundedRectRadii, Shape, Stroke,
};
use vello_gpu::peniko::{
    ColorStop, Extend, Gradient, GradientKind, LinearGradientPosition, RadialGradientPosition,
    SweepGradientPosition,
};

use super::readback::{OffscreenTarget, checked_readback_layout};
use crate::ir::{
    BorderSide, Borders, Color, CornerRadii, Gradient as IrGradient, LineStyle, Rect, Transform2D,
};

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
    let cx = f64::from(rect.x + rect.width * 0.5);
    let cy = f64::from(rect.y + rect.height * 0.5);
    Affine::translate((cx + tx, cy + ty))
        * Affine::rotate(f64::from(t.rotate_deg).to_radians())
        * Affine::scale_non_uniform(f64::from(t.scale_x), f64::from(t.scale_y))
        * Affine::translate((-cx, -cy))
}

pub(crate) fn draw_borders(
    scene: &mut vello_gpu::Scene,
    rect: Rect,
    radii: CornerRadii,
    borders: Borders,
) {
    let uniform = borders.top.width > 0.0
        && borders.top.style != LineStyle::None
        && (borders.top.width - borders.right.width).abs() < 0.01
        && (borders.top.width - borders.bottom.width).abs() < 0.01
        && (borders.top.width - borders.left.width).abs() < 0.01
        && borders.top.color == borders.right.color
        && borders.top.color == borders.bottom.color
        && borders.top.color == borders.left.color;
    if uniform && borders.top.color.a > 0.0 {
        let w = borders.top.width;
        let inset = Rect {
            x: rect.x + w * 0.5,
            y: rect.y + w * 0.5,
            width: (rect.width - w).max(0.0),
            height: (rect.height - w).max(0.0),
        };
        let path = rounded_path(
            inset,
            CornerRadii {
                top_left: (radii.top_left - w * 0.5).max(0.0),
                top_right: (radii.top_right - w * 0.5).max(0.0),
                bottom_right: (radii.bottom_right - w * 0.5).max(0.0),
                bottom_left: (radii.bottom_left - w * 0.5).max(0.0),
            },
        );
        scene.set_paint(to_alpha_color(borders.top.color));
        scene.set_stroke(Stroke::new(f64::from(w)));
        scene.stroke_path(&path);
        return;
    }
    draw_side(scene, borders.top, rect.x, rect.y, rect.width, borders.top.width);
    draw_side(
        scene,
        borders.bottom,
        rect.x,
        rect.y + rect.height - borders.bottom.width,
        rect.width,
        borders.bottom.width,
    );
    draw_side(scene, borders.left, rect.x, rect.y, borders.left.width, rect.height);
    draw_side(
        scene,
        borders.right,
        rect.x + rect.width - borders.right.width,
        rect.y,
        borders.right.width,
        rect.height,
    );
}

fn draw_side(scene: &mut vello_gpu::Scene, side: BorderSide, x: f32, y: f32, w: f32, h: f32) {
    if side.width <= 0.0
        || side.style == LineStyle::None
        || side.color.a <= 0.0
        || w <= 0.0
        || h <= 0.0
    {
        return;
    }
    scene.set_paint(to_alpha_color(side.color));
    scene.fill_rect(&KurboRect::new(
        f64::from(x),
        f64::from(y),
        f64::from(x + w),
        f64::from(y + h),
    ));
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

pub(super) fn to_peniko_gradient(rect: Rect, grad: &IrGradient) -> Gradient {
    let raw_stops = match grad {
        IrGradient::Linear {
            stops,
            ..
        }
        | IrGradient::Radial {
            stops,
            ..
        }
        | IrGradient::Conic {
            stops,
            ..
        } => stops,
    };
    let stops: Vec<ColorStop> = raw_stops
        .iter()
        .map(|s| ColorStop::from((s.position.clamp(0.0, 1.0), to_alpha_color(s.color))))
        .collect();
    let kind = match grad {
        IrGradient::Linear {
            angle_deg,
            ..
        } => {
            let rad = (f64::from(*angle_deg) - 90.0).to_radians();
            let (dx, dy) = (rad.cos(), rad.sin());
            let cx = f64::from(rect.x + rect.width * 0.5);
            let cy = f64::from(rect.y + rect.height * 0.5);
            let half = 0.5 * (f64::from(rect.width).hypot(f64::from(rect.height))).max(1.0);
            GradientKind::Linear(LinearGradientPosition {
                start: Point::new(cx - dx * half, cy - dy * half),
                end: Point::new(cx + dx * half, cy + dy * half),
            })
        }
        IrGradient::Radial {
            center,
            radius,
            ..
        } => {
            let cx = f64::from(rect.x + rect.width * center[0]);
            let cy = f64::from(rect.y + rect.height * center[1]);
            GradientKind::Radial(RadialGradientPosition {
                start_center: Point::new(cx, cy),
                start_radius: 0.0,
                end_center: Point::new(cx, cy),
                end_radius: (radius * rect.width.max(rect.height)).max(0.5),
            })
        }
        IrGradient::Conic {
            from_angle_deg,
            center,
            ..
        } => {
            let start = from_angle_deg.to_radians();
            GradientKind::Sweep(SweepGradientPosition {
                center: Point::new(
                    f64::from(rect.x + rect.width * center[0]),
                    f64::from(rect.y + rect.height * center[1]),
                ),
                start_angle: start,
                end_angle: start + std::f32::consts::TAU,
            })
        }
    };
    let mut g = Gradient {
        kind,
        extend: Extend::Pad,
        ..Gradient::default()
    };
    g.stops = stops.as_slice().into();
    g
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
