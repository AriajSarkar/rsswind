//! Tailwind v4 shadow, blend, filter, backdrop, transition, and animation utility expanders.

use super::tw_expand::unwrap_arbitrary;
use super::tw_expand_color::resolve_tw_color;

pub(super) fn expand_effects(core: &str) -> Option<String> {
    let fixed = match core {
        "grid-flow-row" | "grid-flow-col" => {
            return Some(format!("grid-auto-flow: {};", &core[10..]));
        }
        "grid-flow-row-dense" | "grid-flow-col-dense" => {
            return Some(format!("grid-auto-flow: {} dense;", &core[10..core.len() - 6]));
        }
        "shadow-none" => "box-shadow: none;",
        "shadow-2xs" => "box-shadow: 0px 1px 1px rgba(0, 0, 0, 0.08);",
        "shadow-xs" => "box-shadow: 0px 1px 2px rgba(0, 0, 0, 0.12);",
        "shadow-inner" => "box-shadow: inset 0px 2px 4px 0px rgba(0, 0, 0, 0.25);",
        "shadow-sm" => "box-shadow: 0px 1px 2px rgba(0, 0, 0, 0.2);",
        "shadow" | "shadow-md" => "box-shadow: 0px 4px 10px rgba(0, 0, 0, 0.25);",
        "shadow-lg" => "box-shadow: 0px 10px 20px rgba(0, 0, 0, 0.3);",
        "shadow-xl" => "box-shadow: 0px 14px 32px rgba(0, 0, 0, 0.35);",
        "shadow-2xl" => "box-shadow: 0px 24px 48px rgba(0, 0, 0, 0.45);",
        "text-shadow-none" => "text-shadow: none;",
        "text-shadow-2xs" => "text-shadow: 0px 1px 0px rgba(0, 0, 0, 0.18);",
        "text-shadow-xs" => "text-shadow: 0px 1px 1px rgba(0, 0, 0, 0.25);",
        "text-shadow-sm" => "text-shadow: 0px 1px 2px rgba(0, 0, 0, 0.35);",
        "text-shadow-md" => "text-shadow: 0px 2px 4px rgba(0, 0, 0, 0.45);",
        "text-shadow-lg" => "text-shadow: 0px 4px 8px rgba(0, 0, 0, 0.55);",
        "text-shadow-xl" => "text-shadow: 0px 6px 12px rgba(0, 0, 0, 0.6);",
        "text-shadow-2xl" => "text-shadow: 0px 8px 18px rgba(0, 0, 0, 0.65);",
        "drop-shadow-none" | "filter-none" => "filter: none;",
        "backdrop-filter-none" => "backdrop-filter: none;",
        "drop-shadow-2xs" => "filter: drop-shadow(0px 1px 0px rgba(0, 0, 0, 0.15));",
        "drop-shadow-xs" => "filter: drop-shadow(0px 1px 1px rgba(0, 0, 0, 0.2));",
        "drop-shadow-sm" => "filter: drop-shadow(0px 1px 2px rgba(0, 0, 0, 0.25));",
        "drop-shadow-md" => "filter: drop-shadow(0px 4px 6px rgba(0, 0, 0, 0.3));",
        "drop-shadow-lg" => "filter: drop-shadow(0px 10px 14px rgba(0, 0, 0, 0.35));",
        "drop-shadow-xl" => "filter: drop-shadow(0px 14px 20px rgba(0, 0, 0, 0.4));",
        "drop-shadow-2xl" => "filter: drop-shadow(0px 24px 32px rgba(0, 0, 0, 0.5));",
        "grayscale" | "invert" | "sepia" => return Some(format!("filter: {core}(100%);")),
        "backdrop-grayscale" => "backdrop-filter: grayscale(100%);",
        "backdrop-invert" => "backdrop-filter: invert(100%);",
        "backdrop-sepia" => "backdrop-filter: sepia(100%);",
        "mask-b-from-0%" => "mask-image: linear-gradient(to bottom, rgba(0,0,0,1), rgba(0,0,0,0));",
        "mask-none" => "mask-image: none;",
        "transition-none" => "transition: none;",
        "transition" | "transition-all" => "transition: all 150ms ease;",
        "transition-colors" => {
            "transition: color 150ms ease, background-color 150ms ease, border-color 150ms ease;"
        }
        "transition-shadow" => "transition: box-shadow 150ms ease;",
        "transition-transform" => "transition: transform 150ms ease;",
        "transition-opacity" => "transition: opacity 150ms ease;",
        "transition-discrete" => "transition-behavior: allow-discrete;",
        "field-sizing-content" => "field-sizing: content;",
        "field-sizing-fixed" => "field-sizing: fixed;",
        "interpolate-size-allow" => "interpolate-size: allow-keywords;",
        "animate-none" => "animation: none;",
        "animate-spin" => "animation: spin 1s linear infinite;",
        "animate-ping" => "animation: ping 1s cubic-bezier(0, 0, 0.2, 1) infinite;",
        "animate-pulse" => "animation: pulse 2s cubic-bezier(0.4, 0, 0.6, 1) infinite;",
        "animate-bounce" => "animation: bounce 1s infinite;",
        "ease-linear" | "ease-in" | "ease-out" | "ease-in-out" => {
            return Some(format!("transition-timing-function: {};", &core[5..]));
        }
        "ease-initial" => "transition-timing-function: ease;",
        "duration-initial" => "transition-duration: 150ms;",
        _ => return expand_effects_prefix(core),
    };
    Some(fixed.to_owned())
}

fn expand_effects_prefix(core: &str) -> Option<String> {
    if let Some(m) = core.strip_prefix("mix-blend-") {
        return super::tw_expand_phase8::is_valid_blend(m).then(|| format!("mix-blend-mode: {m};"));
    }
    if let Some(b) = core.strip_prefix("blur-") {
        return expand_blur_token("filter", b);
    }
    if let Some(b) = core.strip_prefix("backdrop-blur-") {
        return expand_blur_token("backdrop-filter", b);
    }
    let (neg, rest) = core.strip_prefix('-').map_or((false, core), |s| (true, s));
    let sign = if neg {
        "-"
    } else {
        ""
    };
    if let Some(deg) = rest.strip_prefix("hue-rotate-") {
        let v = unwrap_arbitrary(deg).map_or_else(|| format!("{sign}{deg}deg"), str::to_owned);
        return Some(format!("filter: hue-rotate({v});"));
    }
    if let Some(deg) = rest.strip_prefix("backdrop-hue-rotate-") {
        let v = unwrap_arbitrary(deg).map_or_else(|| format!("{sign}{deg}deg"), str::to_owned);
        return Some(format!("backdrop-filter: hue-rotate({v});"));
    }
    if neg {
        return None;
    }
    for (prefix, prop, fn_name) in [
        ("brightness-", "filter", "brightness"),
        ("contrast-", "filter", "contrast"),
        ("saturate-", "filter", "saturate"),
        ("grayscale-", "filter", "grayscale"),
        ("invert-", "filter", "invert"),
        ("sepia-", "filter", "sepia"),
        ("backdrop-brightness-", "backdrop-filter", "brightness"),
        ("backdrop-contrast-", "backdrop-filter", "contrast"),
        ("backdrop-saturate-", "backdrop-filter", "saturate"),
        ("backdrop-grayscale-", "backdrop-filter", "grayscale"),
        ("backdrop-invert-", "backdrop-filter", "invert"),
        ("backdrop-sepia-", "backdrop-filter", "sepia"),
    ] {
        if let Some(n) = core.strip_prefix(prefix) {
            let pct = n.parse::<f32>().ok()?;
            return Some(format!("{prop}: {fn_name}({pct}%);"));
        }
    }
    if let Some(s) = core.strip_prefix("shadow-") {
        if let Some(arb) = unwrap_arbitrary(s) {
            return Some(format!("box-shadow: {};", arb.replace('_', " ")));
        }
        return Some(format!("--tw-shadow-color: {};", resolve_tw_color(s)));
    }
    if let Some(prop) = core.strip_prefix("transition-").and_then(unwrap_arbitrary) {
        return Some(format!("transition-property: {prop}; transition-duration: 150ms;"));
    }
    if let Some(op) = core.strip_prefix("opacity-") {
        let p = unwrap_arbitrary(op)
            .and_then(|s| s.parse::<f32>().ok())
            .or_else(|| op.parse::<f32>().ok().map(|v| (v / 100.0).clamp(0.0, 1.0)))?;
        return Some(format!("opacity: {p};"));
    }
    if let Some(e) = core.strip_prefix("ease-").and_then(unwrap_arbitrary) {
        return Some(format!("transition-timing-function: {};", e.replace('_', " ")));
    }
    if let Some(d) = core.strip_prefix("delay-") {
        if let Some(arb) = unwrap_arbitrary(d) {
            return Some(format!("transition-delay: {arb};"));
        }
        let ms = d.parse::<u32>().ok()?;
        return Some(format!("transition-delay: {ms}ms;"));
    }
    if let Some(ms) = core.strip_prefix("duration-") {
        if let Some(arb) = unwrap_arbitrary(ms) {
            return Some(format!("transition-duration: {arb};"));
        }
        let d = ms.parse::<u32>().ok()?;
        return Some(format!("transition-duration: {d}ms;"));
    }
    None
}

fn expand_blur_token(prop: &str, token: &str) -> Option<String> {
    if token == "none" {
        return Some(format!("{prop}: none;"));
    }
    let px = match token {
        "xs" => "4px".to_owned(),
        "sm" => "8px".to_owned(),
        "md" => "12px".to_owned(),
        "lg" => "16px".to_owned(),
        "xl" => "24px".to_owned(),
        "2xl" => "40px".to_owned(),
        "3xl" => "64px".to_owned(),
        _ => unwrap_arbitrary(token)?.to_owned(),
    };
    Some(format!("{prop}: blur({px});"))
}
