//! CSS Color 4 gamut mapping, color-space interpolation, and `color-mix()` dispatch.

use std::collections::BTreeMap;

use color::{AlphaColor, DisplayP3, LinearSrgb, Oklab, Oklch, Srgb};

use crate::ir::{Color, ColorSpace};

use super::color_mix_extra::{parse_extra_color_mix, parse_hwb, parse_lab, parse_lch};
use super::color_parse::{
    named_color, parse_color_fn, parse_color_mix, parse_hex, parse_hsl, parse_oklab, parse_oklch,
    parse_rgb, split_fn_call,
};
use super::palette::resolve_vars_cow;

/// Hue interpolation method for polar color spaces (`oklch`, `hsl`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum HueInterpolation {
    #[default]
    Shorter,
    Longer,
    Increasing,
    Decreasing,
}

/// Parses a CSS color value with CSS custom property resolution (fast path for `--color-*`).
#[must_use]
pub fn parse_color_with_vars(
    input: &str,
    current_color: Color,
    vars: &BTreeMap<String, String>,
) -> Option<Color> {
    let trimmed = input.trim();
    if let Some(inner) = trimmed.strip_prefix("var(").and_then(|s| s.strip_suffix(')'))
        && !inner.contains(',')
        && !inner.contains('(')
    {
        let key = inner.trim();
        if let Some(val) = vars.get(key) {
            if let Some(direct) = super::palette::palette_color_by_var(key)
                && val.starts_with("oklch(")
            {
                return Some(direct);
            }
            return parse_color(&resolve_vars_cow(val, vars), current_color);
        }
        return super::palette::palette_color_by_var(key);
    }
    parse_color(&resolve_vars_cow(trimmed, vars), current_color)
}

/// Parses a CSS color string into linear-light sRGB [`Color`].
#[must_use]
pub fn parse_color(input: &str, current_color: Color) -> Option<Color> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower == "transparent" {
        return Some(Color::TRANSPARENT);
    }
    if lower == "currentcolor" {
        return Some(current_color);
    }
    if let Some(hex) = lower.strip_prefix('#') {
        return parse_hex(hex);
    }
    if let Some((name, args)) = split_fn_call(trimmed) {
        let lower_fn = name.to_ascii_lowercase();
        let is_rel = args.len() >= 5 && args[..5].eq_ignore_ascii_case("from ");
        return match lower_fn.as_str() {
            "rgb" | "rgba" | "hsl" | "hsla" | "oklab" | "oklch" if is_rel => {
                super::color_relative::parse_relative_color(
                    &lower_fn,
                    args,
                    current_color,
                    &BTreeMap::new(),
                    false,
                )
            }
            "rgb" | "rgba" => parse_rgb(args),
            "hsl" | "hsla" => parse_hsl(args),
            "hwb" => parse_hwb(args),
            "lab" => parse_lab(args),
            "lch" => parse_lch(args),
            "oklab" => parse_oklab(args),
            "oklch" => parse_oklch(args),
            "color" => parse_color_fn(args),
            "color-mix" => parse_color_mix(args, current_color)
                .or_else(|| parse_extra_color_mix(args, current_color)),
            "light-dark" => super::color_relative::parse_light_dark(args, current_color, false),
            _ => None,
        };
    }
    named_color(&lower)
}

/// Interpolates two colors in `space` at fraction `t` (0..=1) with hue-arc handling.
#[must_use]
pub fn mix_colors(c1: Color, c2: Color, t: f32, space: ColorSpace, hue: HueInterpolation) -> Color {
    let t = t.clamp(0.0, 1.0);
    match space {
        ColorSpace::LinearSrgb => {
            let a = lerp_premul([c1.r, c1.g, c1.b], c1.a, [c2.r, c2.g, c2.b], c2.a, t);
            Color::from_linear_srgb(a[0], a[1], a[2], a[3])
        }
        ColorSpace::Srgb => {
            let s1 = AlphaColor::<LinearSrgb>::new([c1.r, c1.g, c1.b, c1.a]).convert::<Srgb>();
            let s2 = AlphaColor::<LinearSrgb>::new([c2.r, c2.g, c2.b, c2.a]).convert::<Srgb>();
            let a = lerp_premul(
                [s1.components[0], s1.components[1], s1.components[2]],
                c1.a,
                [s2.components[0], s2.components[1], s2.components[2]],
                c2.a,
                t,
            );
            Color::from_srgb(a[0], a[1], a[2], a[3])
        }
        ColorSpace::DisplayP3 => {
            let p1 = AlphaColor::<LinearSrgb>::new([c1.r, c1.g, c1.b, c1.a]).convert::<DisplayP3>();
            let p2 = AlphaColor::<LinearSrgb>::new([c2.r, c2.g, c2.b, c2.a]).convert::<DisplayP3>();
            let a = lerp_premul(
                [p1.components[0], p1.components[1], p1.components[2]],
                c1.a,
                [p2.components[0], p2.components[1], p2.components[2]],
                c2.a,
                t,
            );
            gamut_map_display_p3(a[0], a[1], a[2], a[3])
        }
        ColorSpace::Oklab => {
            let o1 = AlphaColor::<LinearSrgb>::new([c1.r, c1.g, c1.b, c1.a]).convert::<Oklab>();
            let o2 = AlphaColor::<LinearSrgb>::new([c2.r, c2.g, c2.b, c2.a]).convert::<Oklab>();
            let a = lerp_premul(
                [o1.components[0], o1.components[1], o1.components[2]],
                c1.a,
                [o2.components[0], o2.components[1], o2.components[2]],
                c2.a,
                t,
            );
            gamut_map_oklab(a[0], a[1], a[2], a[3])
        }
        ColorSpace::Oklch => {
            let o1 = AlphaColor::<LinearSrgb>::new([c1.r, c1.g, c1.b, c1.a]).convert::<Oklch>();
            let o2 = AlphaColor::<LinearSrgb>::new([c2.r, c2.g, c2.b, c2.a]).convert::<Oklch>();
            let (l1, ch1, h1) = (o1.components[0], o1.components[1], o1.components[2]);
            let (l2, ch2, h2) = (o2.components[0], o2.components[1], o2.components[2]);
            let alpha = lerp(c1.a, c2.a, t);
            let (l, ch) = if alpha <= 1e-6 {
                (0.0, 0.0)
            } else {
                (lerp(l1 * c1.a, l2 * c2.a, t) / alpha, lerp(ch1 * c1.a, ch2 * c2.a, t) / alpha)
            };
            let h = if ch1 < 1e-4 {
                h2
            } else if ch2 < 1e-4 {
                h1
            } else {
                interpolate_hue_deg(h1, h2, t, hue)
            };
            gamut_map_oklch(l, ch, h, alpha)
        }
    }
}

/// Interpolates hue angle in degrees following CSS Color 4 hue-arc rules.
#[must_use]
pub fn interpolate_hue_deg(h1: f32, h2: f32, t: f32, method: HueInterpolation) -> f32 {
    let a = h1.rem_euclid(360.0);
    let b = h2.rem_euclid(360.0);
    let mut diff = b - a;
    match method {
        HueInterpolation::Shorter if diff > 180.0 => diff -= 360.0,
        HueInterpolation::Shorter if diff < -180.0 => diff += 360.0,
        HueInterpolation::Longer if diff > 0.0 && diff < 180.0 => diff -= 360.0,
        HueInterpolation::Longer if diff > -180.0 && diff <= 0.0 => diff += 360.0,
        HueInterpolation::Increasing if diff < 0.0 => diff += 360.0,
        HueInterpolation::Decreasing if diff > 0.0 => diff -= 360.0,
        _ => {}
    }
    (a + diff * t).rem_euclid(360.0)
}

/// Gamut-maps an `oklch` color into linear sRGB using chroma bisection.
#[must_use]
pub fn gamut_map_oklch(l: f32, c: f32, h: f32, alpha: f32) -> Color {
    let l = l.clamp(0.0, 1.0);
    let a = alpha.clamp(0.0, 1.0);
    let direct = Color::from_oklch(l, c.max(0.0), h, a);
    if in_unit_gamut(direct.r, direct.g, direct.b) {
        return direct;
    }
    let (mut lo, mut hi) = (0.0_f32, c.max(0.0));
    let mut best = Color::from_oklch(l, 0.0, h, a);
    for _ in 0..16 {
        let mid = f32::midpoint(lo, hi);
        let cand = Color::from_oklch(l, mid, h, a);
        if in_unit_gamut(cand.r, cand.g, cand.b) {
            best = cand;
            lo = mid;
        } else {
            hi = mid;
        }
    }
    Color::from_linear_srgb(
        best.r.clamp(0.0, 1.0),
        best.g.clamp(0.0, 1.0),
        best.b.clamp(0.0, 1.0),
        a,
    )
}

pub(super) fn gamut_map_oklab(l: f32, a: f32, b: f32, alpha: f32) -> Color {
    let direct = Color::from_oklab(l, a, b, alpha.clamp(0.0, 1.0));
    if in_unit_gamut(direct.r, direct.g, direct.b) {
        return direct;
    }
    let ok = AlphaColor::<Oklab>::new([l, a, b, alpha]).convert::<Oklch>();
    gamut_map_oklch(ok.components[0], ok.components[1], ok.components[2], alpha)
}

pub(super) fn gamut_map_display_p3(r: f32, g: f32, b: f32, alpha: f32) -> Color {
    let p3 = Color::from_display_p3(
        r.clamp(0.0, 1.0),
        g.clamp(0.0, 1.0),
        b.clamp(0.0, 1.0),
        alpha.clamp(0.0, 1.0),
    );
    if in_unit_gamut(p3.r, p3.g, p3.b) {
        return p3;
    }
    let ok = AlphaColor::<LinearSrgb>::new([p3.r, p3.g, p3.b, p3.a]).convert::<Oklch>();
    gamut_map_oklch(ok.components[0], ok.components[1], ok.components[2], p3.a)
}

fn in_unit_gamut(r: f32, g: f32, b: f32) -> bool {
    const EPS: f32 = 1e-4;
    (-EPS..=1.0 + EPS).contains(&r)
        && (-EPS..=1.0 + EPS).contains(&g)
        && (-EPS..=1.0 + EPS).contains(&b)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn lerp_premul(c1: [f32; 3], a1: f32, c2: [f32; 3], a2: f32, t: f32) -> [f32; 4] {
    let a = lerp(a1, a2, t);
    if a <= 1e-6 {
        return [0.0, 0.0, 0.0, 0.0];
    }
    [
        lerp(c1[0] * a1, c2[0] * a2, t) / a,
        lerp(c1[1] * a1, c2[1] * a2, t) / a,
        lerp(c1[2] * a1, c2[2] * a2, t) / a,
        a,
    ]
}
