//! Layout, sizing, logical spacing, scrollbar, zoom, and dimension helpers for Tailwind v4.3.5.

use super::tw_expand::unwrap_arbitrary;
use super::tw_expand_space::{expand_transform_util, parse_tw_dim};
use super::tw_expand_visual::resolve_tw_color;

pub(super) fn expand_layout_decl(core: &str) -> Option<String> {
    let fixed = match core {
        "flex" | "inline-flex" => "display: flex;",
        "grid" => "display: grid;",
        "inline-grid" => "display: inline-grid;",
        "block" => "display: block;",
        "inline" => "display: inline;",
        "inline-block" => "display: inline-block;",
        "table" => "display: table;",
        "table-row" => "display: table-row;",
        "table-cell" => "display: table-cell;",
        "table-fixed" => "table-layout: fixed;",
        "border-collapse" => "border-collapse: collapse;",
        "hidden" => "display: none;",
        "visible" => "visibility: visible;",
        "invisible" => "visibility: hidden;",
        "collapse" => "visibility: collapse;",
        "sr-only" => {
            "position: absolute; width: 1px; height: 1px; overflow: hidden; clip: rect(0, 0, 0, 0); white-space: nowrap;"
        }
        "not-sr-only" => {
            "position: static; width: auto; height: auto; overflow: visible; clip: auto; white-space: normal;"
        }
        "@container" => "container-type: inline-size;",
        "select-none" => "user-select: none;",
        "select-text" => "user-select: text;",
        "select-all" => "user-select: all;",
        "select-auto" => "user-select: auto;",
        "pointer-events-none" => "pointer-events: none;",
        "pointer-events-auto" => "pointer-events: auto;",
        "resize-none" => "resize: none;",
        "resize-x" => "resize: horizontal;",
        "resize-y" => "resize: vertical;",
        "resize" => "resize: both;",
        "scroll-auto" => "scroll-behavior: auto;",
        "scroll-smooth" => "scroll-behavior: smooth;",
        "overscroll-auto" => "overscroll-behavior: auto;",
        "overscroll-contain" => "overscroll-behavior: contain;",
        "overscroll-none" => "overscroll-behavior: none;",
        "overscroll-x-auto" => "overscroll-behavior-x: auto;",
        "overscroll-x-contain" => "overscroll-behavior-x: contain;",
        "overscroll-x-none" => "overscroll-behavior-x: none;",
        "overscroll-y-auto" => "overscroll-behavior-y: auto;",
        "overscroll-y-contain" => "overscroll-behavior-y: contain;",
        "overscroll-y-none" => "overscroll-behavior-y: none;",
        "snap-none" => "scroll-snap-type: none;",
        "snap-x" => "scroll-snap-type: x proximity;",
        "snap-y" => "scroll-snap-type: y proximity;",
        "snap-both" => "scroll-snap-type: both proximity;",
        "snap-start" => "scroll-snap-align: start;",
        "snap-end" => "scroll-snap-align: end;",
        "snap-center" => "scroll-snap-align: center;",
        "snap-align-none" => "scroll-snap-align: none;",
        "scheme-light" => "color-scheme: light;",
        "scheme-dark" => "color-scheme: dark;",
        "scheme-light-dark" => "color-scheme: light dark;",
        "scheme-normal" => "color-scheme: normal;",
        "object-contain" => "object-fit: contain;",
        "object-cover" => "object-fit: cover;",
        "object-fill" => "object-fit: fill;",
        "object-none" => "object-fit: none;",
        "object-scale-down" => "object-fit: scale-down;",
        "object-center" => "object-position: center;",
        "object-top" => "object-position: top;",
        "object-bottom" => "object-position: bottom;",
        "object-left" => "object-position: left;",
        "object-right" => "object-position: right;",
        "object-top-left" => "object-position: left top;",
        "object-top-right" => "object-position: right top;",
        "object-bottom-left" => "object-position: left bottom;",
        "object-bottom-right" => "object-position: right bottom;",
        "align-top" => "vertical-align: top;",
        "align-middle" => "vertical-align: middle;",
        "align-bottom" => "vertical-align: bottom;",
        "flex-row" => "flex-direction: row;",
        "flex-row-reverse" => "flex-direction: row-reverse;",
        "flex-col" => "flex-direction: column;",
        "flex-col-reverse" => "flex-direction: column-reverse;",
        "flex-wrap" => "flex-wrap: wrap;",
        "flex-wrap-reverse" => "flex-wrap: wrap-reverse;",
        "flex-nowrap" => "flex-wrap: nowrap;",
        "flex-1" => "flex: 1 1 0%;",
        "flex-auto" => "flex: 1 1 auto;",
        "flex-initial" => "flex: 0 1 auto;",
        "flex-none" => "flex: none;",
        "grow" => "flex-grow: 1;",
        "grow-0" => "flex-grow: 0;",
        "shrink" => "flex-shrink: 1;",
        "shrink-0" => "flex-shrink: 0;",
        _ => return expand_align_or_misc(core),
    };
    Some(fixed.to_owned())
}

fn expand_align_or_misc(core: &str) -> Option<String> {
    let fixed = match core {
        "items-start" => "align-items: flex-start;",
        "items-center" => "align-items: center;",
        "items-end" => "align-items: flex-end;",
        "items-stretch" => "align-items: stretch;",
        "items-baseline" => "align-items: baseline;",
        "items-baseline-last" => "align-items: last baseline;",
        "self-auto" => "align-self: auto;",
        "self-start" => "align-self: flex-start;",
        "self-center" => "align-self: center;",
        "self-end" => "align-self: flex-end;",
        "self-stretch" => "align-self: stretch;",
        "self-baseline" => "align-self: baseline;",
        "self-baseline-last" => "align-self: last baseline;",
        "justify-start" => "justify-content: flex-start;",
        "justify-center" => "justify-content: center;",
        "justify-end" => "justify-content: flex-end;",
        "justify-between" => "justify-content: space-between;",
        "justify-around" => "justify-content: space-around;",
        "justify-evenly" => "justify-content: space-evenly;",
        "justify-stretch" | "justify-normal" => "justify-content: start;",
        "content-start" => "align-content: flex-start;",
        "content-center" => "align-content: center;",
        "content-end" => "align-content: flex-end;",
        "content-between" => "align-content: space-between;",
        "content-around" => "align-content: space-around;",
        "content-evenly" => "align-content: space-evenly;",
        "justify-self-auto" => "justify-self: auto;",
        "justify-self-start" => "justify-self: start;",
        "justify-self-center" => "justify-self: center;",
        "justify-self-end" => "justify-self: end;",
        "justify-self-stretch" => "justify-self: stretch;",
        "justify-items-start" => "justify-items: start;",
        "justify-items-center" => "justify-items: center;",
        "justify-items-end" => "justify-items: end;",
        "justify-items-stretch" | "justify-items-normal" => "justify-items: stretch;",
        _ => return super::tw_expand_box::expand_box_and_place(core),
    };
    Some(fixed.to_owned())
}

pub(super) fn expand_layout_prefix(core: &str) -> Option<String> {
    if let Some(cols) = core.strip_prefix("grid-cols-") {
        let val = if cols == "subgrid" || cols == "none" {
            cols.to_owned()
        } else if let Some(arb) = unwrap_arbitrary(cols) {
            arb.replace('_', " ")
        } else {
            format!("repeat({}, minmax(0, 1fr))", cols.parse::<u32>().ok()?)
        };
        return Some(format!("grid-template-columns: {val};"));
    }
    if let Some(rows) = core.strip_prefix("grid-rows-") {
        let val = if rows == "subgrid" || rows == "none" {
            rows.to_owned()
        } else if let Some(arb) = unwrap_arbitrary(rows) {
            arb.replace('_', " ")
        } else {
            format!("repeat({}, minmax(0, 1fr))", rows.parse::<u32>().ok()?)
        };
        return Some(format!("grid-template-rows: {val};"));
    }
    for (p, css) in [("auto-cols-", "grid-auto-columns"), ("auto-rows-", "grid-auto-rows")] {
        if let Some(t) = core.strip_prefix(p) {
            let v = match t {
                "auto" => "auto".to_owned(),
                "min" => "min-content".to_owned(),
                "max" => "max-content".to_owned(),
                "fr" => "minmax(0, 1fr)".to_owned(),
                _ => unwrap_arbitrary(t)?.replace('_', " "),
            };
            return Some(format!("{css}: {v};"));
        }
    }
    if let Some(a) = core.strip_prefix("aspect-") {
        return Some(format!("aspect-ratio: {};", unwrap_arbitrary(a).unwrap_or(a)));
    }
    if let Some(g) = core.strip_prefix("grow-") {
        return Some(format!("flex-grow: {};", unwrap_arbitrary(g).unwrap_or(g)));
    }
    if let Some(s) = core.strip_prefix("shrink-") {
        return Some(format!("flex-shrink: {};", unwrap_arbitrary(s).unwrap_or(s)));
    }
    if let Some(span) = core.strip_prefix("col-span-") {
        return Some(format!("grid-column: span {span} / span {span};"));
    }
    if let Some(span) = core.strip_prefix("row-span-") {
        return Some(format!("grid-row: span {span} / span {span};"));
    }
    if let Some(st) = core.strip_prefix("col-start-") {
        return Some(format!("grid-column-start: {st};"));
    }
    if let Some(st) = core.strip_prefix("row-start-") {
        return Some(format!("grid-row-start: {st};"));
    }
    if let Some(e) = core.strip_prefix("col-end-") {
        return Some(format!("grid-column-end: {e};"));
    }
    if let Some(e) = core.strip_prefix("row-end-") {
        return Some(format!("grid-row-end: {e};"));
    }
    let (neg, rest) = core.strip_prefix('-').map_or((false, core), |s| (true, s));
    let sign = if neg {
        "-"
    } else {
        ""
    };
    if let Some(ord) = rest.strip_prefix("order-") {
        let n = unwrap_arbitrary(ord).unwrap_or(ord);
        return Some(format!("order: {sign}{n};"));
    }
    if let Some(z) = rest.strip_prefix("z-") {
        return Some(format!("z-index: {sign}{};", unwrap_arbitrary(z).unwrap_or(z)));
    }
    if neg {
        return expand_transform_util(core);
    }
    if let Some(b) = core.strip_prefix("basis-") {
        return Some(format!("flex-basis: {};", parse_tw_dim(b, false)?));
    }
    if let Some(z) = core.strip_prefix("zoom-") {
        let pct = z.parse::<f32>().ok()?;
        return Some(format!("zoom: {pct}%;"));
    }
    if let Some(name) = core.strip_prefix("@container/")
        && !name.is_empty()
    {
        return Some(format!("container-type: inline-size; container-name: {name};"));
    }
    if let Some(v) = core.strip_prefix("scrollbar-thumb-") {
        return Some(format!("scrollbar-color: {} transparent;", resolve_tw_color(v)));
    }
    if let Some(v) = core.strip_prefix("scrollbar-track-") {
        return Some(format!("scrollbar-color: auto {};", resolve_tw_color(v)));
    }
    expand_transform_util(core)
}
