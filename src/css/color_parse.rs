//! Parsing helpers for hex, `rgb()`, `hsl()`, `oklab()`, `oklch()`, `color()`, and `color-mix()`.

use crate::ir::{Color, ColorSpace};

use super::color::{
    HueInterpolation, gamut_map_display_p3, gamut_map_oklab, gamut_map_oklch, mix_colors,
};

pub(super) fn parse_hex(hex: &str) -> Option<Color> {
    let bytes = hex.as_bytes();
    let digit = |idx: usize| -> Option<u8> {
        match *bytes.get(idx)? {
            ch @ b'0'..=b'9' => Some(ch - b'0'),
            ch @ b'a'..=b'f' => Some(ch - b'a' + 10),
            _ => None,
        }
    };
    let pair = |idx: usize| Some(digit(idx)? * 16 + digit(idx + 1)?);
    let (r, g, b, a) = match bytes.len() {
        3 => (digit(0)? * 17, digit(1)? * 17, digit(2)? * 17, 255),
        4 => (digit(0)? * 17, digit(1)? * 17, digit(2)? * 17, digit(3)? * 17),
        6 => (pair(0)?, pair(2)?, pair(4)?, 255),
        8 => (pair(0)?, pair(2)?, pair(4)?, pair(6)?),
        _ => return None,
    };
    Some(Color::from_srgb_u8(r, g, b, a))
}

pub(super) fn parse_rgb(args: &str) -> Option<Color> {
    let (ch, alpha) = split_alpha(args)?;
    if ch.len() != 3 {
        return None;
    }
    let val = |s: &str| -> Option<f32> {
        if let Some(p) = s.strip_suffix('%') {
            Some((p.trim().parse::<f32>().ok()? / 100.0).clamp(0.0, 1.0))
        } else {
            Some((s.trim().parse::<f32>().ok()? / 255.0).clamp(0.0, 1.0))
        }
    };
    Some(Color::from_srgb(val(ch[0])?, val(ch[1])?, val(ch[2])?, alpha))
}

pub(super) fn parse_hsl(args: &str) -> Option<Color> {
    let (ch, alpha) = split_alpha(args)?;
    if ch.len() != 3 {
        return None;
    }
    let hue = parse_hue_deg(ch[0])?;
    let sat = parse_percent_or_unit(ch[1], 1.0)?.clamp(0.0, 1.0);
    let light = parse_percent_or_unit(ch[2], 1.0)?.clamp(0.0, 1.0);
    let chroma = (1.0 - (2.0 * light - 1.0).abs()) * sat;
    let sector = (hue.rem_euclid(360.0) / 60.0).floor();
    let x_comp = chroma * (1.0 - ((hue.rem_euclid(360.0) / 60.0).rem_euclid(2.0) - 1.0).abs());
    let (r1, g1, b1) = if sector < 1.0 {
        (chroma, x_comp, 0.0)
    } else if sector < 2.0 {
        (x_comp, chroma, 0.0)
    } else if sector < 3.0 {
        (0.0, chroma, x_comp)
    } else if sector < 4.0 {
        (0.0, x_comp, chroma)
    } else if sector < 5.0 {
        (x_comp, 0.0, chroma)
    } else {
        (chroma, 0.0, x_comp)
    };
    let offset = light - chroma * 0.5;
    Some(Color::from_srgb(r1 + offset, g1 + offset, b1 + offset, alpha))
}

pub(super) fn parse_oklab(args: &str) -> Option<Color> {
    let (ch, alpha) = split_alpha(args)?;
    if ch.len() != 3 {
        return None;
    }
    let l = parse_percent_or_unit(ch[0], 1.0)?;
    let a = parse_percent_or_unit(ch[1], 0.4)?;
    let b = parse_percent_or_unit(ch[2], 0.4)?;
    Some(gamut_map_oklab(l, a, b, alpha))
}

pub(super) fn parse_oklch(args: &str) -> Option<Color> {
    let (ch, alpha) = split_alpha(args)?;
    if ch.len() != 3 {
        return None;
    }
    let l = parse_percent_or_unit(ch[0], 1.0)?;
    let c = parse_percent_or_unit(ch[1], 0.4)?;
    let h = parse_hue_deg(ch[2])?;
    Some(gamut_map_oklch(l, c, h, alpha))
}

pub(super) fn parse_color_fn(args: &str) -> Option<Color> {
    let (ch, alpha) = split_alpha(args)?;
    if ch.len() != 4 {
        return None;
    }
    let r = parse_percent_or_unit(ch[1], 1.0)?;
    let g = parse_percent_or_unit(ch[2], 1.0)?;
    let b = parse_percent_or_unit(ch[3], 1.0)?;
    match ch[0].to_ascii_lowercase().as_str() {
        "display-p3" => Some(gamut_map_display_p3(r, g, b, alpha)),
        "srgb" => Some(Color::from_srgb(r, g, b, alpha)),
        "srgb-linear" => Some(Color::from_linear_srgb(r, g, b, alpha)),
        _ => None,
    }
}

pub(super) fn parse_color_mix(args: &str, current: Color) -> Option<Color> {
    let parts = split_top_level_commas(args);
    if parts.len() != 3 {
        return None;
    }
    let (space, hue) = parse_mix_space(&parts[0])?;
    let (c1, p1) = parse_mix_stop(&parts[1], current)?;
    let (c2, p2) = parse_mix_stop(&parts[2], current)?;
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
    let alpha_mult = if sum < 100.0 {
        sum / 100.0
    } else {
        1.0
    };
    let mut mixed = mix_colors(c1, c2, w2 / sum, space, hue);
    mixed.a *= alpha_mult;
    Some(mixed)
}

pub(crate) fn parse_mix_space(spec: &str) -> Option<(ColorSpace, HueInterpolation)> {
    let tokens: Vec<String> = spec.split_whitespace().map(str::to_ascii_lowercase).collect();
    if tokens.first().map(String::as_str) != Some("in") {
        return None;
    }
    let space = match tokens.get(1).map(String::as_str)? {
        "srgb" => ColorSpace::Srgb,
        "srgb-linear" => ColorSpace::LinearSrgb,
        "oklab" => ColorSpace::Oklab,
        "oklch" => ColorSpace::Oklch,
        "display-p3" => ColorSpace::DisplayP3,
        _ => return None,
    };
    let hue = match tokens.get(2).map(String::as_str) {
        None | Some("shorter") => HueInterpolation::Shorter,
        Some("longer") => HueInterpolation::Longer,
        Some("increasing") => HueInterpolation::Increasing,
        Some("decreasing") => HueInterpolation::Decreasing,
        Some(_) => return None,
    };
    Some((space, hue))
}

fn parse_mix_stop(part: &str, current: Color) -> Option<(Color, Option<f32>)> {
    let trimmed = part.trim();
    if let Some((col, pct_str)) = split_last_top_level_token(trimmed)
        && let Some(p) = pct_str.strip_suffix('%')
        && let Ok(pct) = p.parse::<f32>()
    {
        return Some((super::color::parse_color(col, current)?, Some(pct)));
    }
    Some((super::color::parse_color(trimmed, current)?, None))
}

fn split_alpha(args: &str) -> Option<(Vec<&str>, f32)> {
    if let Some((left, right)) = args.split_once('/') {
        let ch: Vec<&str> = left
            .split(|c: char| c.is_ascii_whitespace() || c == ',')
            .filter(|s| !s.is_empty())
            .collect();
        return Some((ch, parse_percent_or_unit(right.trim(), 1.0)?.clamp(0.0, 1.0)));
    }
    let parts: Vec<&str> = args
        .split(|c: char| c.is_ascii_whitespace() || c == ',')
        .filter(|s| !s.is_empty())
        .collect();
    if parts.len() == 4 && !matches!(parts[0], "display-p3" | "srgb" | "srgb-linear") {
        let alpha = parse_percent_or_unit(parts[3], 1.0)?.clamp(0.0, 1.0);
        return Some((parts[..3].to_vec(), alpha));
    }
    Some((parts, 1.0))
}

fn parse_percent_or_unit(token: &str, scale: f32) -> Option<f32> {
    let t = token.trim();
    if let Some(p) = t.strip_suffix('%') {
        Some((p.trim().parse::<f32>().ok()? / 100.0) * scale)
    } else {
        t.parse::<f32>().ok()
    }
}

fn parse_hue_deg(token: &str) -> Option<f32> {
    let t = token.trim().to_ascii_lowercase();
    if let Some(v) = t.strip_suffix("deg") {
        v.trim().parse::<f32>().ok()
    } else if let Some(v) = t.strip_suffix("turn") {
        Some(v.trim().parse::<f32>().ok()? * 360.0)
    } else if let Some(v) = t.strip_suffix("rad") {
        Some(v.trim().parse::<f32>().ok()?.to_degrees())
    } else if let Some(v) = t.strip_suffix("grad") {
        Some(v.trim().parse::<f32>().ok()? * 0.9)
    } else {
        t.parse::<f32>().ok()
    }
}

pub(crate) fn split_fn_call(input: &str) -> Option<(&str, &str)> {
    let trimmed = input.trim();
    let open = trimmed.find('(')?;
    let close = trimmed.rfind(')')?;
    if close != trimmed.len() - 1 || open == 0 {
        return None;
    }
    Some((trimmed[..open].trim(), trimmed[open + 1..close].trim()))
}

pub(crate) fn split_top_level_commas(input: &str) -> Vec<String> {
    let (mut out, mut depth, mut start) = (Vec::new(), 0_usize, 0_usize);
    for (idx, ch) in input.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                out.push(input[start..idx].trim().to_owned());
                start = idx + 1;
            }
            _ => {}
        }
    }
    let tail = input[start..].trim();
    if !tail.is_empty() {
        out.push(tail.to_owned());
    }
    out
}

fn split_last_top_level_token(input: &str) -> Option<(&str, &str)> {
    let (mut depth, mut split_at) = (0_usize, None);
    for (idx, ch) in input.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            c if c.is_ascii_whitespace() && depth == 0 => split_at = Some(idx),
            _ => {}
        }
    }
    let idx = split_at?;
    Some((input[..idx].trim(), input[idx..].trim()))
}

pub(super) fn named_color(name: &str) -> Option<Color> {
    let (r, g, b) = match name {
        "black" => (0, 0, 0),
        "white" => (255, 255, 255),
        "red" => (255, 0, 0),
        "green" => (0, 128, 0),
        "lime" => (0, 255, 0),
        "blue" => (0, 0, 255),
        "yellow" => (255, 255, 0),
        "cyan" | "aqua" => (0, 255, 255),
        "magenta" | "fuchsia" => (255, 0, 255),
        "gray" | "grey" => (128, 128, 128),
        "silver" => (192, 192, 192),
        "orange" => (255, 165, 0),
        "purple" => (128, 0, 128),
        "pink" => (255, 192, 203),
        "rebeccapurple" => (102, 51, 153),
        "navy" => (0, 0, 128),
        "teal" => (0, 128, 128),
        "maroon" => (128, 0, 0),
        "olive" => (128, 128, 0),
        _ => return None,
    };
    Some(Color::from_srgb_u8(r, g, b, 255))
}
