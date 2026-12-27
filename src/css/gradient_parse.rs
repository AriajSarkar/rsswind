//! Gradient and alpha-mask parsers (`linear-gradient`, `radial-gradient`, `conic-gradient`).

use std::collections::BTreeMap;

use crate::ir::{Color, ColorSpace, Gradient, GradientStop, HueArc, MaskSpec};

use super::color::{HueInterpolation, parse_color_with_vars};
use super::color_parse::{parse_mix_space, split_fn_call, split_top_level_commas};
use super::effects_parse::split_top_level_ws;
use super::units::parse_angle_deg;

/// Parses a CSS `linear-gradient`, `radial-gradient`, `conic-gradient`, or `repeating-*` variant.
#[must_use]
pub fn parse_gradient(
    input: &str,
    current: Color,
    vars: &BTreeMap<String, String>,
) -> Option<Gradient> {
    let (name, args) = split_fn_call(input)?;
    let parts = split_top_level_commas(args);
    if parts.is_empty() {
        return None;
    }
    let lower = name.to_ascii_lowercase();
    let (base, repeating) = lower
        .strip_prefix("repeating-")
        .map_or((lower.as_str(), false), |stripped| (stripped, true));
    match base {
        "linear-gradient" => parse_linear(&parts, current, vars, repeating),
        "radial-gradient" => parse_radial(&parts, current, vars, repeating),
        "conic-gradient" => parse_conic(&parts, current, vars, repeating),
        _ => None,
    }
}

/// Parses CSS `mask-image` / `mask` gradients (Tailwind v4.1 `mask-*`).
#[must_use]
pub fn parse_mask(
    input: &str,
    current: Color,
    vars: &BTreeMap<String, String>,
) -> Option<MaskSpec> {
    if input.trim().eq_ignore_ascii_case("none") {
        return Some(MaskSpec::None);
    }
    let grad = parse_gradient(input, current, vars)?;
    Some(match grad {
        Gradient::Linear {
            ..
        } => MaskSpec::LinearGradient(grad),
        Gradient::Radial {
            ..
        } => MaskSpec::RadialGradient(grad),
        Gradient::Conic {
            ..
        } => MaskSpec::ConicGradient(grad),
    })
}

fn parse_linear(
    parts: &[String],
    current: Color,
    vars: &BTreeMap<String, String>,
    repeating: bool,
) -> Option<Gradient> {
    let (mut angle_deg, mut space, mut hue_arc, mut idx) =
        (180.0_f32, ColorSpace::Srgb, HueArc::Shorter, 0_usize);
    if let Some(first) = parts.first() {
        let (dir_part, sp) = extract_space(first);
        let lower = dir_part.trim().to_ascii_lowercase();
        let angle = match lower.as_str() {
            "to top" => Some(0.0),
            "to right" => Some(90.0),
            "to bottom" => Some(180.0),
            "to left" => Some(270.0),
            "to top right" | "to right top" => Some(45.0),
            "to bottom right" | "to right bottom" => Some(135.0),
            "to bottom left" | "to left bottom" => Some(225.0),
            "to top left" | "to left top" => Some(315.0),
            _ => parse_angle_deg(dir_part),
        };
        if angle.is_some() || sp.is_some() {
            if let Some(v) = angle {
                angle_deg = v;
            }
            if let Some((s, h)) = sp {
                space = s;
                hue_arc = h;
            }
            idx = 1;
        }
    }
    Some(Gradient::Linear {
        angle_deg,
        space,
        hue_arc,
        repeating,
        stops: parse_stops(&parts[idx..], current, vars)?,
    })
}

fn parse_radial(
    parts: &[String],
    current: Color,
    vars: &BTreeMap<String, String>,
    repeating: bool,
) -> Option<Gradient> {
    let (mut center, mut radius, mut radial_circle, mut space, mut hue_arc, mut idx) =
        ([0.5_f32; 2], 0.5_f32, false, ColorSpace::Srgb, HueArc::Shorter, 0);
    if let Some(first) = parts.first() {
        let (head, sp) = extract_space(first);
        let lower = head.trim().to_ascii_lowercase();
        if sp.is_some()
            || lower.contains("circle")
            || lower.contains("ellipse")
            || lower.contains("at ")
        {
            if let Some((s, h)) = sp {
                space = s;
                hue_arc = h;
            }
            if lower.contains("circle") {
                radial_circle = true;
            }
            if let Some((_, pos)) = lower.split_once("at ") {
                center = parse_center_pair(pos);
            }
            if lower.contains("farthest-corner") {
                radius = std::f32::consts::FRAC_1_SQRT_2;
            }
            idx = 1;
        }
    }
    Some(Gradient::Radial {
        center,
        radius,
        radial_circle,
        space,
        hue_arc,
        repeating,
        stops: parse_stops(&parts[idx..], current, vars)?,
    })
}

fn parse_conic(
    parts: &[String],
    current: Color,
    vars: &BTreeMap<String, String>,
    repeating: bool,
) -> Option<Gradient> {
    let (mut from_angle_deg, mut center, mut space, mut hue_arc, mut idx) =
        (0.0_f32, [0.5_f32; 2], ColorSpace::Srgb, HueArc::Shorter, 0);
    if let Some(first) = parts.first() {
        let (head, sp) = extract_space(first);
        let lower = head.trim().to_ascii_lowercase();
        if sp.is_some() || lower.starts_with("from ") || lower.contains("at ") {
            if let Some((s, h)) = sp {
                space = s;
                hue_arc = h;
            }
            let (before_at, at_part) = match lower.split_once("at ") {
                Some((a, b)) => (a.trim(), Some(b.trim())),
                None => (lower.as_str(), None),
            };
            if let Some(a_str) = before_at.strip_prefix("from ")
                && let Some(a) = parse_angle_deg(a_str)
            {
                from_angle_deg = a;
            }
            if let Some(pos) = at_part {
                center = parse_center_pair(pos);
            }
            idx = 1;
        }
    }
    Some(Gradient::Conic {
        from_angle_deg,
        center,
        space,
        hue_arc,
        repeating,
        stops: parse_stops(&parts[idx..], current, vars)?,
    })
}

fn extract_space(prelude: &str) -> (&str, Option<(ColorSpace, HueArc)>) {
    let lower = prelude.to_ascii_lowercase();
    if let Some(pos) = lower.find("in ")
        && let Some((space, hue)) = parse_mix_space(prelude[pos..].trim())
    {
        let arc = match hue {
            HueInterpolation::Shorter => HueArc::Shorter,
            HueInterpolation::Longer => HueArc::Longer,
            HueInterpolation::Increasing => HueArc::Increasing,
            HueInterpolation::Decreasing => HueArc::Decreasing,
        };
        return (prelude[..pos].trim(), Some((space, arc)));
    }
    (prelude.trim(), None)
}

fn parse_center_pair(pos: &str) -> [f32; 2] {
    let mut xy = [0.5_f32; 2];
    let toks: Vec<&str> = pos.split_whitespace().collect();
    for (dst, tok) in xy.iter_mut().zip(toks.iter()) {
        *dst = match *tok {
            "left" | "top" => 0.0,
            "right" | "bottom" => 1.0,
            "center" => 0.5,
            other => other
                .strip_suffix('%')
                .and_then(|s| s.parse::<f32>().ok())
                .map_or(0.5, |p| (p / 100.0).clamp(0.0, 1.0)),
        };
    }
    xy
}

fn parse_stops(
    raw: &[String],
    current: Color,
    vars: &BTreeMap<String, String>,
) -> Option<Vec<GradientStop>> {
    if raw.len() < 2 {
        return None;
    }
    let last = f32::from(u16::try_from(raw.len().saturating_sub(1)).ok()?);
    let mut out = Vec::with_capacity(raw.len());
    for (idx, item) in raw.iter().enumerate() {
        let toks = split_top_level_ws(item);
        let color = parse_color_with_vars(toks.first()?, current, vars)?;
        let idx_f = f32::from(u16::try_from(idx).ok()?);
        let position = toks
            .get(1)
            .and_then(|p| {
                p.strip_suffix('%')
                    .and_then(|s| s.parse::<f32>().ok())
                    .map(|v| (v / 100.0).clamp(0.0, 1.0))
                    .or_else(|| parse_angle_deg(p).map(|a| (a / 360.0).clamp(0.0, 1.0)))
            })
            .unwrap_or(idx_f / last);
        out.push(GradientStop {
            color,
            position,
        });
    }
    Some(out)
}
