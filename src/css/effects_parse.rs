//! Parsers for shadows, filters, transforms, and OpenType font features.

use std::collections::BTreeMap;

use crate::ir::{BoxShadow, Color, DropShadow, FilterOps, TextShadow, Transform2D};

use super::color::parse_color_with_vars;
use super::color_parse::{split_fn_call, split_top_level_commas};
use super::tw_map_ext::apply_filter_fn;
use super::units::{UnitContext, parse_angle_deg, parse_length, parse_number};

/// Parses CSS `box-shadow` list.
#[must_use]
pub fn parse_box_shadows(
    input: &str,
    current: Color,
    vars: &BTreeMap<String, String>,
    ctx: UnitContext,
) -> Option<Vec<BoxShadow>> {
    if input.trim().eq_ignore_ascii_case("none") {
        return Some(Vec::new());
    }
    let mut out = Vec::new();
    for item in split_top_level_commas(input) {
        let (mut inset, mut lens, mut color) = (false, Vec::new(), current);
        for tok in split_top_level_ws(&item) {
            if tok.eq_ignore_ascii_case("inset") {
                inset = true;
            } else if let Some(len) = parse_length(tok, ctx) {
                lens.push(len);
            } else {
                color = parse_color_with_vars(tok, current, vars)?;
            }
        }
        if !(2..=4).contains(&lens.len()) {
            return None;
        }
        out.push(BoxShadow {
            offset_x: lens[0],
            offset_y: lens[1],
            blur: lens.get(2).copied().unwrap_or(0.0).max(0.0),
            spread: lens.get(3).copied().unwrap_or(0.0),
            color,
            inset,
        });
    }
    Some(out)
}

/// Parses CSS `text-shadow` list (Tailwind v4.1 `text-shadow-*`).
#[must_use]
pub fn parse_text_shadows(
    input: &str,
    current: Color,
    vars: &BTreeMap<String, String>,
    ctx: UnitContext,
) -> Option<Vec<TextShadow>> {
    if input.trim().eq_ignore_ascii_case("none") {
        return Some(Vec::new());
    }
    let mut out = Vec::new();
    for item in split_top_level_commas(input) {
        let (lens, color) = parse_shadow_tuple(&item, current, vars, ctx)?;
        out.push(TextShadow {
            offset_x: lens[0],
            offset_y: lens[1],
            blur: lens.get(2).copied().unwrap_or(0.0).max(0.0),
            color,
        });
    }
    Some(out)
}

/// Parses CSS `filter` functions (`blur`, `drop-shadow`, `brightness`, `contrast`, `grayscale`,
/// `saturate`, `invert`, `sepia`, `hue-rotate`).
#[must_use]
pub fn parse_filter(
    input: &str,
    current: Color,
    vars: &BTreeMap<String, String>,
    ctx: UnitContext,
) -> (f32, Vec<DropShadow>, bool) {
    let (blur, drops, _ops, ok) = parse_filter_full(input, current, vars, ctx);
    (blur, drops, ok)
}

pub(super) fn parse_filter_full(
    input: &str,
    current: Color,
    vars: &BTreeMap<String, String>,
    ctx: UnitContext,
) -> (f32, Vec<DropShadow>, FilterOps, bool) {
    let trimmed = input.trim();
    if trimmed.eq_ignore_ascii_case("none") {
        return (0.0, Vec::new(), FilterOps::default(), true);
    }
    let (mut ops, mut drops, mut ok) = (FilterOps::default(), Vec::new(), true);
    for tok in split_top_level_ws(trimmed) {
        if let Some((name, args)) = split_fn_call(tok) {
            if name.eq_ignore_ascii_case("drop-shadow") {
                match parse_shadow_tuple(args, Color::BLACK, vars, ctx) {
                    Some((lens, color)) => drops.push(DropShadow {
                        offset_x: lens[0],
                        offset_y: lens[1],
                        blur: lens.get(2).copied().unwrap_or(0.0).max(0.0),
                        color,
                    }),
                    None => ok = false,
                }
            } else if !apply_filter_fn(&mut ops, name, args, ctx) {
                ok = false;
            }
        } else {
            let _ = current;
            ok = false;
        }
    }
    (ops.blur, drops, ops, ok)
}

fn parse_shadow_tuple(
    input: &str,
    default_color: Color,
    vars: &BTreeMap<String, String>,
    ctx: UnitContext,
) -> Option<(Vec<f32>, Color)> {
    let (mut lens, mut color) = (Vec::new(), default_color);
    for tok in split_top_level_ws(input) {
        if let Some(len) = parse_length(tok, ctx) {
            lens.push(len);
        } else {
            color = parse_color_with_vars(tok, default_color, vars)?;
        }
    }
    (2..=3).contains(&lens.len()).then_some((lens, color))
}

/// Parses CSS `backdrop-filter` functions and returns the resolved blur radius.
///
/// Supports full `FilterOps` pipelines (e.g. `saturate(1.2) blur(12px)`); use
/// `tw_map_ext::parse_filter_ops` when all color-matrix terms are needed.
#[must_use]
pub fn parse_backdrop_blur(input: &str, ctx: UnitContext) -> Option<f32> {
    super::tw_map_ext::parse_filter_ops(input, ctx).map(|ops| ops.blur)
}

/// Parses CSS `transform` (`translate`, `translateX`, `translateY`, `scale`, `rotate`).
#[must_use]
pub fn parse_transform(input: &str, ctx: UnitContext) -> Option<Transform2D> {
    let trimmed = input.trim();
    if trimmed.eq_ignore_ascii_case("none") {
        return Some(Transform2D::IDENTITY);
    }
    let mut tf = Transform2D::IDENTITY;
    for tok in split_top_level_ws(trimmed) {
        let (name, args) = split_fn_call(tok)?;
        let parts = split_top_level_commas(args);
        match name.to_ascii_lowercase().as_str() {
            "translate3d" => {
                let (dx, dxp) = parse_translate_arg(parts.first()?, ctx)?;
                tf.translate_x += dx;
                tf.translate_x_pct += dxp;
                if let Some(y) = parts.get(1) {
                    let (dy, dyp) = parse_translate_arg(y, ctx)?;
                    tf.translate_y += dy;
                    tf.translate_y_pct += dyp;
                }
                if let Some(z) = parts.get(2) {
                    tf.translate_z += parse_length(z, ctx)?;
                }
            }
            "translate" => {
                let (dx, dxp) = parse_translate_arg(parts.first()?, ctx)?;
                tf.translate_x += dx;
                tf.translate_x_pct += dxp;
                if let Some(y) = parts.get(1) {
                    let (dy, dyp) = parse_translate_arg(y, ctx)?;
                    tf.translate_y += dy;
                    tf.translate_y_pct += dyp;
                }
            }
            "translatez" => tf.translate_z += parse_length(parts.first()?, ctx)?,
            "perspective" => tf.perspective_px = parse_length(parts.first()?, ctx)?.max(0.0),
            "rotatex" => tf.rotate_x_deg += parse_angle_deg(parts.first()?)?,
            "rotatey" => tf.rotate_y_deg += parse_angle_deg(parts.first()?)?,
            "scalez" => tf.scale_z *= parse_number(parts.first()?)?,
            "matrix3d" if parts.len() == 16 => {
                let mut m = [0.0_f32; 16];
                for (dst, s) in m.iter_mut().zip(parts.iter()) {
                    *dst = parse_number(s)?;
                }
                tf.matrix3d = Some(m);
            }
            "translatex" => {
                let (dx, dxp) = parse_translate_arg(parts.first()?, ctx)?;
                tf.translate_x += dx;
                tf.translate_x_pct += dxp;
            }
            "translatey" => {
                let (dy, dyp) = parse_translate_arg(parts.first()?, ctx)?;
                tf.translate_y += dy;
                tf.translate_y_pct += dyp;
            }
            "scale" => {
                let sx = parse_number(parts.first()?)?;
                let sy = parts.get(1).and_then(|s| parse_number(s)).unwrap_or(sx);
                tf.scale_x *= sx;
                tf.scale_y *= sy;
            }
            "scalex" => tf.scale_x *= parse_number(parts.first()?)?,
            "scaley" => tf.scale_y *= parse_number(parts.first()?)?,
            "rotate" | "rotatez" => tf.rotate_deg += parse_angle_deg(parts.first()?)?,
            "skewx" => tf.skew_x_deg += parse_angle_deg(parts.first()?)?,
            "skewy" => tf.skew_y_deg += parse_angle_deg(parts.first()?)?,
            "skew" => {
                tf.skew_x_deg += parse_angle_deg(parts.first()?)?;
                if let Some(y) = parts.get(1) {
                    tf.skew_y_deg += parse_angle_deg(y)?;
                }
            }
            _ => return None,
        }
    }
    Some(tf)
}

fn parse_translate_arg(input: &str, ctx: UnitContext) -> Option<(f32, f32)> {
    let trimmed = input.trim();
    if let Some(pct) = trimmed.strip_suffix('%') {
        return parse_number(pct).map(|p| (0.0, p / 100.0));
    }
    parse_length(trimmed, ctx).map(|px| (px, 0.0))
}

/// Parses OpenType `font-feature-settings` (e.g. `"tnum" 1, "liga" 0, "calt"`).
#[must_use]
pub fn parse_font_features(input: &str) -> Option<Vec<([u8; 4], u32)>> {
    let trimmed = input.trim();
    if trimmed.eq_ignore_ascii_case("normal") {
        return Some(Vec::new());
    }
    let mut out = Vec::new();
    for item in split_top_level_commas(trimmed) {
        let parts: Vec<&str> = item.split_whitespace().collect();
        let bytes = parts.first()?.trim_matches(|c| c == '"' || c == '\'').as_bytes();
        if bytes.len() != 4 {
            return None;
        }
        let val = match parts.get(1).copied() {
            None | Some("on") => 1,
            Some("off") => 0,
            Some(n) => n.parse::<u32>().ok()?,
        };
        out.push(([bytes[0], bytes[1], bytes[2], bytes[3]], val));
    }
    Some(out)
}

pub(crate) fn split_top_level_ws(input: &str) -> Vec<&str> {
    let (mut out, mut depth, mut start) = (Vec::new(), 0_usize, None);
    for (idx, ch) in input.char_indices() {
        match ch {
            '(' => {
                start.get_or_insert(idx);
                depth += 1;
            }
            ')' => depth = depth.saturating_sub(1),
            c if c.is_ascii_whitespace() && depth == 0 => {
                if let Some(s) = start.take() {
                    out.push(&input[s..idx]);
                }
            }
            _ => {
                start.get_or_insert(idx);
            }
        }
    }
    if let Some(s) = start {
        out.push(&input[s..]);
    }
    out
}
