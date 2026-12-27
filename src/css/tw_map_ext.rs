//! CSS `filter` / `backdrop-filter`, `transform-origin`, `text-decoration`, and `grid` parsers.

use std::collections::BTreeMap;

use crate::ir::{
    Color, FilterOps, GridSpan, GridTrack, LineStyle, TEXT_DECO_LINE_THROUGH, TEXT_DECO_OVERLINE,
    TEXT_DECO_UNDERLINE,
};

use super::color::parse_color_with_vars;
use super::color_parse::split_fn_call;
use super::effects_parse::split_top_level_ws;
use super::units::{UnitContext, parse_angle_deg, parse_length, parse_number};

/// Parses CSS `filter` / `backdrop-filter` functions into [`FilterOps`].
pub(super) fn parse_filter_ops(input: &str, ctx: UnitContext) -> Option<FilterOps> {
    let trimmed = input.trim();
    if trimmed.eq_ignore_ascii_case("none") {
        return Some(FilterOps::default());
    }
    let mut ops = FilterOps::default();
    for tok in split_top_level_ws(trimmed) {
        let (name, args) = split_fn_call(tok)?;
        if !apply_filter_fn(&mut ops, name, args, ctx) {
            return None;
        }
    }
    Some(ops)
}

pub(super) fn apply_filter_fn(
    ops: &mut FilterOps,
    name: &str,
    args: &str,
    ctx: UnitContext,
) -> bool {
    match name.to_ascii_lowercase().as_str() {
        "blur" => {
            let Some(r) = parse_length(args, ctx) else {
                return false;
            };
            ops.blur = r.max(0.0);
        }
        "brightness" => ops.brightness = parse_ratio(args).unwrap_or(ops.brightness),
        "contrast" => ops.contrast = parse_ratio(args).unwrap_or(ops.contrast),
        "grayscale" => ops.grayscale = parse_ratio(args).unwrap_or(ops.grayscale).clamp(0.0, 1.0),
        "saturate" => ops.saturate = parse_ratio(args).unwrap_or(ops.saturate),
        "invert" => ops.invert = parse_ratio(args).unwrap_or(ops.invert).clamp(0.0, 1.0),
        "sepia" => ops.sepia = parse_ratio(args).unwrap_or(ops.sepia).clamp(0.0, 1.0),
        "hue-rotate" => {
            let Some(deg) = parse_angle_deg(args) else {
                return false;
            };
            ops.hue_rotate_deg = deg;
        }
        "opacity" => {
            let Some(alpha) = parse_ratio(args) else {
                return false;
            };
            ops.opacity = alpha.clamp(0.0, 1.0);
        }
        _ => return false,
    }
    true
}

fn parse_ratio(args: &str) -> Option<f32> {
    let t = args.trim();
    if let Some(p) = t.strip_suffix('%') {
        Some((parse_number(p)? / 100.0).max(0.0))
    } else {
        Some(parse_number(t)?.max(0.0))
    }
}

/// Parses 2-component `object-position` / `transform-origin` into normalized `[x, y]`.
pub(super) fn parse_position_pair(val: &str) -> Option<[f32; 2]> {
    let toks = split_top_level_ws(val);
    if toks.is_empty() || toks.len() > 2 {
        return None;
    }
    let mut xy = [0.5_f32, 0.5_f32];
    let first = toks[0].to_ascii_lowercase();
    let second = toks.get(1).map(|s| s.to_ascii_lowercase());
    let parse_axis = |s: &str| -> Option<f32> {
        match s {
            "left" | "top" => Some(0.0),
            "center" => Some(0.5),
            "right" | "bottom" => Some(1.0),
            _ => s.strip_suffix('%').and_then(parse_number).map(|p| (p / 100.0).clamp(0.0, 1.0)),
        }
    };
    if matches!(first.as_str(), "top" | "bottom") && second.is_none() {
        xy[1] = parse_axis(&first)?;
        return Some(xy);
    }
    xy[0] = parse_axis(&first)?;
    if let Some(s) = second {
        xy[1] = parse_axis(&s)?;
    }
    Some(xy)
}

pub(super) type ParsedDecoration = (u8, Option<LineStyle>, Option<Color>, Option<f32>);

/// Parses `text-decoration` / `text-decoration-line` shorthand.
pub(super) fn parse_text_decoration(
    val: &str,
    cur: Color,
    vars: &BTreeMap<String, String>,
    ctx: UnitContext,
) -> Result<ParsedDecoration, &'static str> {
    if val.eq_ignore_ascii_case("none") {
        return Ok((0, None, None, None));
    }
    let (mut line, mut style, mut color, mut thick) = (0_u8, None, None, None);
    for tok in split_top_level_ws(val) {
        match tok.to_ascii_lowercase().as_str() {
            "underline" => line |= TEXT_DECO_UNDERLINE,
            "line-through" => line |= TEXT_DECO_LINE_THROUGH,
            "overline" => line |= TEXT_DECO_OVERLINE,
            "solid" => style = Some(LineStyle::Solid),
            "dashed" => style = Some(LineStyle::Dashed),
            "dotted" => style = Some(LineStyle::Dotted),
            "double" => style = Some(LineStyle::Double),
            "wavy" => style = Some(LineStyle::Wavy),
            "none" => line = 0,
            _ => {
                if let Some(len) = parse_length(tok, ctx) {
                    thick = Some(len);
                } else if let Some(c) = parse_color_with_vars(tok, cur, vars) {
                    color = Some(c);
                } else {
                    return Err("invalid text-decoration");
                }
            }
        }
    }
    Ok((line, style, color, thick))
}

/// Parses explicit CSS Grid track definitions including `repeat(N, ...)`, `minmax()`, `fr`.
pub(super) fn parse_grid_tracks(val: &str, ctx: UnitContext) -> Option<Vec<GridTrack>> {
    let trimmed = val.trim();
    if trimmed.eq_ignore_ascii_case("none") {
        return Some(Vec::new());
    }
    let mut out = Vec::new();
    for tok in split_top_level_ws(trimmed) {
        if let Some((fn_name, args)) = split_fn_call(tok)
            && fn_name.eq_ignore_ascii_case("repeat")
        {
            let (count_s, track_s) = args.split_once(',')?;
            let count = count_s.trim().parse::<usize>().ok()?.min(256);
            let inner = parse_grid_tracks(track_s.trim(), ctx)?;
            for _ in 0..count {
                out.extend(inner.iter().cloned());
            }
            continue;
        }
        out.push(parse_single_track(tok, ctx)?);
    }
    Some(out)
}

fn parse_single_track(tok: &str, ctx: UnitContext) -> Option<GridTrack> {
    let lower = tok.trim().to_ascii_lowercase();
    match lower.as_str() {
        "auto" => return Some(GridTrack::Auto),
        "min-content" => return Some(GridTrack::MinContent),
        "max-content" => return Some(GridTrack::MaxContent),
        _ => {}
    }
    if let Some((fn_name, args)) = split_fn_call(&lower)
        && fn_name == "minmax"
    {
        let (min_s, max_s) = args.split_once(',')?;
        let lo = parse_single_track(min_s, ctx)?;
        let hi = parse_single_track(max_s, ctx)?;
        return Some(GridTrack::MinMax(Box::new(lo), Box::new(hi)));
    }
    if let Some(fr) = lower.strip_suffix("fr") {
        return parse_number(fr).map(GridTrack::Fr);
    }
    if let Some(pct) = lower.strip_suffix('%') {
        return parse_number(pct).map(|n| GridTrack::Pct(n / 100.0));
    }
    parse_length(&lower, ctx).map(GridTrack::Px)
}

/// Parses `grid-column` / `grid-row` (`span 2`, `2 / span 3`, `1 / -1`, `2`).
pub(super) fn parse_grid_span(val: &str) -> Option<GridSpan> {
    let trimmed = val.trim().to_ascii_lowercase();
    if trimmed == "auto" {
        return Some(GridSpan::default());
    }
    if let Some((a, b)) = trimmed.split_once('/') {
        let start = parse_grid_line(a.trim());
        let b_trim = b.trim();
        let (end, span) = if let Some(s) = b_trim.strip_prefix("span ") {
            (None, s.trim().parse::<u16>().ok())
        } else if let Some(end_line) = parse_grid_line(b_trim) {
            let derived = start
                .filter(|st| *st > 0 && end_line > *st)
                .and_then(|st| u16::try_from(end_line - st).ok());
            (Some(end_line), derived)
        } else {
            (None, None)
        };
        return Some(GridSpan {
            start,
            end,
            span,
        });
    }
    if let Some(s) = trimmed.strip_prefix("span ") {
        return Some(GridSpan {
            start: None,
            end: None,
            span: Some(s.trim().parse::<u16>().ok()?),
        });
    }
    Some(GridSpan {
        start: Some(parse_grid_line(&trimmed)?),
        end: None,
        span: None,
    })
}

fn parse_grid_line(s: &str) -> Option<i16> {
    s.parse::<i16>().ok().filter(|n| *n != 0)
}
