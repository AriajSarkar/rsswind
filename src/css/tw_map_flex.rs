//! Flex/grid alignment and track-declaration mapping split from `tw_map_layout`.

use crate::ir::{AlignMode, ComputedStyle, GridAutoFlow, JustifyMode};

use super::effects_parse::split_top_level_ws;
use super::tw_map_box::parse_length_or_pct_opt;
use super::tw_map_ext::{parse_grid_span, parse_grid_tracks};
use super::units::{UnitContext, parse_number};

pub(super) fn apply_flex_grid_ext(
    style: &mut ComputedStyle,
    prop: &str,
    val: &str,
    ctx: UnitContext,
) -> Result<bool, &'static str> {
    match prop {
        "flex-basis" => {
            style.flex_basis_intrinsic = match val {
                "min-content" => Some(crate::ir::IntrinsicSize::MinContent),
                "max-content" => Some(crate::ir::IntrinsicSize::MaxContent),
                "fit-content" => Some(crate::ir::IntrinsicSize::FitContent),
                _ => None,
            };
            (style.flex_basis, style.flex_basis_pct) = parse_length_or_pct_opt(val, ctx)?;
        }
        "flex" => apply_flex_shorthand(style, val, ctx)?,
        "order" => style.order = val.parse::<i32>().map_err(|_| "invalid order")?,
        "align-self" => {
            style.align_self = (val != "auto")
                .then(|| parse_align(val).ok_or("invalid align-self"))
                .transpose()?;
        }
        "align-content" => {
            style.align_content = Some(parse_justify(val).ok_or("invalid align-content")?);
        }
        "justify-items" => {
            style.justify_items = (val != "auto")
                .then(|| parse_align(val).ok_or("invalid justify-items"))
                .transpose()?;
        }
        "justify-self" => {
            style.justify_self = (val != "auto")
                .then(|| parse_align(val).ok_or("invalid justify-self"))
                .transpose()?;
        }
        "place-items" => {
            let toks = split_top_level_ws(val);
            let a =
                parse_align(toks.first().copied().unwrap_or("")).ok_or("invalid place-items")?;
            let j = toks.get(1).map_or(Ok(a), |s| parse_align(s).ok_or("invalid place-items"))?;
            style.align_items = a;
            style.justify_items = Some(j);
        }
        "place-content" => {
            let toks = split_top_level_ws(val);
            let a = parse_justify(toks.first().copied().unwrap_or(""))
                .ok_or("invalid place-content")?;
            let j =
                toks.get(1).map_or(Ok(a), |s| parse_justify(s).ok_or("invalid place-content"))?;
            style.align_content = Some(a);
            style.justify_content = j;
        }
        "place-self" => {
            let toks = split_top_level_ws(val);
            let p_opt = |s: &str| {
                (s != "auto").then(|| parse_align(s).ok_or("invalid place-self")).transpose()
            };
            let a = p_opt(toks.first().copied().unwrap_or(""))?;
            let j = toks.get(1).map_or(Ok(a), |s| p_opt(s))?;
            style.align_self = a;
            style.justify_self = j;
        }
        "grid-template-columns" => apply_grid_cols(style, val, ctx)?,
        "grid-template-rows" => apply_grid_rows(style, val, ctx)?,
        "grid-column" => style.grid_column = parse_grid_span(val).ok_or("invalid grid-column")?,
        "grid-row" => style.grid_row = parse_grid_span(val).ok_or("invalid grid-row")?,
        "grid-column-start" => {
            style.grid_column.start = (val != "auto")
                .then(|| val.parse::<i16>().map_err(|_| "invalid grid line"))
                .transpose()?;
        }
        "grid-row-start" => {
            style.grid_row.start = (val != "auto")
                .then(|| val.parse::<i16>().map_err(|_| "invalid grid line"))
                .transpose()?;
        }
        "grid-auto-flow" => {
            style.grid_auto_flow = match val {
                "row" => GridAutoFlow::Row,
                "column" => GridAutoFlow::Column,
                "dense" | "row dense" => GridAutoFlow::RowDense,
                "column dense" => GridAutoFlow::ColumnDense,
                _ => return Err("invalid grid-auto-flow"),
            };
        }
        _ => return Ok(false),
    }
    Ok(true)
}

fn apply_grid_cols(
    style: &mut ComputedStyle,
    val: &str,
    ctx: UnitContext,
) -> Result<(), &'static str> {
    if val.eq_ignore_ascii_case("subgrid") {
        style.grid_subgrid_cols = true;
        style.grid_tracks_cols.clear();
        style.grid_columns = 0;
    } else {
        let tracks = parse_grid_tracks(val, ctx).ok_or("invalid grid-template-columns")?;
        style.grid_subgrid_cols = false;
        style.grid_columns = u16::try_from(tracks.len()).unwrap_or(u16::MAX);
        style.grid_tracks_cols = tracks;
    }
    Ok(())
}

fn apply_grid_rows(
    style: &mut ComputedStyle,
    val: &str,
    ctx: UnitContext,
) -> Result<(), &'static str> {
    if val.eq_ignore_ascii_case("subgrid") {
        style.grid_subgrid_rows = true;
        style.grid_tracks_rows.clear();
    } else {
        style.grid_subgrid_rows = false;
        style.grid_tracks_rows = parse_grid_tracks(val, ctx).ok_or("invalid grid-template-rows")?;
    }
    Ok(())
}

fn apply_flex_shorthand(
    style: &mut ComputedStyle,
    val: &str,
    ctx: UnitContext,
) -> Result<(), &'static str> {
    match val {
        "none" => {
            style.flex_grow = 0.0;
            style.flex_shrink = 0.0;
            style.flex_basis = None;
            style.flex_basis_pct = None;
        }
        "auto" => {
            style.flex_grow = 1.0;
            style.flex_shrink = 1.0;
            style.flex_basis = None;
            style.flex_basis_pct = None;
        }
        "initial" => {
            style.flex_grow = 0.0;
            style.flex_shrink = 1.0;
            style.flex_basis = None;
            style.flex_basis_pct = None;
        }
        "1" => {
            style.flex_grow = 1.0;
            style.flex_shrink = 1.0;
            style.flex_basis = None;
            style.flex_basis_pct = Some(0.0);
        }
        _ => {
            let toks = split_top_level_ws(val);
            style.flex_grow = parse_number(toks.first().copied().unwrap_or("")).ok_or("invalid")?;
            style.flex_shrink = match toks.get(1) {
                Some(s) => parse_number(s).ok_or("invalid flex-shrink")?,
                None => 1.0,
            };
            (style.flex_basis, style.flex_basis_pct) = match toks.get(2) {
                Some(b) => parse_length_or_pct_opt(b, ctx)?,
                None => (None, Some(0.0)),
            };
        }
    }
    Ok(())
}

pub(super) fn parse_align(val: &str) -> Option<AlignMode> {
    match val {
        "stretch" => Some(AlignMode::Stretch),
        "start" | "flex-start" => Some(AlignMode::Start),
        "center" => Some(AlignMode::Center),
        "end" | "flex-end" => Some(AlignMode::End),
        "baseline" | "first baseline" => Some(AlignMode::Baseline),
        "last baseline" => Some(AlignMode::LastBaseline),
        _ => None,
    }
}

pub(super) fn parse_justify(val: &str) -> Option<JustifyMode> {
    match val {
        "start" | "flex-start" => Some(JustifyMode::Start),
        "center" => Some(JustifyMode::Center),
        "end" | "flex-end" => Some(JustifyMode::End),
        "space-between" => Some(JustifyMode::SpaceBetween),
        "space-around" => Some(JustifyMode::SpaceAround),
        "space-evenly" => Some(JustifyMode::SpaceEvenly),
        _ => None,
    }
}
