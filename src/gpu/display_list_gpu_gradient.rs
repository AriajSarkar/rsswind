//! CSS gradient (`Linear`, `Radial`, `Conic`) conversion to `vello_gpu::peniko::Gradient`.

use vello_gpu::color::{ColorSpaceTag, HueDirection};
use vello_gpu::kurbo::{Affine, Point};
use vello_gpu::peniko::{
    ColorStop, Extend, Gradient, GradientKind, LinearGradientPosition, RadialGradientPosition,
    SweepGradientPosition,
};

use super::display_list_gpu_helpers::to_alpha_color;
use crate::ir::{ColorSpace, Gradient as IrGradient, HueArc, Rect};

fn map_color_space(space: ColorSpace) -> ColorSpaceTag {
    match space {
        ColorSpace::Srgb => ColorSpaceTag::Srgb,
        ColorSpace::LinearSrgb => ColorSpaceTag::LinearSrgb,
        ColorSpace::Oklab => ColorSpaceTag::Oklab,
        ColorSpace::Oklch => ColorSpaceTag::Oklch,
        ColorSpace::DisplayP3 => ColorSpaceTag::DisplayP3,
    }
}

fn map_hue_arc(arc: HueArc) -> HueDirection {
    match arc {
        HueArc::Shorter => HueDirection::Shorter,
        HueArc::Longer => HueDirection::Longer,
        HueArc::Increasing => HueDirection::Increasing,
        HueArc::Decreasing => HueDirection::Decreasing,
    }
}

fn normalize_stops(
    raw_stops: &[crate::ir::GradientStop],
    repeating: bool,
) -> (Vec<ColorStop>, f32, f32, f32) {
    let mut sorted = raw_stops.to_vec();
    sorted.sort_by(|a, b| a.position.total_cmp(&b.position));
    let (min_p, max_p) = match (sorted.first(), sorted.last()) {
        (Some(f), Some(l)) if repeating && l.position - f.position > 1e-4 => {
            (f.position, l.position)
        }
        _ => (0.0, 1.0),
    };
    let span = (max_p - min_p).max(1e-4);
    let stops = sorted
        .iter()
        .map(|s| {
            ColorStop::from((
                ((s.position - min_p) / span).clamp(0.0, 1.0),
                to_alpha_color(s.color),
            ))
        })
        .collect();
    (stops, min_p, max_p, span)
}

pub(super) fn to_peniko_gradient(rect: Rect, grad: &IrGradient) -> (Gradient, Affine) {
    let (raw_stops, space, hue_arc, repeating) = match grad {
        IrGradient::Linear {
            stops,
            space,
            hue_arc,
            repeating,
            ..
        }
        | IrGradient::Radial {
            stops,
            space,
            hue_arc,
            repeating,
            ..
        }
        | IrGradient::Conic {
            stops,
            space,
            hue_arc,
            repeating,
            ..
        } => (stops, *space, *hue_arc, *repeating),
    };
    let (stops, min_p, max_p, span) = normalize_stops(raw_stops, repeating);
    let (kind, paint_xf) = build_gradient_kind(rect, grad, min_p, max_p, span);
    let mut g = Gradient {
        kind,
        extend: if repeating {
            Extend::Repeat
        } else {
            Extend::Pad
        },
        interpolation_cs: map_color_space(space),
        hue_direction: map_hue_arc(hue_arc),
        ..Gradient::default()
    };
    g.stops = stops.as_slice().into();
    (g, paint_xf)
}

fn build_gradient_kind(
    rect: Rect,
    grad: &IrGradient,
    min_p: f32,
    max_p: f32,
    span: f32,
) -> (GradientKind, Affine) {
    match grad {
        IrGradient::Linear {
            angle_deg,
            ..
        } => {
            let rad = f64::from(*angle_deg).to_radians();
            let (dx, dy) = (rad.sin(), -rad.cos());
            let (w, h) = (f64::from(rect.width.max(1.0)), f64::from(rect.height.max(1.0)));
            let total = (w * dx.abs() + h * dy.abs()).max(1.0);
            let (cx, cy) = (f64::from(rect.x) + w * 0.5, f64::from(rect.y) + h * 0.5);
            let (t0, t1) = (f64::from(min_p) - 0.5, f64::from(max_p) - 0.5);
            (
                GradientKind::Linear(LinearGradientPosition {
                    start: Point::new(cx + dx * total * t0, cy + dy * total * t0),
                    end: Point::new(cx + dx * total * t1, cy + dy * total * t1),
                }),
                Affine::IDENTITY,
            )
        }
        IrGradient::Radial {
            center,
            radius,
            radial_circle,
            ..
        } => {
            let cx = f64::from(rect.x + rect.width * center[0]);
            let cy = f64::from(rect.y + rect.height * center[1]);
            let (rx, ry) = if *radial_circle {
                let r = (f64::from(*radius) * f64::from(rect.width.min(rect.height))).max(0.5);
                (r, r)
            } else {
                (
                    (f64::from(*radius) * f64::from(rect.width)).max(0.5),
                    (f64::from(*radius) * f64::from(rect.height)).max(0.5),
                )
            };
            (
                GradientKind::Radial(RadialGradientPosition {
                    start_center: Point::ZERO,
                    start_radius: min_p.max(0.0),
                    end_center: Point::ZERO,
                    end_radius: max_p.max(min_p + 1e-4),
                }),
                Affine::translate((cx, cy)) * Affine::scale_non_uniform(rx, ry),
            )
        }
        IrGradient::Conic {
            from_angle_deg,
            center,
            ..
        } => {
            let center_pt = Point::new(
                f64::from(rect.x + rect.width * center[0]),
                f64::from(rect.y + rect.height * center[1]),
            );
            // `vello_gpu` evaluates sweep `angle` in `[0, 2π)` without wrapping `angle - start_angle`;
            // rotate via `paint_xf` so `start_angle = 0.0` aligns CSS 12 o'clock seamlessly.
            let rot = f64::from(*from_angle_deg - 90.0).to_radians()
                + f64::from(min_p) * std::f64::consts::TAU;
            (
                GradientKind::Sweep(SweepGradientPosition {
                    center: center_pt,
                    start_angle: 0.0,
                    end_angle: span * std::f32::consts::TAU,
                }),
                Affine::rotate_about(rot, center_pt),
            )
        }
    }
}
