//! CSS Color 4 `hwb()`, `lab()`, `lch()` parsers and polar/Lab `color-mix()` interpolation.

use color::{AlphaColor, Hsl, Hwb, Lab, Lch, LinearSrgb};

use crate::ir::Color;

use super::color::{HueInterpolation, gamut_map_oklch, interpolate_hue_deg, parse_color};
use super::color_parse::{
    parse_angle_or_num, parse_percent_or_unit, split_alpha, split_last_top_level_token,
    split_top_level_commas,
};

pub(super) fn parse_hwb(args: &str) -> Option<Color> {
    let (ch, alpha) = split_alpha(args)?;
    if ch.len() != 3 {
        return None;
    }
    let h = parse_angle_or_num(ch[0])?;
    let w = parse_percent_or_unit(ch[1], 100.0)?;
    let b = parse_percent_or_unit(ch[2], 100.0)?;
    let lin = AlphaColor::<Hwb>::new([h, w, b, alpha]).convert::<LinearSrgb>();
    Some(Color::from_linear_srgb(
        lin.components[0].clamp(0.0, 1.0),
        lin.components[1].clamp(0.0, 1.0),
        lin.components[2].clamp(0.0, 1.0),
        alpha,
    ))
}

pub(super) fn parse_lab(args: &str) -> Option<Color> {
    let (ch, alpha) = split_alpha(args)?;
    if ch.len() != 3 {
        return None;
    }
    let l = parse_percent_or_unit(ch[0], 100.0)?.clamp(0.0, 100.0);
    let a = parse_percent_or_unit(ch[1], 125.0)?;
    let b = parse_percent_or_unit(ch[2], 125.0)?;
    let lin = AlphaColor::<Lab>::new([l, a, b, alpha]).convert::<LinearSrgb>();
    Some(gamut_clamp_linear(lin.components[0], lin.components[1], lin.components[2], alpha))
}

pub(super) fn parse_lch(args: &str) -> Option<Color> {
    let (ch, alpha) = split_alpha(args)?;
    if ch.len() != 3 {
        return None;
    }
    let l = parse_percent_or_unit(ch[0], 100.0)?.clamp(0.0, 100.0);
    let c = parse_percent_or_unit(ch[1], 150.0)?.max(0.0);
    let h = parse_angle_or_num(ch[2])?;
    let lin = AlphaColor::<Lch>::new([l, c, h, alpha]).convert::<LinearSrgb>();
    Some(gamut_clamp_linear(lin.components[0], lin.components[1], lin.components[2], alpha))
}

/// Evaluates `color-mix()` for spaces outside `crate::ir::ColorSpace` (`hsl`, `hwb`, `lab`, `lch`).
pub(super) fn parse_extra_color_mix(args: &str, current: Color) -> Option<Color> {
    let parts = split_top_level_commas(args);
    if parts.len() != 3 {
        return None;
    }
    let tokens: Vec<String> = parts[0].split_whitespace().map(str::to_ascii_lowercase).collect();
    if tokens.first().map(String::as_str) != Some("in") {
        return None;
    }
    let space = tokens.get(1).map(String::as_str)?;
    if !matches!(space, "hsl" | "hwb" | "lab" | "lch") {
        return None;
    }
    let hue = match tokens.get(2).map(String::as_str) {
        None | Some("shorter") => HueInterpolation::Shorter,
        Some("longer") => HueInterpolation::Longer,
        Some("increasing") => HueInterpolation::Increasing,
        Some("decreasing") => HueInterpolation::Decreasing,
        Some(_) => return None,
    };
    let (c1, p1) = parse_stop(&parts[1], current)?;
    let (c2, p2) = parse_stop(&parts[2], current)?;
    let (w1, w2) = match (p1, p2) {
        (None, None) => (50.0, 50.0),
        (Some(a), None) => (a, (100.0 - a).max(0.0)),
        (None, Some(b)) => ((100.0 - b).max(0.0), b),
        (Some(a), Some(b)) => (a, b),
    };
    let sum = w1 + w2;
    if sum <= 0.0 {
        return None;
    }
    let t = (w2 / sum).clamp(0.0, 1.0);
    let alpha_mult = if sum < 100.0 {
        sum / 100.0
    } else {
        1.0
    };
    let mut mixed = match space {
        "hsl" => mix_polar_hsl(c1, c2, t, hue),
        "hwb" => mix_polar_hwb(c1, c2, t, hue),
        "lab" => mix_lab(c1, c2, t),
        _ => mix_lch(c1, c2, t, hue),
    };
    mixed.a *= alpha_mult;
    Some(mixed)
}

fn parse_stop(part: &str, current: Color) -> Option<(Color, Option<f32>)> {
    let trimmed = part.trim();
    if let Some((col, pct_str)) = split_last_top_level_token(trimmed)
        && let Some(p) = pct_str.strip_suffix('%')
        && let Ok(pct) = p.parse::<f32>()
    {
        return Some((parse_color(col, current)?, Some(pct)));
    }
    Some((parse_color(trimmed, current)?, None))
}

fn mix_polar_hsl(c1: Color, c2: Color, t: f32, hue: HueInterpolation) -> Color {
    let ca = AlphaColor::<LinearSrgb>::new([c1.r, c1.g, c1.b, c1.a]).convert::<Hsl>();
    let cb = AlphaColor::<LinearSrgb>::new([c2.r, c2.g, c2.b, c2.a]).convert::<Hsl>();
    let alpha = lerp(c1.a, c2.a, t);
    let hue_deg = interpolate_hue_deg(ca.components[0], cb.components[0], t, hue);
    let (sat, light) = premul_pair(
        [ca.components[1], ca.components[2], c1.a],
        [cb.components[1], cb.components[2], c2.a],
        t,
        alpha,
    );
    let lin = AlphaColor::<Hsl>::new([hue_deg, sat, light, alpha]).convert::<LinearSrgb>();
    gamut_clamp_linear(lin.components[0], lin.components[1], lin.components[2], alpha)
}

fn mix_polar_hwb(c1: Color, c2: Color, t: f32, hue: HueInterpolation) -> Color {
    let ca = AlphaColor::<LinearSrgb>::new([c1.r, c1.g, c1.b, c1.a]).convert::<Hwb>();
    let cb = AlphaColor::<LinearSrgb>::new([c2.r, c2.g, c2.b, c2.a]).convert::<Hwb>();
    let alpha = lerp(c1.a, c2.a, t);
    let hue_deg = interpolate_hue_deg(ca.components[0], cb.components[0], t, hue);
    let (white, black) = premul_pair(
        [ca.components[1], ca.components[2], c1.a],
        [cb.components[1], cb.components[2], c2.a],
        t,
        alpha,
    );
    let lin = AlphaColor::<Hwb>::new([hue_deg, white, black, alpha]).convert::<LinearSrgb>();
    gamut_clamp_linear(lin.components[0], lin.components[1], lin.components[2], alpha)
}

fn mix_lab(c1: Color, c2: Color, t: f32) -> Color {
    let ca = AlphaColor::<LinearSrgb>::new([c1.r, c1.g, c1.b, c1.a]).convert::<Lab>();
    let cb = AlphaColor::<LinearSrgb>::new([c2.r, c2.g, c2.b, c2.a]).convert::<Lab>();
    let alpha = lerp(c1.a, c2.a, t);
    if alpha <= 1e-6 {
        return Color::TRANSPARENT;
    }
    let light = lerp(ca.components[0] * c1.a, cb.components[0] * c2.a, t) / alpha;
    let (ach, bch) = premul_pair(
        [ca.components[1], ca.components[2], c1.a],
        [cb.components[1], cb.components[2], c2.a],
        t,
        alpha,
    );
    let lin = AlphaColor::<Lab>::new([light, ach, bch, alpha]).convert::<LinearSrgb>();
    gamut_clamp_linear(lin.components[0], lin.components[1], lin.components[2], alpha)
}

fn mix_lch(c1: Color, c2: Color, t: f32, hue: HueInterpolation) -> Color {
    let ca = AlphaColor::<LinearSrgb>::new([c1.r, c1.g, c1.b, c1.a]).convert::<Lch>();
    let cb = AlphaColor::<LinearSrgb>::new([c2.r, c2.g, c2.b, c2.a]).convert::<Lch>();
    let alpha = lerp(c1.a, c2.a, t);
    let (light, chroma) = premul_pair(
        [ca.components[0], ca.components[1], c1.a],
        [cb.components[0], cb.components[1], c2.a],
        t,
        alpha,
    );
    let hue_deg = interpolate_hue_deg(ca.components[2], cb.components[2], t, hue);
    let lin = AlphaColor::<Lch>::new([light, chroma, hue_deg, alpha]).convert::<LinearSrgb>();
    gamut_clamp_linear(lin.components[0], lin.components[1], lin.components[2], alpha)
}

fn premul_pair(first: [f32; 3], second: [f32; 3], frac: f32, alpha: f32) -> (f32, f32) {
    if alpha <= 1e-6 {
        return (0.0, 0.0);
    }
    (
        lerp(first[0] * first[2], second[0] * second[2], frac) / alpha,
        lerp(first[1] * first[2], second[1] * second[2], frac) / alpha,
    )
}

fn gamut_clamp_linear(r: f32, g: f32, b: f32, alpha: f32) -> Color {
    const EPS: f32 = 1e-4;
    if (-EPS..=1.0 + EPS).contains(&r)
        && (-EPS..=1.0 + EPS).contains(&g)
        && (-EPS..=1.0 + EPS).contains(&b)
    {
        return Color::from_linear_srgb(
            r.clamp(0.0, 1.0),
            g.clamp(0.0, 1.0),
            b.clamp(0.0, 1.0),
            alpha,
        );
    }
    let ok = AlphaColor::<LinearSrgb>::new([r, g, b, alpha]).convert::<color::Oklch>();
    gamut_map_oklch(ok.components[0], ok.components[1], ok.components[2], alpha)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
