//! Layout, sizing, position, overflow, scrollbar, and zoom declaration mapping.

use std::collections::BTreeMap;

use crate::ir::{
    AlignMode, BoxSizing, ComputedStyle, ContainerType, DisplayMode, FlexDirection, JustifyMode,
    OverflowMode, PositionMode, ScrollbarWidth,
};

use super::color::parse_color_with_vars;
use super::effects_parse::split_top_level_ws;
use super::tw_map_box::{apply_spacing_or_inset, parse_length_or_pct_opt};
use super::units::{UnitContext, parse_length, parse_number};

/// Attempts to apply a layout/spacing/logical/overflow/scrollbar declaration.
/// Returns `Ok(true)` if handled, `Ok(false)` if unknown, `Err(msg)` if invalid value.
pub(super) fn apply_layout_decl(
    style: &mut ComputedStyle,
    prop: &str,
    val: &str,
    vars: &BTreeMap<String, String>,
    ctx: UnitContext,
    rtl: bool,
) -> Result<bool, &'static str> {
    match prop {
        "display" => style.display = parse_display(val).ok_or("invalid display")?,
        "flex-direction" => style.flex_direction = parse_flex_dir(val).ok_or("invalid flex-dir")?,
        "flex-wrap" => style.flex_wrap = matches!(val, "wrap" | "wrap-reverse"),
        "flex-grow" => style.flex_grow = parse_number(val).ok_or("invalid flex-grow")?,
        "flex-shrink" => style.flex_shrink = parse_number(val).ok_or("invalid flex-shrink")?,
        "flex" => apply_flex_shorthand(style, val)?,
        "align-items" => style.align_items = parse_align(val).ok_or("invalid align-items")?,
        "justify-content" => {
            style.justify_content = parse_justify(val).ok_or("invalid justify-content")?;
        }
        "grid-template-columns" => {
            style.grid_columns = parse_grid_cols(val).ok_or("invalid grid-template-columns")?;
        }
        "gap" => {
            let parts = split_top_level_ws(val);
            let y = parse_length(parts.first().copied().unwrap_or(""), ctx).ok_or("invalid gap")?;
            let x = parts.get(1).map_or(Ok(y), |s| parse_length(s, ctx).ok_or("invalid gap"))?;
            style.gap = [x, y];
        }
        "row-gap" => style.gap[1] = parse_length(val, ctx).ok_or("invalid row-gap")?,
        "column-gap" => style.gap[0] = parse_length(val, ctx).ok_or("invalid column-gap")?,
        "box-sizing" => {
            style.box_sizing = match val {
                "border-box" => BoxSizing::BorderBox,
                "content-box" => BoxSizing::ContentBox,
                _ => return Err("invalid box-sizing"),
            };
        }
        "width" | "inline-size" => {
            (style.width, style.width_pct) = parse_length_or_pct_opt(val, ctx)?;
        }
        "height" | "block-size" => {
            (style.height, style.height_pct) = parse_length_or_pct_opt(val, ctx)?;
        }
        "min-width" | "min-inline-size" => {
            (style.min_width, style.min_width_pct) = parse_length_or_pct_opt(val, ctx)?;
        }
        "min-height" | "min-block-size" => {
            (style.min_height, style.min_height_pct) = parse_length_or_pct_opt(val, ctx)?;
        }
        "max-width" | "max-inline-size" => {
            (style.max_width, style.max_width_pct) = parse_length_or_pct_opt(val, ctx)?;
        }
        "max-height" | "max-block-size" => {
            (style.max_height, style.max_height_pct) = parse_length_or_pct_opt(val, ctx)?;
        }
        "aspect-ratio" => style.aspect_ratio = parse_aspect(val)?,
        "position" => style.position = parse_position(val).ok_or("invalid position")?,
        "z-index" => {
            style.z_index = if val == "auto" {
                None
            } else {
                Some(val.parse::<i32>().map_err(|_| "invalid z-index")?)
            };
        }
        "isolation" => style.isolate = val == "isolate",
        "container-type" => {
            style.container_type = parse_container_type(val).ok_or("invalid container-type")?;
        }
        "container-name" => style.container_names = parse_container_names(val),
        "container" => apply_container_shorthand(style, val)?,
        "overflow" => {
            let m = parse_overflow(val).ok_or("invalid overflow")?;
            style.overflow_x = m;
            style.overflow_y = m;
        }
        "overflow-x" => style.overflow_x = parse_overflow(val).ok_or("invalid overflow-x")?,
        "overflow-y" => style.overflow_y = parse_overflow(val).ok_or("invalid overflow-y")?,
        "scrollbar-width" => {
            style.scrollbar.width = match val {
                "auto" => ScrollbarWidth::Auto,
                "thin" => ScrollbarWidth::Thin,
                "none" => ScrollbarWidth::None,
                _ => return Err("invalid scrollbar-width"),
            };
        }
        "scrollbar-color" => apply_scrollbar_color(style, val, vars)?,
        "scrollbar-gutter" => {
            style.scrollbar.gutter_stable = val.split_whitespace().any(|t| t == "stable");
        }
        "zoom" => {
            let z = if let Some(p) = val.strip_suffix('%') {
                parse_number(p).ok_or("invalid zoom")? / 100.0
            } else {
                parse_number(val).ok_or("invalid zoom")?
            };
            if z <= 0.0 {
                return Err("zoom must be positive");
            }
            style.zoom = z;
        }
        _ => return apply_spacing_or_inset(style, prop, val, ctx, rtl),
    }
    Ok(true)
}

fn apply_scrollbar_color(
    style: &mut ComputedStyle,
    val: &str,
    vars: &BTreeMap<String, String>,
) -> Result<(), &'static str> {
    if val == "auto" {
        style.scrollbar.thumb_color = None;
        style.scrollbar.track_color = None;
        return Ok(());
    }
    let toks = split_top_level_ws(val);
    if toks.len() != 2 {
        return Err("scrollbar-color requires thumb and track");
    }
    let cur = style.text.color;
    style.scrollbar.thumb_color =
        Some(parse_color_with_vars(toks[0], cur, vars).ok_or("invalid scrollbar thumb color")?);
    style.scrollbar.track_color =
        Some(parse_color_with_vars(toks[1], cur, vars).ok_or("invalid scrollbar track color")?);
    Ok(())
}

fn apply_flex_shorthand(style: &mut ComputedStyle, val: &str) -> Result<(), &'static str> {
    match val {
        "none" => {
            style.flex_grow = 0.0;
            style.flex_shrink = 0.0;
        }
        "auto" | "1" => {
            style.flex_grow = 1.0;
            style.flex_shrink = 1.0;
        }
        _ => {
            let toks = split_top_level_ws(val);
            style.flex_grow = parse_number(toks.first().copied().unwrap_or("")).ok_or("invalid")?;
            if let Some(s) = toks.get(1) {
                style.flex_shrink = parse_number(s).ok_or("invalid flex-shrink")?;
            }
        }
    }
    Ok(())
}

fn parse_aspect(val: &str) -> Result<Option<f32>, &'static str> {
    if val == "auto" {
        return Ok(None);
    }
    if let Some((w, h)) = val.split_once('/') {
        let a = parse_number(w).ok_or("invalid aspect-ratio")?;
        let b = parse_number(h).ok_or("invalid aspect-ratio")?;
        if b.abs() <= f32::EPSILON {
            return Err("aspect-ratio denominator is zero");
        }
        return Ok(Some(a / b));
    }
    parse_number(val).map(Some).ok_or("invalid aspect-ratio")
}

fn parse_grid_cols(val: &str) -> Option<u16> {
    if let Some(rest) = val.strip_prefix("repeat(").and_then(|s| s.strip_suffix(')')) {
        let (count, _) = rest.split_once(',')?;
        return count.trim().parse::<u16>().ok();
    }
    let cols = split_top_level_ws(val).len();
    (cols > 0).then(|| u16::try_from(cols).ok()).flatten()
}

fn parse_display(val: &str) -> Option<DisplayMode> {
    match val {
        "block" | "inline-block" | "inline" | "table" | "table-row" | "table-cell" => {
            Some(DisplayMode::Block)
        }
        "flex" | "inline-flex" => Some(DisplayMode::Flex),
        "grid" | "inline-grid" => Some(DisplayMode::Grid),
        "none" => Some(DisplayMode::None),
        _ => None,
    }
}

fn parse_flex_dir(val: &str) -> Option<FlexDirection> {
    match val {
        "row" => Some(FlexDirection::Row),
        "column" => Some(FlexDirection::Column),
        "row-reverse" => Some(FlexDirection::RowReverse),
        "column-reverse" => Some(FlexDirection::ColumnReverse),
        _ => None,
    }
}

fn parse_align(val: &str) -> Option<AlignMode> {
    match val {
        "stretch" => Some(AlignMode::Stretch),
        "start" | "flex-start" => Some(AlignMode::Start),
        "center" => Some(AlignMode::Center),
        "end" | "flex-end" => Some(AlignMode::End),
        "baseline" => Some(AlignMode::Baseline),
        _ => None,
    }
}

fn parse_justify(val: &str) -> Option<JustifyMode> {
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

fn parse_position(val: &str) -> Option<PositionMode> {
    match val {
        "static" => Some(PositionMode::Static),
        "relative" => Some(PositionMode::Relative),
        "absolute" => Some(PositionMode::Absolute),
        "fixed" => Some(PositionMode::Fixed),
        "sticky" => Some(PositionMode::Sticky),
        _ => None,
    }
}

fn parse_overflow(val: &str) -> Option<OverflowMode> {
    match val {
        "visible" => Some(OverflowMode::Visible),
        "hidden" => Some(OverflowMode::Hidden),
        "scroll" => Some(OverflowMode::Scroll),
        "auto" => Some(OverflowMode::Auto),
        "clip" => Some(OverflowMode::Clip),
        _ => None,
    }
}

fn parse_container_type(val: &str) -> Option<ContainerType> {
    match val.trim() {
        "normal" => Some(ContainerType::Normal),
        "inline-size" => Some(ContainerType::InlineSize),
        "size" => Some(ContainerType::Size),
        _ => None,
    }
}

fn parse_container_names(val: &str) -> Vec<String> {
    let trimmed = val.trim();
    if trimmed.eq_ignore_ascii_case("none") {
        return Vec::new();
    }
    trimmed.split_whitespace().map(str::to_owned).collect()
}

fn apply_container_shorthand(style: &mut ComputedStyle, val: &str) -> Result<(), &'static str> {
    let (name_part, type_part) = match val.split_once('/') {
        Some((n, t)) => (n, Some(t)),
        None => (val, None),
    };
    style.container_names = parse_container_names(name_part);
    style.container_type = match type_part {
        Some(t) => parse_container_type(t).ok_or("invalid container-type")?,
        None => ContainerType::Normal,
    };
    Ok(())
}
