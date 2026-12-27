//! Scroll, overscroll, snap, resize, sr-only, and grid-auto/end CSS property mappers.

use std::collections::BTreeMap;

use crate::ir::{
    BoxShadow, ComputedStyle, ObjectFit, OverscrollBehavior, ResizeMode, ScrollBehavior,
    ScrollSnapAlign, ScrollSnapType, Visibility,
};

use super::tw_map_edge::apply_padding_edge;
use super::tw_map_ext::{parse_grid_tracks, parse_position_pair};
use super::units::UnitContext;

/// Converts Tailwind `--tw-ring-*` custom properties into [`crate::ir::RingSpec`] and fallback shadows.
pub fn apply_tw_ring(style: &mut ComputedStyle, vars: &BTreeMap<String, String>, ctx: UnitContext) {
    let Some(ring) = super::tw_map_phase8::build_ring_spec(style, vars, ctx) else {
        return;
    };
    style.ring = Some(ring);
    if ring.offset_width > 0.0 {
        style.box_shadows.push(BoxShadow {
            offset_x: 0.0,
            offset_y: 0.0,
            blur: 0.0,
            spread: ring.offset_width,
            color: ring.offset_color,
            inset: ring.inset,
        });
    }
    style.box_shadows.push(BoxShadow {
        offset_x: 0.0,
        offset_y: 0.0,
        blur: 0.0,
        spread: ring.offset_width + ring.width,
        color: ring.color,
        inset: ring.inset,
    });
}

pub(super) fn apply_box_and_text_fx(
    style: &mut ComputedStyle,
    prop: &str,
    val: &str,
) -> Result<bool, &'static str> {
    match prop {
        "object-fit" => {
            style.object_fit = match val {
                "fill" => ObjectFit::Fill,
                "contain" => ObjectFit::Contain,
                "cover" => ObjectFit::Cover,
                "none" => ObjectFit::None,
                "scale-down" => ObjectFit::ScaleDown,
                _ => return Err("invalid object-fit"),
            };
        }
        "object-position" => {
            style.object_position = parse_position_pair(val).ok_or("invalid object-position")?;
        }
        "transform-origin" => {
            let [ox, oy] = parse_position_pair(val).ok_or("invalid transform-origin")?;
            style.transform.origin_x = ox;
            style.transform.origin_y = oy;
        }
        "visibility" => {
            style.visibility = match val {
                "visible" => Visibility::Visible,
                "hidden" => Visibility::Hidden,
                "collapse" => Visibility::Collapse,
                _ => return Err("invalid visibility"),
            };
        }
        "mix-blend-mode" => {
            style.mix_blend_mode =
                super::tw_map_phase8::parse_blend_mode(val).ok_or("invalid mix-blend-mode")?;
        }
        _ => return Ok(false),
    }
    Ok(true)
}

pub(super) fn apply_scroll_or_grid_ext(
    style: &mut ComputedStyle,
    prop: &str,
    val: &str,
    ctx: UnitContext,
    rtl: bool,
) -> Result<bool, &'static str> {
    match prop {
        "overscroll-behavior" => {
            let m = parse_overscroll(val).ok_or("invalid overscroll-behavior")?;
            style.overscroll_x = m;
            style.overscroll_y = m;
        }
        "overscroll-behavior-x" => {
            style.overscroll_x = parse_overscroll(val).ok_or("invalid overscroll-behavior-x")?;
        }
        "overscroll-behavior-y" => {
            style.overscroll_y = parse_overscroll(val).ok_or("invalid overscroll-behavior-y")?;
        }
        "scroll-behavior" => {
            style.scroll_behavior = match val {
                "auto" => ScrollBehavior::Auto,
                "smooth" => ScrollBehavior::Smooth,
                _ => return Err("invalid scroll-behavior"),
            };
        }
        "scroll-snap-type" => {
            style.scroll_snap_type = parse_snap_type(val).ok_or("invalid scroll-snap-type")?;
        }
        "scroll-snap-align" => {
            style.scroll_snap_align = match val {
                "none" => ScrollSnapAlign::None,
                "start" => ScrollSnapAlign::Start,
                "end" => ScrollSnapAlign::End,
                "center" => ScrollSnapAlign::Center,
                _ => return Err("invalid scroll-snap-align"),
            };
        }
        "resize" => {
            style.resize = match val {
                "none" => ResizeMode::None,
                "horizontal" => ResizeMode::Horizontal,
                "vertical" => ResizeMode::Vertical,
                "both" => ResizeMode::Both,
                _ => return Err("invalid resize"),
            };
        }
        "clip" | "clip-path" => {
            let compact = val.replace(' ', "").to_ascii_lowercase();
            style.sr_only = compact == "rect(0,0,0,0)"
                || compact == "rect(0px,0px,0px,0px)"
                || compact == "inset(50%)";
        }
        "grid-auto-columns" => {
            style.grid_auto_columns =
                parse_grid_tracks(val, ctx).ok_or("invalid grid-auto-columns")?;
        }
        "grid-auto-rows" => {
            style.grid_auto_rows = parse_grid_tracks(val, ctx).ok_or("invalid grid-auto-rows")?;
        }
        "grid-column-end" => {
            style.grid_column.end = (val != "auto")
                .then(|| val.parse::<i16>().map_err(|_| "invalid grid line"))
                .transpose()?;
        }
        "grid-row-end" => {
            style.grid_row.end = (val != "auto")
                .then(|| val.parse::<i16>().map_err(|_| "invalid grid line"))
                .transpose()?;
        }
        p if p.starts_with("scroll-padding") => {
            return apply_padding_edge(&mut style.scroll_padding, &p[14..], val, ctx, rtl);
        }
        p if p.starts_with("scroll-margin") => {
            return apply_padding_edge(&mut style.scroll_margin, &p[13..], val, ctx, rtl);
        }
        _ => return Ok(false),
    }
    Ok(true)
}

fn parse_overscroll(val: &str) -> Option<OverscrollBehavior> {
    match val {
        "auto" => Some(OverscrollBehavior::Auto),
        "contain" => Some(OverscrollBehavior::Contain),
        "none" => Some(OverscrollBehavior::None),
        _ => None,
    }
}

fn parse_snap_type(val: &str) -> Option<ScrollSnapType> {
    let toks: Vec<&str> = val.split_whitespace().collect();
    match toks.as_slice() {
        ["none"] => Some(ScrollSnapType::None),
        ["x"] | ["x", "proximity"] => Some(ScrollSnapType::XProximity),
        ["x", "mandatory"] => Some(ScrollSnapType::XMandatory),
        ["y"] | ["y", "proximity"] => Some(ScrollSnapType::YProximity),
        ["y", "mandatory"] => Some(ScrollSnapType::YMandatory),
        ["both"] | ["both", "proximity"] => Some(ScrollSnapType::BothProximity),
        ["both", "mandatory"] => Some(ScrollSnapType::BothMandatory),
        _ => None,
    }
}
