//! `margin: auto` and 4-edge shorthand helpers split from `tw_map_box`.

use crate::ir::EdgeSizes;

use super::effects_parse::split_top_level_ws;
use super::units::{UnitContext, parse_length, parse_number};

/// Parses a length or bare percentage into `(px, pct_fraction)`.
pub(super) fn parse_length_or_pct_opt(
    val: &str,
    ctx: UnitContext,
) -> Result<(Option<f32>, Option<f32>), &'static str> {
    parse_length_or_pct_opt_axis(val, ctx, false)
}

/// Parses a length or bare percentage into `(px, pct_fraction)` using axis size for `calc()`.
pub(super) fn parse_length_or_pct_opt_axis(
    val: &str,
    ctx: UnitContext,
    vertical: bool,
) -> Result<(Option<f32>, Option<f32>), &'static str> {
    if matches!(val, "auto" | "none" | "fit-content" | "min-content" | "max-content") {
        return Ok((None, None));
    }
    if let Some(pct) = val.strip_suffix('%') {
        return parse_number(pct).map(|n| (None, Some(n / 100.0))).ok_or("invalid percentage");
    }
    if let Some(px) = parse_length(val, ctx) {
        return Ok((Some(px), None));
    }
    let basis = if vertical {
        ctx.container_height
    } else {
        ctx.container_width
    };
    super::units::parse_length_or_pct(val, Some(basis), ctx)
        .map(|px| (Some(px), None))
        .ok_or("invalid length")
}

pub(super) fn expand_four<T: Copy>(vals: &[T]) -> Result<[T; 4], &'static str> {
    match vals {
        [a] => Ok([*a, *a, *a, *a]),
        [y, x] => Ok([*y, *x, *y, *x]),
        [t, x, b] => Ok([*t, *x, *b, *x]),
        [t, r, b, l] => Ok([*t, *r, *b, *l]),
        _ => Err("invalid 4-edge shorthand"),
    }
}

pub(super) fn apply_margin_edge(
    edge: &mut EdgeSizes,
    auto: &mut [bool; 4],
    suffix: &str,
    val: &str,
    ctx: UnitContext,
    rtl: bool,
) -> Result<bool, &'static str> {
    let parse_ma = |s: &str| -> Result<(f32, bool), &'static str> {
        if s.eq_ignore_ascii_case("auto") {
            Ok((0.0, true))
        } else {
            parse_length(s, ctx).map(|v| (v, false)).ok_or("invalid length")
        }
    };
    let set_t = |e: &mut EdgeSizes, a: &mut [bool; 4], v: (f32, bool)| {
        e.top = v.0;
        a[0] = v.1;
    };
    let set_r = |e: &mut EdgeSizes, a: &mut [bool; 4], v: (f32, bool)| {
        e.right = v.0;
        a[1] = v.1;
    };
    let set_b = |e: &mut EdgeSizes, a: &mut [bool; 4], v: (f32, bool)| {
        e.bottom = v.0;
        a[2] = v.1;
    };
    let set_l = |e: &mut EdgeSizes, a: &mut [bool; 4], v: (f32, bool)| {
        e.left = v.0;
        a[3] = v.1;
    };
    match suffix {
        "" => {
            let parsed: Result<Vec<_>, &'static str> =
                split_top_level_ws(val).into_iter().map(parse_ma).collect();
            let [t, r, b, l] = expand_four(&parsed?)?;
            set_t(edge, auto, t);
            set_r(edge, auto, r);
            set_b(edge, auto, b);
            set_l(edge, auto, l);
        }
        "-top" | "-block-start" => set_t(edge, auto, parse_ma(val)?),
        "-bottom" | "-block-end" => set_b(edge, auto, parse_ma(val)?),
        "-inline-start" if rtl => set_r(edge, auto, parse_ma(val)?),
        "-left" | "-inline-start" => set_l(edge, auto, parse_ma(val)?),
        "-inline-end" if rtl => set_l(edge, auto, parse_ma(val)?),
        "-right" | "-inline-end" => set_r(edge, auto, parse_ma(val)?),
        "-inline" => {
            let v = parse_ma(val)?;
            set_l(edge, auto, v);
            set_r(edge, auto, v);
        }
        "-block" => {
            let v = parse_ma(val)?;
            set_t(edge, auto, v);
            set_b(edge, auto, v);
        }
        _ => return Ok(false),
    }
    Ok(true)
}

pub(super) fn apply_padding_edge(
    edge: &mut EdgeSizes,
    suffix: &str,
    val: &str,
    ctx: UnitContext,
    rtl: bool,
) -> Result<bool, &'static str> {
    let parse = |s: &str| parse_length(s, ctx).ok_or("invalid length");
    match suffix {
        "" => {
            let parsed: Result<Vec<f32>, &'static str> =
                split_top_level_ws(val).into_iter().map(parse).collect();
            let [t, r, b, l] = expand_four(&parsed?)?;
            *edge = EdgeSizes {
                top: t,
                right: r,
                bottom: b,
                left: l,
            };
        }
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
