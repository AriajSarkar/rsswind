//! Border, outline, radius, length/pct, and edge-spacing declaration mapping helpers.

use std::collections::BTreeMap;

use crate::ir::{BorderSide, Color, ComputedStyle, EdgeSizes};

use super::color::parse_color_with_vars;
use super::effects_parse::split_top_level_ws;
use super::tw_map_misc::{parse_border_side, parse_line_style, parse_radii};
use super::units::{UnitContext, parse_length, parse_number};

pub(super) const BORDER_TOP: u8 = 1;
pub(super) const BORDER_RIGHT: u8 = 2;
pub(super) const BORDER_BOTTOM: u8 = 4;
pub(super) const BORDER_LEFT: u8 = 8;
pub(super) const BORDER_ALL: u8 = 0b1111;

pub(super) fn apply_spacing_or_inset(
    style: &mut ComputedStyle,
    prop: &str,
    val: &str,
    ctx: UnitContext,
    rtl: bool,
) -> Result<bool, &'static str> {
    if let Some(rest) = prop.strip_prefix("padding") {
        return apply_edge(&mut style.padding, rest, val, ctx, rtl);
    }
    if let Some(rest) = prop.strip_prefix("margin") {
        return apply_edge(&mut style.margin, rest, val, ctx, rtl);
    }
    let set_inset = |style: &mut ComputedStyle, idx: usize, v: (Option<f32>, Option<f32>)| {
        style.inset[idx] = v.0;
        style.inset_pct[idx] = v.1;
    };
    match prop {
        "top" | "inset-block-start" => set_inset(style, 0, parse_length_or_pct_opt(val, ctx)?),
        "right" => set_inset(style, 1, parse_length_or_pct_opt(val, ctx)?),
        "bottom" | "inset-block-end" => set_inset(style, 2, parse_length_or_pct_opt(val, ctx)?),
        "left" => set_inset(style, 3, parse_length_or_pct_opt(val, ctx)?),
        "inset-inline-start" => {
            set_inset(style, usize::from(!rtl) * 2 + 1, parse_length_or_pct_opt(val, ctx)?);
        }
        "inset-inline-end" => {
            set_inset(style, usize::from(rtl) * 2 + 1, parse_length_or_pct_opt(val, ctx)?);
        }
        "inset-inline" => {
            let v = parse_length_or_pct_opt(val, ctx)?;
            set_inset(style, 1, v);
            set_inset(style, 3, v);
        }
        "inset-block" => {
            let v = parse_length_or_pct_opt(val, ctx)?;
            set_inset(style, 0, v);
            set_inset(style, 2, v);
        }
        "inset" => {
            let v = parse_length_or_pct_opt(val, ctx)?;
            style.inset = [v.0; 4];
            style.inset_pct = [v.1; 4];
        }
        _ => return Ok(false),
    }
    Ok(true)
}

/// Applies border/outline/radius declarations; returns bitmask of border sides whose color was set.
pub(super) fn apply_border_or_outline(
    style: &mut ComputedStyle,
    prop: &str,
    val: &str,
    vars: &BTreeMap<String, String>,
    ctx: UnitContext,
    rtl: bool,
) -> Result<u8, &'static str> {
    let cur = style.text.color;
    match prop {
        "border" => {
            let (s, has_col) = parse_border_side(val, cur, vars, ctx)?;
            for side in all_sides_mut(style) {
                assign_border_side(side, s, has_col);
            }
            return Ok(if has_col {
                BORDER_ALL
            } else {
                0
            });
        }
        "border-color" => {
            let c = parse_color_with_vars(val, cur, vars).ok_or("invalid border-color")?;
            for side in all_sides_mut(style) {
                side.color = c;
            }
            return Ok(BORDER_ALL);
        }
        "border-width" => {
            let w = parse_length(val, ctx).ok_or("invalid border-width")?;
            for side in all_sides_mut(style) {
                side.width = w;
            }
            return Ok(0);
        }
        "border-style" => {
            let st = parse_line_style(val).ok_or("invalid border-style")?;
            for side in all_sides_mut(style) {
                side.style = st;
            }
            return Ok(0);
        }
        "border-radius" => style.radii = parse_radii(val, ctx).ok_or("invalid border-radius")?,
        "outline" => {
            let (s, has_col) = parse_border_side(val, cur, vars, ctx)?;
            style.outline.width = s.width;
            style.outline.style = s.style;
            if has_col {
                style.outline.color = s.color;
            }
        }
        "outline-width" => style.outline.width = parse_length(val, ctx).ok_or("invalid outline")?,
        "outline-offset" => {
            style.outline.offset = parse_length(val, ctx).ok_or("invalid outline-offset")?;
        }
        "outline-color" => {
            style.outline.color = parse_color_with_vars(val, cur, vars).ok_or("invalid outline")?;
        }
        "outline-style" => style.outline.style = parse_line_style(val).ok_or("invalid style")?,
        _ => return apply_border_side_prop(style, prop, val, cur, vars, ctx, rtl),
    }
    Ok(0)
}

fn apply_border_side_prop(
    style: &mut ComputedStyle,
    prop: &str,
    val: &str,
    cur: Color,
    vars: &BTreeMap<String, String>,
    ctx: UnitContext,
    rtl: bool,
) -> Result<u8, &'static str> {
    if let Some((base, kind)) =
        prop.rsplit_once('-').filter(|(_, k)| matches!(*k, "width" | "style" | "color"))
        && let Some((side, bit)) = border_side_mut(style, base, rtl)
    {
        return match kind {
            "width" => {
                side.width = parse_length(val, ctx).ok_or("invalid border side width")?;
                Ok(0)
            }
            "style" => {
                side.style = parse_line_style(val).ok_or("invalid border side style")?;
                Ok(0)
            }
            _ => {
                side.color = parse_color_with_vars(val, cur, vars).ok_or("invalid border color")?;
                Ok(bit)
            }
        };
    }
    if let Some((side, bit)) = border_side_mut(style, prop, rtl) {
        let (s, has_col) = parse_border_side(val, cur, vars, ctx)?;
        assign_border_side(side, s, has_col);
        return Ok(if has_col {
            bit
        } else {
            0
        });
    }
    Err("unsupported CSS property")
}

fn all_sides_mut(style: &mut ComputedStyle) -> [&mut BorderSide; 4] {
    [
        &mut style.borders.top,
        &mut style.borders.right,
        &mut style.borders.bottom,
        &mut style.borders.left,
    ]
}

fn border_side_mut<'a>(
    style: &'a mut ComputedStyle,
    name: &str,
    rtl: bool,
) -> Option<(&'a mut BorderSide, u8)> {
    match name {
        "border-top" | "border-block-start" => Some((&mut style.borders.top, BORDER_TOP)),
        "border-bottom" | "border-block-end" => Some((&mut style.borders.bottom, BORDER_BOTTOM)),
        "border-inline-start" if rtl => Some((&mut style.borders.right, BORDER_RIGHT)),
        "border-inline-end" if rtl => Some((&mut style.borders.left, BORDER_LEFT)),
        "border-left" | "border-inline-start" => Some((&mut style.borders.left, BORDER_LEFT)),
        "border-right" | "border-inline-end" => Some((&mut style.borders.right, BORDER_RIGHT)),
        _ => None,
    }
}

fn assign_border_side(dst: &mut BorderSide, src: BorderSide, has_col: bool) {
    dst.width = src.width;
    dst.style = src.style;
    if has_col {
        dst.color = src.color;
    }
}

/// Parses a length or bare percentage into `(px, pct_fraction)`.
pub(super) fn parse_length_or_pct_opt(
    val: &str,
    ctx: UnitContext,
) -> Result<(Option<f32>, Option<f32>), &'static str> {
    if val == "auto" || val == "none" {
        return Ok((None, None));
    }
    if let Some(pct) = val.strip_suffix('%') {
        return parse_number(pct).map(|n| (None, Some(n / 100.0))).ok_or("invalid percentage");
    }
    parse_length(val, ctx).map(|px| (Some(px), None)).ok_or("invalid length")
}

fn apply_edge(
    edge: &mut EdgeSizes,
    suffix: &str,
    val: &str,
    ctx: UnitContext,
    rtl: bool,
) -> Result<bool, &'static str> {
    let parse = |s: &str| parse_length(s, ctx).ok_or("invalid length");
    match suffix {
        "" => match split_top_level_ws(val).as_slice() {
            [a] => *edge = EdgeSizes::all(parse(a)?),
            [y, x] => *edge = EdgeSizes::xy(parse(x)?, parse(y)?),
            [t, x, b] => {
                edge.top = parse(t)?;
                edge.right = parse(x)?;
                edge.left = parse(x)?;
                edge.bottom = parse(b)?;
            }
            [t, r, b, l] => {
                edge.top = parse(t)?;
                edge.right = parse(r)?;
                edge.bottom = parse(b)?;
                edge.left = parse(l)?;
            }
            _ => return Err("invalid edge shorthand"),
        },
        "-top" | "-block-start" => edge.top = parse(val)?,
        "-bottom" | "-block-end" => edge.bottom = parse(val)?,
        "-inline-start" if rtl => edge.right = parse(val)?,
        "-left" | "-inline-start" => edge.left = parse(val)?,
        "-inline-end" if rtl => edge.left = parse(val)?,
        "-right" | "-inline-end" => edge.right = parse(val)?,
        "-inline" => {
            let v = parse(val)?;
            edge.left = v;
            edge.right = v;
        }
        "-block" => {
            let v = parse(val)?;
            edge.top = v;
            edge.bottom = v;
        }
        _ => return Ok(false),
    }
    Ok(true)
}
