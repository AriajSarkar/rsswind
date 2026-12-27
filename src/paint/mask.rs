//! CSS `mask-{size,position,repeat,origin,clip,composite}` geometry and evaluation helpers.

use crate::ir::{BgRepeat, BgSize, MaskComposite, MaskMode, MaskSpec, Rect};

use super::border::rounded_rect_coverage;
use super::color_math::HueArc;
use super::gradient::sample_gradient_in_rect;

/// Mask placement, tiling, and compositing parameters shared by CPU and GPU renderers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MaskGeometry {
    pub size: BgSize,
    pub position: [f32; 2],
    pub repeat: BgRepeat,
    pub composite: MaskComposite,
}

impl Default for MaskGeometry {
    fn default() -> Self {
        Self {
            size: BgSize::Auto,
            position: [0.0, 0.0],
            repeat: BgRepeat::Repeat,
            composite: MaskComposite::Add,
        }
    }
}

/// Resolves tile `(width, height)` for `BgSize` inside a container with optional intrinsic image
/// dimensions.
#[must_use]
pub fn resolve_bg_tile_size(
    size: BgSize,
    container_w: f32,
    container_h: f32,
    intrinsic: Option<(f32, f32)>,
) -> (f32, f32) {
    let cw = container_w.max(1e-4);
    let ch = container_h.max(1e-4);
    match size {
        BgSize::Auto => intrinsic.unwrap_or((cw, ch)),
        BgSize::Cover => {
            if let Some((iw, ih)) = intrinsic
                && iw > 0.0
                && ih > 0.0
            {
                let ratio = (cw / iw).max(ch / ih);
                (iw * ratio, ih * ratio)
            } else {
                (cw, ch)
            }
        }
        BgSize::Contain => {
            if let Some((iw, ih)) = intrinsic
                && iw > 0.0
                && ih > 0.0
            {
                let ratio = (cw / iw).min(ch / ih);
                (iw * ratio, ih * ratio)
            } else {
                (cw, ch)
            }
        }
        BgSize::Px(w, h) => resolve_explicit_size(w, h, cw, ch, intrinsic),
        BgSize::Pct(w, h) => {
            resolve_explicit_size(w.map(|p| p * cw), h.map(|p| p * ch), cw, ch, intrinsic)
        }
    }
}

fn resolve_explicit_size(
    w: Option<f32>,
    h: Option<f32>,
    cw: f32,
    ch: f32,
    intrinsic: Option<(f32, f32)>,
) -> (f32, f32) {
    let aspect = intrinsic.filter(|&(iw, ih)| iw > 0.0 && ih > 0.0).map(|(iw, ih)| iw / ih);
    match (w, h) {
        (Some(tw), Some(th)) => (tw.max(1e-4), th.max(1e-4)),
        (Some(tw), None) => (tw.max(1e-4), aspect.map_or(ch, |r| tw / r).max(1e-4)),
        (None, Some(th)) => (aspect.map_or(cw, |r| th * r).max(1e-4), th.max(1e-4)),
        (None, None) => intrinsic.unwrap_or((cw, ch)),
    }
}

/// Maps coordinate `coord` inside `[origin, origin + container]` to normalized tile UV `0..=1`,
/// returning `None` when outside a non-repeating tile or inside a `space` gap.
#[must_use]
pub fn sample_repeat_axis(
    coord: f32,
    origin: f32,
    container: f32,
    pos_frac: f32,
    tile: f32,
    repeat: BgRepeat,
    is_x: bool,
) -> Option<f32> {
    let t = tile.max(1e-4);
    let offset = (container - t) * pos_frac.clamp(0.0, 1.0);
    let axis_repeats = match repeat {
        BgRepeat::Repeat | BgRepeat::Space | BgRepeat::Round => true,
        BgRepeat::NoRepeat => false,
        BgRepeat::RepeatX => is_x,
        BgRepeat::RepeatY => !is_x,
    };
    let local = coord - origin;
    if !axis_repeats {
        let u = (local - offset) / t;
        return (0.0..=1.0).contains(&u).then_some(u);
    }
    match repeat {
        BgRepeat::Round => {
            let count = (container / t).round().max(1.0);
            let adj_t = container / count;
            Some(((local - offset) / adj_t).rem_euclid(1.0))
        }
        BgRepeat::Space => {
            let count = (container / t).floor().max(1.0);
            if count <= 1.0 {
                let u = (local - offset) / t;
                return (0.0..=1.0).contains(&u).then_some(u);
            }
            let gap = ((container - count * t) / (count - 1.0)).max(0.0);
            let stride = t + gap;
            let slot = local.rem_euclid(stride);
            (slot <= t).then_some((slot / t).clamp(0.0, 1.0))
        }
        _ => Some(((local - offset) / t).rem_euclid(1.0)),
    }
}

/// Evaluates mask attenuation (`0.0..=1.0`) honoring `mask_mode` and [`MaskGeometry`].
#[must_use]
pub fn evaluate_mask_factor_ex(
    mask: &MaskSpec,
    mode: MaskMode,
    rect: Rect,
    geom: MaskGeometry,
    px: f32,
    py: f32,
) -> f32 {
    if matches!(mask, MaskSpec::None) {
        return 1.0;
    }
    let (tw, th) = resolve_bg_tile_size(geom.size, rect.width, rect.height, None);
    let Some(u) =
        sample_repeat_axis(px, rect.x, rect.width, geom.position[0], tw, geom.repeat, true)
    else {
        return 0.0;
    };
    let Some(v) =
        sample_repeat_axis(py, rect.y, rect.height, geom.position[1], th, geom.repeat, false)
    else {
        return 0.0;
    };
    let raw = match mask {
        MaskSpec::None => 1.0,
        MaskSpec::LinearGradient(g) | MaskSpec::RadialGradient(g) | MaskSpec::ConicGradient(g) => {
            let sample = sample_gradient_in_rect(g, u, v, tw, th, HueArc::Shorter);
            let a = sample.a.clamp(0.0, 1.0);
            match mode {
                MaskMode::Alpha => a,
                MaskMode::Luminance => {
                    let lum = 0.212_6 * sample.r.clamp(0.0, 1.0)
                        + 0.715_2 * sample.g.clamp(0.0, 1.0)
                        + 0.072_2 * sample.b.clamp(0.0, 1.0);
                    (lum * a).clamp(0.0, 1.0)
                }
            }
        }
        MaskSpec::RoundedRect(radii) => rounded_rect_coverage(
            rect.x + u * tw,
            rect.y + v * th,
            Rect {
                x: rect.x,
                y: rect.y,
                width: tw,
                height: th,
            },
            *radii,
        ),
    };
    match geom.composite {
        MaskComposite::Add | MaskComposite::Intersect => raw,
        MaskComposite::Subtract | MaskComposite::Exclude => {
            apply_mask_composite(1.0, raw, geom.composite)
        }
    }
}

/// Combines base alpha `dst` and mask alpha `src` per CSS `mask-composite`.
#[must_use]
pub fn apply_mask_composite(dst: f32, src: f32, op: MaskComposite) -> f32 {
    let d = dst.clamp(0.0, 1.0);
    let s = src.clamp(0.0, 1.0);
    match op {
        MaskComposite::Add => (s + d * (1.0 - s)).min(1.0),
        MaskComposite::Subtract => (d * (1.0 - s)).max(0.0),
        MaskComposite::Intersect => (d * s).clamp(0.0, 1.0),
        MaskComposite::Exclude => (s * (1.0 - d) + d * (1.0 - s)).clamp(0.0, 1.0),
    }
}
