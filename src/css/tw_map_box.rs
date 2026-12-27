//! Border, outline, radius, length/pct, and edge-spacing declaration mapping helpers.

use std::collections::BTreeMap;

use crate::ir::{BorderSide, Color, ComputedStyle};

use super::color::parse_color_with_vars;
use super::effects_parse::split_top_level_ws;
use super::tw_map_edge::{apply_margin_edge, apply_padding_edge, expand_four};
pub(super) use super::tw_map_edge::{parse_length_or_pct_opt, parse_length_or_pct_opt_axis};
use super::tw_map_misc::{parse_border_side, parse_line_style, parse_radii};
use super::units::{UnitContext, parse_length};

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
    match prop {
        "padding"
        | "padding-top"
        | "padding-right"
        | "padding-bottom"
        | "padding-left"
        | "padding-inline"
        | "padding-block"
        | "padding-inline-start"
        | "padding-inline-end"
        | "padding-block-start"
        | "padding-block-end" => {
            return apply_padding_edge(&mut style.padding, &prop[7..], val, ctx, rtl);
        }
        "margin"
        | "margin-top"
        | "margin-right"
        | "margin-bottom"
        | "margin-left"
        | "margin-inline"
        | "margin-block"
        | "margin-inline-start"
        | "margin-inline-end"
        | "margin-block-start"
        | "margin-block-end" => {
            return apply_margin_edge(
                &mut style.margin,
                &mut style.margin_auto,
                &prop[6..],
                val,
                ctx,
                rtl,
            );
        }
        _ => {}
    }
    let set_inset = |style: &mut ComputedStyle, idx: usize, v: (Option<f32>, Option<f32>)| {
        style.inset[idx] = v.0;
        style.inset_pct[idx] = v.1;
    };
    match prop {
        "top" | "inset-block-start" => {
            set_inset(style, 0, parse_length_or_pct_opt_axis(val, ctx, true)?);
        }
        "right" => set_inset(style, 1, parse_length_or_pct_opt_axis(val, ctx, false)?),
        "bottom" | "inset-block-end" => {
            set_inset(style, 2, parse_length_or_pct_opt_axis(val, ctx, true)?);
        }
        "left" => set_inset(style, 3, parse_length_or_pct_opt_axis(val, ctx, false)?),
        "inset-inline-start" => {
            set_inset(
                style,
                usize::from(!rtl) * 2 + 1,
                parse_length_or_pct_opt_axis(val, ctx, false)?,
            );
        }
        "inset-inline-end" => {
            set_inset(
                style,
                usize::from(rtl) * 2 + 1,
                parse_length_or_pct_opt_axis(val, ctx, false)?,
            );
        }
        "inset-inline" => {
            let v = parse_length_or_pct_opt_axis(val, ctx, false)?;
            set_inset(style, 1, v);
            set_inset(style, 3, v);
        }
        "inset-block" => {
            let v = parse_length_or_pct_opt_axis(val, ctx, true)?;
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
            let toks = split_top_level_ws(val);
            let parsed: Result<Vec<Color>, &'static str> = toks
                .iter()
                .map(|t| parse_color_with_vars(t, cur, vars).ok_or("invalid border-color"))
                .collect();
            let cs = expand_four(&parsed?)?;
            for (side, c) in all_sides_mut(style).into_iter().zip(cs) {
                side.color = c;
            }
            return Ok(BORDER_ALL);
        }
        "border-width" => {
            let toks = split_top_level_ws(val);
            let parsed: Result<Vec<f32>, &'static str> = toks
                .iter()
                .map(|t| parse_length(t, ctx).ok_or("invalid border-width"))
                .collect();
            let ws = expand_four(&parsed?)?;
            for (side, w) in all_sides_mut(style).into_iter().zip(ws) {
                side.width = w;
            }
            return Ok(0);
        }
        "border-style" => {
            let toks = split_top_level_ws(val);
            let parsed: Result<Vec<_>, &'static str> =
                toks.iter().map(|t| parse_line_style(t).ok_or("invalid border-style")).collect();
            let sts = expand_four(&parsed?)?;
            for (side, st) in all_sides_mut(style).into_iter().zip(sts) {
                side.style = st;
            }
            return Ok(0);
        }
        "border-radius" => style.radii = parse_radii(val, ctx).ok_or("invalid border-radius")?,
        "border-top-left-radius" => {
            style.radii.top_left = parse_length(val, ctx).ok_or("invalid border-radius")?;
        }
        "border-top-right-radius" => {
            style.radii.top_right = parse_length(val, ctx).ok_or("invalid border-radius")?;
        }
        "border-bottom-right-radius" => {
            style.radii.bottom_right = parse_length(val, ctx).ok_or("invalid border-radius")?;
        }
        "border-bottom-left-radius" => {
            style.radii.bottom_left = parse_length(val, ctx).ok_or("invalid border-radius")?;
        }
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
