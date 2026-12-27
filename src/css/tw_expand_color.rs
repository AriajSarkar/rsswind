//! Color utility expansion and Tailwind v4 color token / `(--var)` resolution.

use super::palette::palette_color;
use super::tw_expand::unwrap_arbitrary;

pub(super) fn expand_color_util(core: &str) -> Option<String> {
    if let Some(v) = core.strip_prefix("bg-") {
        return Some(format!("background-color: {};", resolve_tw_color(v)));
    }
    if let Some(v) = core.strip_prefix("text-") {
        return Some(format!("color: {};", resolve_tw_color(v)));
    }
    if let Some(v) = core.strip_prefix("fill-") {
        return Some(format!("fill: {};", resolve_tw_color(v)));
    }
    if let Some(v) = core.strip_prefix("stroke-") {
        if let Ok(w) = v.parse::<f32>() {
            return Some(format!("stroke-width: {w}px;"));
        }
        if let Some(arb) = unwrap_arbitrary(v) {
            let prop = if arb.ends_with("px") || arb.parse::<f32>().is_ok() {
                "stroke-width"
            } else {
                "stroke"
            };
            return Some(format!("{prop}: {arb};"));
        }
        return Some(format!("stroke: {};", resolve_tw_color(v)));
    }
    if let Some(v) = core.strip_prefix("accent-") {
        return Some(format!("accent-color: {};", resolve_tw_color(v)));
    }
    if let Some(v) = core.strip_prefix("caret-") {
        return Some(format!("caret-color: {};", resolve_tw_color(v)));
    }
    if let Some(v) = core.strip_prefix("border-") {
        return expand_border_color_util(v);
    }
    if let Some(v) = core.strip_prefix("outline-")
        && !matches!(
            v,
            "none"
                | "0"
                | "1"
                | "2"
                | "4"
                | "8"
                | "solid"
                | "dashed"
                | "dotted"
                | "double"
                | "hidden"
        )
        && !v.starts_with("offset-")
    {
        return Some(format!("outline-color: {};", resolve_tw_color(v)));
    }
    if let Some(v) = core.strip_prefix("ring-offset-") {
        return Some(format!("--tw-ring-offset-color: {};", resolve_tw_color(v)));
    }
    if let Some(v) = core.strip_prefix("ring-")
        && !matches!(v, "0" | "1" | "2" | "4" | "8" | "inset")
    {
        return Some(format!("--tw-ring-color: {};", resolve_tw_color(v)));
    }
    None
}

pub(super) fn expand_border_color_util(v: &str) -> Option<String> {
    if let Some(rest) = v.strip_prefix("x-") {
        if let Ok(w) = rest.parse::<u32>()
            && matches!(w, 0 | 2 | 4 | 8)
        {
            return Some(format!("border-left-width: {w}px; border-right-width: {w}px;"));
        }
        let c = resolve_tw_color(rest);
        return Some(format!("border-left-color: {c}; border-right-color: {c};"));
    }
    if let Some(rest) = v.strip_prefix("y-") {
        if let Ok(w) = rest.parse::<u32>()
            && matches!(w, 0 | 2 | 4 | 8)
        {
            return Some(format!("border-top-width: {w}px; border-bottom-width: {w}px;"));
        }
        let c = resolve_tw_color(rest);
        return Some(format!("border-top-color: {c}; border-bottom-color: {c};"));
    }
    for (prefix, prop) in [
        ("t-", "border-top"),
        ("r-", "border-right"),
        ("b-", "border-bottom"),
        ("l-", "border-left"),
        ("s-", "border-inline-start"),
        ("e-", "border-inline-end"),
        ("bs-", "border-block-start"),
        ("be-", "border-block-end"),
    ] {
        if let Some(rest) = v.strip_prefix(prefix) {
            if let Ok(w) = rest.parse::<u32>()
                && matches!(w, 0 | 1 | 2 | 4 | 8)
            {
                return Some(format!("{prop}-width: {w}px;"));
            }
            return Some(format!("{prop}-color: {};", resolve_tw_color(rest)));
        }
    }
    if matches!(
        v,
        "0" | "1"
            | "2"
            | "4"
            | "8"
            | "x"
            | "y"
            | "t"
            | "r"
            | "b"
            | "l"
            | "s"
            | "e"
            | "bs"
            | "be"
            | "solid"
            | "dashed"
            | "dotted"
            | "double"
            | "hidden"
            | "none"
            | "collapse"
            | "separate"
    ) {
        return None;
    }
    Some(format!("border-color: {};", resolve_tw_color(v)))
}

pub(super) fn resolve_tw_color(token: &str) -> String {
    let (base, alpha) = split_color_alpha(token);
    let expr = if let Some(var_name) = base.strip_prefix("(--").and_then(|s| s.strip_suffix(')')) {
        format!("var(--{var_name})")
    } else if let Some(arb) = unwrap_arbitrary(base) {
        arb.replace('_', " ")
    } else {
        match base {
            "transparent" => "transparent".to_owned(),
            "current" => "currentColor".to_owned(),
            "white" => "oklch(1 0 0)".to_owned(),
            "black" => "oklch(0 0 0)".to_owned(),
            _ => {
                if let Some((fam, shade_s)) = base.rsplit_once('-')
                    && let Ok(shade) = shade_s.parse::<u16>()
                    && palette_color(fam, shade).is_some()
                {
                    format!("var(--color-{fam}-{shade})")
                } else {
                    format!("var(--color-{base})")
                }
            }
        }
    };
    if let Some(pct) = alpha {
        format!("color-mix(in oklab, {expr} {pct}%, transparent)")
    } else {
        expr
    }
}

fn split_color_alpha(token: &str) -> (&str, Option<f32>) {
    let mut depth = 0_usize;
    for (idx, ch) in token.char_indices() {
        match ch {
            '[' | '(' => depth += 1,
            ']' | ')' => depth = depth.saturating_sub(1),
            '/' if depth == 0 => {
                let alpha = token[idx + 1..].parse::<f32>().ok().map(|p| p.clamp(0.0, 100.0));
                return (&token[..idx], alpha);
            }
            _ => {}
        }
    }
    (token, None)
}
