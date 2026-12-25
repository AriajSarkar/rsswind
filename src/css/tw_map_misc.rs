//! Font, cursor, transition, border-shorthand, and diagnostic helpers for `tw_map`.

use std::collections::BTreeMap;

use crate::ir::{
    BorderSide, Color, ComputedStyle, CornerRadii, CursorKind, Diagnostic, DiagnosticSeverity,
    LineStyle, TextOverflow, TransitionSpec,
};

use super::color::parse_color_with_vars;
use super::effects_parse::split_top_level_ws;
use super::units::{UnitContext, parse_length, parse_time_ms};

pub(super) fn parse_font_weight(val: &str) -> Option<u16> {
    match val {
        "normal" => Some(400),
        "bold" => Some(700),
        _ => val.parse::<u16>().ok().filter(|w| (1..=1000).contains(w)),
    }
}

pub(super) fn parse_cursor(val: &str) -> Option<CursorKind> {
    match val {
        "default" | "auto" => Some(CursorKind::Default),
        "pointer" => Some(CursorKind::Pointer),
        "text" => Some(CursorKind::Text),
        "not-allowed" => Some(CursorKind::NotAllowed),
        "grab" => Some(CursorKind::Grab),
        "grabbing" => Some(CursorKind::Grabbing),
        "ew-resize" => Some(CursorKind::EwResize),
        "ns-resize" => Some(CursorKind::NsResize),
        _ => None,
    }
}

pub(super) fn parse_transitions(val: &str) -> Result<Vec<TransitionSpec>, &'static str> {
    if val == "none" {
        return Ok(Vec::new());
    }
    let mut specs = Vec::new();
    for item in val.split(',') {
        let toks = split_top_level_ws(item);
        let property = (*toks.first().ok_or("empty transition")?).to_owned();
        let duration_ms = toks.get(1).and_then(|t| parse_time_ms(t)).unwrap_or(150.0);
        let timing = toks.get(2).copied().unwrap_or("ease").to_owned();
        let delay_ms = toks.get(3).and_then(|t| parse_time_ms(t)).unwrap_or(0.0);
        specs.push(TransitionSpec {
            property,
            duration_ms,
            delay_ms,
            timing,
        });
    }
    Ok(specs)
}

pub(super) fn apply_transition_duration(
    style: &mut ComputedStyle,
    val: &str,
) -> Result<(), &'static str> {
    let ms = parse_time_ms(val).ok_or("invalid transition-duration")?;
    if style.transitions.is_empty() {
        style.transitions.push(TransitionSpec {
            property: "all".to_owned(),
            duration_ms: ms,
            delay_ms: 0.0,
            timing: "ease".to_owned(),
        });
    } else {
        for tr in &mut style.transitions {
            tr.duration_ms = ms;
        }
    }
    Ok(())
}

pub(super) fn parse_border_side(
    val: &str,
    cur: Color,
    vars: &BTreeMap<String, String>,
    ctx: UnitContext,
) -> Result<(BorderSide, bool), &'static str> {
    if val == "none" {
        return Ok((BorderSide::default(), true));
    }
    let mut side = BorderSide {
        width: 0.0,
        color: cur,
        style: LineStyle::Solid,
    };
    let mut has_color = false;
    for tok in split_top_level_ws(val) {
        if let Some(st) = parse_line_style(tok) {
            side.style = st;
        } else if let Some(w) = parse_length(tok, ctx) {
            side.width = w;
        } else if let Some(c) = parse_color_with_vars(tok, cur, vars) {
            side.color = c;
            has_color = true;
        } else {
            return Err("invalid border shorthand");
        }
    }
    Ok((side, has_color))
}

pub(super) fn parse_radii(val: &str, ctx: UnitContext) -> Option<CornerRadii> {
    let p = |s: &str| parse_length(s, ctx);
    match split_top_level_ws(val).as_slice() {
        [a] => Some(CornerRadii::all(p(a)?)),
        [tl, tr] => Some(CornerRadii {
            top_left: p(tl)?,
            top_right: p(tr)?,
            bottom_right: p(tl)?,
            bottom_left: p(tr)?,
        }),
        [tl, tr, br, bl] => Some(CornerRadii {
            top_left: p(tl)?,
            top_right: p(tr)?,
            bottom_right: p(br)?,
            bottom_left: p(bl)?,
        }),
        _ => None,
    }
}

pub(super) fn parse_line_style(val: &str) -> Option<LineStyle> {
    match val {
        "none" | "hidden" => Some(LineStyle::None),
        "solid" => Some(LineStyle::Solid),
        "dashed" => Some(LineStyle::Dashed),
        "dotted" => Some(LineStyle::Dotted),
        _ => None,
    }
}

pub(super) fn push_unsupported(out: &mut Vec<Diagnostic>, prop: &str, val: &str, msg: &str) {
    out.push(Diagnostic {
        severity: DiagnosticSeverity::Unsupported,
        property: prop.to_owned(),
        value: val.to_owned(),
        message: msg.to_owned(),
    });
}

pub(super) fn decl_apply_rank(prop: &str) -> u8 {
    match prop {
        "font-size" => 0,
        "color" => 1,
        "border" | "border-width" | "border-style" | "border-color" | "overflow" | "padding"
        | "margin" | "inset" | "gap" | "outline" | "transition" | "background" => 2,
        _ => 3,
    }
}

pub(super) fn inherit_from_parent(parent: Option<&ComputedStyle>) -> ComputedStyle {
    let mut style = ComputedStyle::default();
    if let Some(p) = parent {
        style.text = p.text.clone();
        style.text.text_overflow = TextOverflow::Clip;
        style.text_aa = p.text_aa;
        style.cursor = p.cursor;
        style.user_select_none = p.user_select_none;
        style.pointer_events_none = p.pointer_events_none;
    }
    style
}
