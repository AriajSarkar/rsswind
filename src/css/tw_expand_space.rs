//! Spacing, sizing, dimension, and transform utility helpers split from `tw_expand_layout`.

use super::tw_expand::unwrap_arbitrary;
use super::tw_expand_color::resolve_tw_color;

pub(super) fn expand_transform_util(core: &str) -> Option<String> {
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
    for (prefix, fn_name) in [("skew-x-", "skewX"), ("skew-y-", "skewY")] {
        if let Some(deg) = rest.strip_prefix(prefix) {
            let val =
                unwrap_arbitrary(deg).map_or_else(|| format!("{sign}{deg}deg"), str::to_owned);
            return Some(format!("transform: {fn_name}({val});"));
        }
    }
    if let Some(orig) = rest.strip_prefix("origin-") {
        let pos = if let Some(arb) = unwrap_arbitrary(orig) {
            arb.replace('_', " ")
        } else {
            match orig {
                "center" => "center",
                "top" => "top",
                "bottom" => "bottom",
                "left" => "left",
                "right" => "right",
                "top-left" => "top left",
                "top-right" => "top right",
                "bottom-left" => "bottom left",
                "bottom-right" => "bottom right",
                _ => return None,
            }
            .to_owned()
        };
        return Some(format!("transform-origin: {pos};"));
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

const SPACING_MAP: &[(&str, &str, bool)] = &[
    ("scroll-mx-", "scroll-margin-inline", false),
    ("scroll-my-", "scroll-margin-block", false),
    ("scroll-mt-", "scroll-margin-top", false),
    ("scroll-mr-", "scroll-margin-right", false),
    ("scroll-mb-", "scroll-margin-bottom", false),
    ("scroll-ml-", "scroll-margin-left", false),
    ("scroll-m-", "scroll-margin", false),
    ("scroll-px-", "scroll-padding-inline", false),
    ("scroll-py-", "scroll-padding-block", false),
    ("scroll-pt-", "scroll-padding-top", false),
    ("scroll-pr-", "scroll-padding-right", false),
    ("scroll-pb-", "scroll-padding-bottom", false),
    ("scroll-pl-", "scroll-padding-left", false),
    ("scroll-p-", "scroll-padding", false),
    ("gap-x-", "column-gap", false),
    ("gap-y-", "row-gap", false),
    ("gap-", "gap", false),
    ("pbs-", "padding-block-start", false),
    ("pbe-", "padding-block-end", false),
    ("mbs-", "margin-block-start", true),
    ("mbe-", "margin-block-end", true),
    ("px-", "padding-inline", false),
    ("py-", "padding-block", false),
    ("pt-", "padding-top", false),
    ("pr-", "padding-right", false),
    ("pb-", "padding-bottom", false),
    ("pl-", "padding-left", false),
    ("ps-", "padding-inline-start", false),
    ("pe-", "padding-inline-end", false),
    ("p-", "padding", false),
    ("mx-", "margin-inline", true),
    ("my-", "margin-block", true),
    ("mt-", "margin-top", true),
    ("mr-", "margin-right", true),
    ("mb-", "margin-bottom", true),
    ("ml-", "margin-left", true),
    ("ms-", "margin-inline-start", true),
    ("me-", "margin-inline-end", true),
    ("m-", "margin", true),
    ("min-w-", "min-width", false),
    ("max-w-", "max-width", false),
    ("min-h-", "min-height", false),
    ("max-h-", "max-height", false),
    ("inline-", "inline-size", false),
    ("block-", "block-size", false),
    ("w-", "width", false),
    ("h-", "height", false),
    ("inset-x-", "inset-inline", true),
    ("inset-y-", "inset-block", true),
    ("inset-", "inset", true),
    ("start-", "inset-inline-start", true),
    ("end-", "inset-inline-end", true),
    ("top-", "top", true),
    ("right-", "right", true),
    ("bottom-", "bottom", true),
    ("left-", "left", true),
];

pub(super) fn expand_spacing_or_size(core: &str) -> Option<String> {
    let (neg, body) = core.strip_prefix('-').map_or((false, core), |s| (true, s));
    let sign = if neg {
        "-"
    } else {
        ""
    };
    if !neg && let Some(sz) = body.strip_prefix("size-") {
        let v = parse_tw_dim(sz, false)?;
        return Some(format!("width: {v}; height: {v};"));
    }
    for &(prefix, prop, allow_neg) in SPACING_MAP {
        if let Some(rest) = body.strip_prefix(prefix) {
            if neg && !allow_neg {
                return None;
            }
            let is_h = prop.contains("height") || prop == "block-size";
            let v = parse_tw_dim(rest, is_h)?;
            if neg && v == "auto" {
                return None;
            }
            return Some(format!("{prop}: {sign}{v};"));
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
        "fit" => return Some("fit-content".to_owned()),
        "min" => return Some("min-content".to_owned()),
        "max" => return Some("max-content".to_owned()),
        "px" => return Some("1px".to_owned()),
        "full" => return Some("100%".to_owned()),
        "svh" => return Some("100svh".to_owned()),
        "dvh" => return Some("100dvh".to_owned()),
        "lvh" => return Some("100lvh".to_owned()),
        "svw" => return Some("100svw".to_owned()),
        "dvw" => return Some("100dvw".to_owned()),
        "lvw" => return Some("100lvw".to_owned()),
        "prose" => return Some("65ch".to_owned()),
        "xs" => return Some("20rem".to_owned()),
        "sm" => return Some("24rem".to_owned()),
        "md" => return Some("28rem".to_owned()),
        "lg" => return Some("32rem".to_owned()),
        "xl" => return Some("36rem".to_owned()),
        "2xl" => return Some("42rem".to_owned()),
        "3xl" => return Some("48rem".to_owned()),
        "4xl" => return Some("56rem".to_owned()),
        "5xl" => return Some("64rem".to_owned()),
        "6xl" => return Some("72rem".to_owned()),
        "7xl" => return Some("80rem".to_owned()),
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

/// Expands Tailwind `space-x-*`, `space-y-*`, and `divide-*` utilities targeting `> * + *`.
pub(super) fn expand_child_combinator(core: &str) -> Option<(&'static str, String)> {
    let (neg, rest) = core.strip_prefix('-').map_or((false, core), |s| (true, s));
    let sign = if neg {
        "-"
    } else {
        ""
    };
    for (prefix, prop, vertical) in
        [("space-x-", "margin-left", false), ("space-y-", "margin-top", true)]
    {
        if let Some(v) = rest.strip_prefix(prefix) {
            let dim = parse_tw_dim(v, vertical)?;
            return Some((" > * + *", format!("{prop}: {sign}{dim};")));
        }
    }
    if neg {
        return None;
    }
    let decl = match core {
        "space-x-reverse" => "--tw-space-x-reverse: 1;".to_owned(),
        "space-y-reverse" => "--tw-space-y-reverse: 1;".to_owned(),
        "divide-x-reverse" => "--tw-divide-x-reverse: 1;".to_owned(),
        "divide-y-reverse" => "--tw-divide-y-reverse: 1;".to_owned(),
        "divide-x" => "border-left-width: 1px; border-left-style: solid;".to_owned(),
        "divide-y" => "border-top-width: 1px; border-top-style: solid;".to_owned(),
        "divide-solid" => "border-style: solid;".to_owned(),
        "divide-dashed" => "border-style: dashed;".to_owned(),
        "divide-dotted" => "border-style: dotted;".to_owned(),
        "divide-none" => "border-style: none;".to_owned(),
        _ => {
            if let Some(w) = core.strip_prefix("divide-x-") {
                let px = w.parse::<u32>().ok()?;
                let style = if px == 0 {
                    ""
                } else {
                    " border-left-style: solid;"
                };
                format!("border-left-width: {px}px;{style}")
            } else if let Some(w) = core.strip_prefix("divide-y-") {
                let px = w.parse::<u32>().ok()?;
                let style = if px == 0 {
                    ""
                } else {
                    " border-top-style: solid;"
                };
                format!("border-top-width: {px}px;{style}")
            } else {
                let col = core.strip_prefix("divide-")?;
                format!("border-color: {};", resolve_tw_color(col))
            }
        }
    };
    Some((" > * + *", decl))
}
