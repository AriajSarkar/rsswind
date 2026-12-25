//! Layout, sizing, logical spacing, scrollbar, zoom, and dimension helpers for Tailwind v4.3.5.

use super::tw_expand::unwrap_arbitrary;
use super::tw_expand_visual::resolve_tw_color;

pub(super) fn expand_layout_decl(core: &str) -> Option<String> {
    let fixed = match core {
        "flex" | "inline-flex" => "display: flex;",
        "grid" => "display: grid;",
        "block" => "display: block;",
        "inline" => "display: inline;",
        "inline-block" => "display: inline-block;",
        "table" => "display: table;",
        "table-row" => "display: table-row;",
        "table-cell" => "display: table-cell;",
        "table-fixed" => "table-layout: fixed;",
        "border-collapse" => "border-collapse: collapse;",
        "hidden" => "display: none;",
        "@container" => "container-type: inline-size;",
        "select-none" => "user-select: none;",
        "select-text" => "user-select: text;",
        "pointer-events-none" => "pointer-events: none;",
        "pointer-events-auto" => "pointer-events: auto;",
        "object-contain" => "object-fit: contain;",
        "object-cover" => "object-fit: cover;",
        "object-fill" => "object-fit: fill;",
        "align-top" => "vertical-align: top;",
        "align-middle" => "vertical-align: middle;",
        "align-bottom" => "vertical-align: bottom;",
        "flex-row" => "flex-direction: row;",
        "flex-col" => "flex-direction: column;",
        "flex-wrap" => "flex-wrap: wrap;",
        "flex-nowrap" => "flex-wrap: nowrap;",
        "flex-1" => "flex: 1 1 0%;",
        "grow" => "flex-grow: 1;",
        "grow-0" => "flex-grow: 0;",
        "shrink" => "flex-shrink: 1;",
        "shrink-0" => "flex-shrink: 0;",
        "items-start" => "align-items: flex-start;",
        "items-center" => "align-items: center;",
        "items-end" => "align-items: flex-end;",
        "items-stretch" => "align-items: stretch;",
        "justify-start" => "justify-content: flex-start;",
        "justify-center" => "justify-content: center;",
        "justify-end" => "justify-content: flex-end;",
        "justify-between" => "justify-content: space-between;",
        "justify-around" => "justify-content: space-around;",
        "relative" => "position: relative;",
        "absolute" => "position: absolute;",
        "fixed" => "position: fixed;",
        "sticky" => "position: sticky;",
        "isolate" => "isolation: isolate;",
        "box-border" => "box-sizing: border-box;",
        "box-content" => "box-sizing: content-box;",
        "overflow-hidden" => "overflow: hidden;",
        "overflow-auto" => "overflow: auto;",
        "overflow-scroll" => "overflow: scroll;",
        "overflow-visible" => "overflow: visible;",
        "overflow-x-hidden" => "overflow-x: hidden;",
        "overflow-x-auto" => "overflow-x: auto;",
        "overflow-y-hidden" => "overflow-y: hidden;",
        "overflow-y-auto" => "overflow-y: auto;",
        "overflow-y-scroll" => "overflow-y: scroll;",
        "scrollbar-auto" => "scrollbar-width: auto;",
        "scrollbar-thin" => "scrollbar-width: thin;",
        "scrollbar-none" => "scrollbar-width: none;",
        "scrollbar-gutter-stable" => "scrollbar-gutter: stable;",
        "aspect-square" => "aspect-ratio: 1 / 1;",
        "aspect-video" => "aspect-ratio: 16 / 9;",
        "cursor-default" => "cursor: default;",
        "cursor-pointer" => "cursor: pointer;",
        "cursor-text" => "cursor: text;",
        "cursor-not-allowed" => "cursor: not-allowed;",
        "cursor-grab" => "cursor: grab;",
        "cursor-grabbing" => "cursor: grabbing;",
        "cursor-ew-resize" => "cursor: ew-resize;",
        "cursor-ns-resize" => "cursor: ns-resize;",
        _ => return expand_layout_prefix(core),
    };
    Some(fixed.to_owned())
}

fn expand_layout_prefix(core: &str) -> Option<String> {
    if let Some(cols) = core.strip_prefix("grid-cols-") {
        let val = if let Some(arb) = unwrap_arbitrary(cols) {
            arb.replace('_', " ")
        } else {
            format!("repeat({}, minmax(0, 1fr))", cols.parse::<u32>().ok()?)
        };
        return Some(format!("grid-template-columns: {val};"));
    }
    if let Some(z) = core.strip_prefix("z-") {
        return Some(format!("z-index: {};", unwrap_arbitrary(z).unwrap_or(z)));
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
        let c = resolve_tw_color(v);
        return Some(format!("scrollbar-color: {c} transparent;"));
    }
    expand_transform_util(core)
}

fn expand_transform_util(core: &str) -> Option<String> {
    let (neg, rest) = core.strip_prefix('-').map_or((false, core), |s| (true, s));
    let sign = if neg {
        "-"
    } else {
        ""
    };
    for (prefix, fn_name, vertical) in
        [("translate-x-", "translateX", false), ("translate-y-", "translateY", true)]
    {
        if let Some(v) = rest.strip_prefix(prefix) {
            let dim = parse_tw_dim(v, vertical)?;
            return Some(format!("transform: {fn_name}({sign}{dim});"));
        }
    }
    if let Some(deg) = rest.strip_prefix("rotate-") {
        let val = unwrap_arbitrary(deg).map_or_else(|| format!("{sign}{deg}deg"), str::to_owned);
        return Some(format!("transform: rotate({val});"));
    }
    for (prefix, fn_name) in [("scale-x-", "scaleX"), ("scale-y-", "scaleY"), ("scale-", "scale")] {
        if let Some(s) = rest.strip_prefix(prefix) {
            let val = if let Some(arb) = unwrap_arbitrary(s) {
                arb.to_owned()
            } else {
                format!("{}", s.parse::<f32>().ok()? / 100.0)
            };
            return Some(format!("transform: {fn_name}({sign}{val});"));
        }
    }
    None
}

pub(super) fn expand_spacing_or_size(core: &str) -> Option<String> {
    const MAP: &[(&str, &str)] = &[
        ("gap-x-", "column-gap"),
        ("gap-y-", "row-gap"),
        ("gap-", "gap"),
        ("pbs-", "padding-block-start"),
        ("pbe-", "padding-block-end"),
        ("mbs-", "margin-block-start"),
        ("mbe-", "margin-block-end"),
        ("px-", "padding-inline"),
        ("py-", "padding-block"),
        ("pt-", "padding-top"),
        ("pr-", "padding-right"),
        ("pb-", "padding-bottom"),
        ("pl-", "padding-left"),
        ("ps-", "padding-inline-start"),
        ("pe-", "padding-inline-end"),
        ("p-", "padding"),
        ("mx-", "margin-inline"),
        ("my-", "margin-block"),
        ("mt-", "margin-top"),
        ("mr-", "margin-right"),
        ("mb-", "margin-bottom"),
        ("ml-", "margin-left"),
        ("ms-", "margin-inline-start"),
        ("me-", "margin-inline-end"),
        ("m-", "margin"),
        ("min-w-", "min-width"),
        ("max-w-", "max-width"),
        ("min-h-", "min-height"),
        ("max-h-", "max-height"),
        ("inline-", "inline-size"),
        ("block-", "block-size"),
        ("w-", "width"),
        ("h-", "height"),
        ("top-", "top"),
        ("right-", "right"),
        ("bottom-", "bottom"),
        ("left-", "left"),
        ("inset-", "inset"),
    ];
    if let Some(sz) = core.strip_prefix("size-") {
        let v = parse_tw_dim(sz, false)?;
        return Some(format!("width: {v}; height: {v};"));
    }
    for &(prefix, prop) in MAP {
        if let Some(rest) = core.strip_prefix(prefix) {
            let is_h = prop.contains("height") || prop == "block-size";
            let v = parse_tw_dim(rest, is_h)?;
            return Some(format!("{prop}: {v};"));
        }
    }
    None
}

pub(super) fn parse_tw_dim(token: &str, vertical: bool) -> Option<String> {
    if let Some(arb) = unwrap_arbitrary(token) {
        return Some(arb.replace('_', " "));
    }
    match token {
        "auto" => return Some("auto".to_owned()),
        "px" => return Some("1px".to_owned()),
        "full" => return Some("100%".to_owned()),
        "screen" => {
            return Some(
                if vertical {
                    "100vh"
                } else {
                    "100vw"
                }
                .to_owned(),
            );
        }
        _ => {}
    }
    if let Some((num, den)) = token.split_once('/') {
        let n = num.parse::<f32>().ok()?;
        let d = den.parse::<f32>().ok()?;
        if d > 0.0 {
            return Some(format!("{}%", (n / d) * 100.0));
        }
    }
    let steps = token.parse::<f32>().ok()?;
    Some(format!("{}px", steps * 4.0))
}
