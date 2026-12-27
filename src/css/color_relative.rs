//! Relative color syntax (`oklch(from ...)`, `rgb(from ...)`) and `light-dark()`.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use color::{AlphaColor, Hsl, LinearSrgb, Oklab, Oklch, Srgb};

use crate::ir::Color;

use super::color::{gamut_map_oklab, gamut_map_oklch, parse_color};
use super::color_parse::{parse_angle_or_num, parse_hsl, split_top_level_commas};
use super::effects_parse::split_top_level_ws;
use super::palette::resolve_vars_cow;
use super::units::parse_number;

/// Evaluates `light-dark(light, dark)` using `dark_mode`.
pub(super) fn parse_light_dark(args: &str, current: Color, dark_mode: bool) -> Option<Color> {
    let parts = split_top_level_commas(args);
    if parts.len() != 2 {
        return None;
    }
    let chosen = if dark_mode {
        &parts[1]
    } else {
        &parts[0]
    };
    parse_color(chosen, current)
}

/// Evaluates relative color syntax for `oklch`, `oklab`, `rgb`/`rgba`, and `hsl`/`hsla`.
pub(super) fn parse_relative_color(
    fn_name: &str,
    args: &str,
    current: Color,
    vars: &BTreeMap<String, String>,
    dark_mode: bool,
) -> Option<Color> {
    let resolved = resolve_vars_cow(args, vars);
    let trimmed = resolved.trim();
    let rest = trimmed
        .get(..5)
        .filter(|p| p.eq_ignore_ascii_case("from "))
        .map(|_| trimmed[5..].trim())?;
    let toks = split_top_level_ws(rest);
    if toks.len() < 4 {
        return None;
    }
    let base = parse_color_in_scheme(toks[0], current, vars, dark_mode)?;
    let (chan_toks, alpha_tok) = split_slash(&toks[1..]);
    if chan_toks.len() != 3 {
        return None;
    }
    match fn_name {
        "oklch" => eval_rel_oklch(base, chan_toks, alpha_tok),
        "oklab" => eval_rel_oklab(base, chan_toks, alpha_tok),
        "hsl" | "hsla" => eval_rel_hsl(base, chan_toks, alpha_tok),
        "rgb" | "rgba" => eval_rel_rgb(base, chan_toks, alpha_tok),
        _ => None,
    }
}

pub(super) fn parse_color_in_scheme(
    input: &str,
    current: Color,
    vars: &BTreeMap<String, String>,
    dark_mode: bool,
) -> Option<Color> {
    let resolved = resolve_vars_cow(input, vars);
    let trimmed = resolved.trim();
    if let Some((name, args)) = super::color_parse::split_fn_call(trimmed) {
        let lower = name.to_ascii_lowercase();
        if lower == "light-dark" {
            return parse_light_dark(args, current, dark_mode);
        }
        if matches!(lower.as_str(), "oklch" | "oklab" | "hsl" | "hsla" | "rgb" | "rgba")
            && args.len() >= 5
            && args[..5].eq_ignore_ascii_case("from ")
        {
            return parse_relative_color(&lower, args, current, vars, dark_mode);
        }
    }
    parse_color(trimmed, current)
}

fn eval_rel_oklab(base: Color, chans: &[&str], alpha_tok: Option<&str>) -> Option<Color> {
    let ok = AlphaColor::<LinearSrgb>::new([base.r, base.g, base.b, base.a]).convert::<Oklab>();
    let env = [
        ("l", ok.components[0]),
        ("a", ok.components[1]),
        ("b", ok.components[2]),
        ("alpha", base.a),
    ];
    let l = eval_channel(chans[0], env, 1.0)?;
    let a_ch = eval_channel(chans[1], env, 0.4)?;
    let b_ch = eval_channel(chans[2], env, 0.4)?;
    let alpha = match alpha_tok {
        Some(t) => eval_channel(t, env, 1.0)?.clamp(0.0, 1.0),
        None => base.a,
    };
    Some(gamut_map_oklab(l, a_ch, b_ch, alpha))
}

fn eval_rel_hsl(base: Color, chans: &[&str], alpha_tok: Option<&str>) -> Option<Color> {
    let hsl = AlphaColor::<LinearSrgb>::new([base.r, base.g, base.b, base.a]).convert::<Hsl>();
    let (h0, s0, l0) = (hsl.components[0], hsl.components[1], hsl.components[2]);
    let env = [("h", h0), ("s", s0), ("l", l0), ("alpha", base.a)];
    let h = eval_hue_channel(chans[0], env)?;
    let s = eval_channel(chans[1], env, 100.0)?.clamp(0.0, 100.0);
    let l = eval_channel(chans[2], env, 100.0)?.clamp(0.0, 100.0);
    let alpha = match alpha_tok {
        Some(t) => eval_channel(t, env, 1.0)?.clamp(0.0, 1.0),
        None => base.a,
    };
    parse_hsl(&format!("{h} {s}% {l}% / {alpha}"))
}

fn eval_hue_channel(tok: &str, env: [(&str, f32); 4]) -> Option<f32> {
    let t = tok.trim();
    if let Some(deg) = parse_angle_or_num(t) {
        return Some(deg);
    }
    eval_channel(t, env, 360.0)
}

fn eval_rel_oklch(base: Color, chans: &[&str], alpha_tok: Option<&str>) -> Option<Color> {
    let ok = AlphaColor::<LinearSrgb>::new([base.r, base.g, base.b, base.a]).convert::<Oklch>();
    let env = [
        ("l", ok.components[0]),
        ("c", ok.components[1]),
        ("h", ok.components[2]),
        ("alpha", base.a),
    ];
    let l = eval_channel(chans[0], env, 1.0)?;
    let c = eval_channel(chans[1], env, 0.4)?.max(0.0);
    let h = eval_hue_channel(chans[2], env)?;
    let a = match alpha_tok {
        Some(t) => eval_channel(t, env, 1.0)?.clamp(0.0, 1.0),
        None => base.a,
    };
    Some(gamut_map_oklch(l, c, h, a))
}

fn eval_rel_rgb(base: Color, chans: &[&str], alpha_tok: Option<&str>) -> Option<Color> {
    let srgb = AlphaColor::<LinearSrgb>::new([base.r, base.g, base.b, base.a]).convert::<Srgb>();
    let (r0, g0, b0) =
        (srgb.components[0] * 255.0, srgb.components[1] * 255.0, srgb.components[2] * 255.0);
    let env = [("r", r0), ("g", g0), ("b", b0), ("alpha", base.a)];
    let r = (eval_channel(chans[0], env, 255.0)? / 255.0).clamp(0.0, 1.0);
    let g = (eval_channel(chans[1], env, 255.0)? / 255.0).clamp(0.0, 1.0);
    let b = (eval_channel(chans[2], env, 255.0)? / 255.0).clamp(0.0, 1.0);
    let a = match alpha_tok {
        Some(t) => eval_channel(t, env, 1.0)?.clamp(0.0, 1.0),
        None => base.a,
    };
    Some(Color::from_srgb(r, g, b, a))
}

fn split_slash<'a>(toks: &'a [&'a str]) -> (&'a [&'a str], Option<&'a str>) {
    if let Some(pos) = toks.iter().position(|t| *t == "/") {
        (&toks[..pos], toks.get(pos + 1).copied())
    } else {
        (toks, None)
    }
}

fn eval_channel(tok: &str, env: [(&str, f32); 4], pct_scale: f32) -> Option<f32> {
    let t = tok.trim();
    if t.eq_ignore_ascii_case("none") {
        return Some(0.0);
    }
    for (k, v) in env {
        if t.eq_ignore_ascii_case(k) {
            return Some(v);
        }
    }
    if let Some(p) = t.strip_suffix('%') {
        return parse_number(p).map(|n| (n / 100.0) * pct_scale);
    }
    if let Some(n) = parse_number(t) {
        return Some(n);
    }
    if let Some(inner) = t
        .get(..5)
        .filter(|p| p.eq_ignore_ascii_case("calc("))
        .and_then(|_| t.strip_suffix(')'))
        .map(|s| &s[5..])
    {
        return eval_channel_expr(inner, env);
    }
    None
}

fn eval_channel_expr(expr: &str, env: [(&str, f32); 4]) -> Option<f32> {
    let mut substituted = String::with_capacity(expr.len() + 16);
    let bytes = expr.as_bytes();
    let mut i = 0_usize;
    while i < bytes.len() {
        if bytes[i].is_ascii_alphabetic() {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'-') {
                i += 1;
            }
            let ident = &expr[start..i];
            if let Some((_, val)) = env.iter().find(|(k, _)| ident.eq_ignore_ascii_case(k)) {
                let _ = write!(substituted, "{val}");
            } else {
                substituted.push_str(ident);
            }
        } else {
            let ch = expr[i..].chars().next()?;
            substituted.push(ch);
            i += ch.len_utf8();
        }
    }
    super::units::parse_length(
        &format!("calc({substituted})"),
        super::units::UnitContext::default(),
    )
}
