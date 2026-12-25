//! Border, radius, typography, shadow, blur, mask, and gradient TW v4.3.5 expanders.

use super::tw_expand::{ExpandedRule, escape_class_selector, unwrap_arbitrary};
use super::tw_expand_color::expand_color_util;
pub(super) use super::tw_expand_color::resolve_tw_color;
use super::tw_expand_layout::parse_tw_dim;

pub(super) fn combine_gradient_tokens(tokens: &[&str]) -> Option<ExpandedRule> {
    let dir_tok = tokens.iter().copied().find(|t| t.starts_with("bg-linear-to-"))?;
    let angle = match dir_tok.strip_prefix("bg-linear-to-")? {
        "t" => "0deg",
        "tr" => "45deg",
        "r" => "90deg",
        "br" => "135deg",
        "b" => "180deg",
        "bl" => "225deg",
        "l" => "270deg",
        "tl" => "315deg",
        _ => return None,
    };
    let from_tok = tokens.iter().copied().find(|t| t.starts_with("from-"))?;
    let to_tok = tokens.iter().copied().find(|t| t.starts_with("to-"))?;
    let from = resolve_tw_color(from_tok.strip_prefix("from-")?);
    let to = resolve_tw_color(to_tok.strip_prefix("to-")?);
    let selector = format!(
        "{}{}{}",
        escape_class_selector(dir_tok),
        escape_class_selector(from_tok),
        escape_class_selector(to_tok),
    );
    let decl = format!("background-image: linear-gradient({angle} in oklch, {from}, {to});");
    Some(ExpandedRule {
        selector,
        declarations: decl,
        media: None,
        container: None,
        important: false,
    })
}

pub(super) fn expand_visual_decl(core: &str) -> Option<String> {
    if core.starts_with("bg-linear-to-") || core.starts_with("from-") || core.starts_with("to-") {
        return None;
    }
    if let Some(d) = expand_border_and_radius(core) {
        return Some(d);
    }
    if let Some(d) = expand_typography(core) {
        return Some(d);
    }
    if let Some(d) = expand_effects(core) {
        return Some(d);
    }
    expand_color_util(core)
}

fn expand_border_and_radius(core: &str) -> Option<String> {
    let fixed = match core {
        "border" => "border-width: 1px; border-style: solid;",
        "border-0" => "border-width: 0px;",
        "border-2" => "border-width: 2px;",
        "border-4" => "border-width: 4px;",
        "border-8" => "border-width: 8px;",
        "border-t" => "border-top-width: 1px; border-top-style: solid;",
        "border-r" => "border-right-width: 1px; border-right-style: solid;",
        "border-b" => "border-bottom-width: 1px; border-bottom-style: solid;",
        "border-l" => "border-left-width: 1px; border-left-style: solid;",
        "border-bs" => "border-block-start-width: 1px; border-block-start-style: solid;",
        "border-be" => "border-block-end-width: 1px; border-block-end-style: solid;",
        "border-solid" => "border-style: solid;",
        "border-dashed" => "border-style: dashed;",
        "border-dotted" => "border-style: dotted;",
        "border-none" => "border: none;",
        "rounded-none" => "border-radius: 0px;",
        "rounded-xs" => "border-radius: var(--radius-xs);",
        "rounded-sm" | "rounded" => "border-radius: 4px;",
        "rounded-md" => "border-radius: 6px;",
        "rounded-lg" => "border-radius: 8px;",
        "rounded-xl" => "border-radius: 12px;",
        "rounded-2xl" => "border-radius: 16px;",
        "rounded-3xl" => "border-radius: 24px;",
        "rounded-full" => "border-radius: 999px;",
        "outline-none" => "outline: none;",
        "outline-1" => "outline-width: 1px; outline-style: solid;",
        "outline-2" => "outline-width: 2px; outline-style: solid;",
        "outline-4" => "outline-width: 4px; outline-style: solid;",
        "ring" => "--tw-ring-width: 3px;",
        "ring-0" => "--tw-ring-width: 0px;",
        "ring-1" => "--tw-ring-width: 1px;",
        "ring-2" => "--tw-ring-width: 2px;",
        "ring-4" => "--tw-ring-width: 4px;",
        _ => {
            if let Some(r) = core.strip_prefix("rounded-") {
                let v =
                    unwrap_arbitrary(r).map_or_else(|| format!("var(--radius-{r})"), str::to_owned);
                return Some(format!("border-radius: {v};"));
            }
            if let Some(o) = core.strip_prefix("outline-offset-") {
                let v = parse_tw_dim(o, false)?;
                return Some(format!("outline-offset: {v};"));
            }
            if let Some(o) = core.strip_prefix("ring-offset-") {
                let v = parse_tw_dim(o, false)?;
                return Some(format!("--tw-ring-offset-width: {v};"));
            }
            return None;
        }
    };
    Some(fixed.to_owned())
}

fn expand_typography(core: &str) -> Option<String> {
    let fixed = match core {
        "text-xs" => "font-size: 12px; line-height: 16px;",
        "text-sm" => "font-size: 14px; line-height: 20px;",
        "text-base" => "font-size: 16px; line-height: 24px;",
        "text-lg" => "font-size: 18px; line-height: 28px;",
        "text-xl" => "font-size: 20px; line-height: 28px;",
        "text-2xl" => "font-size: 24px; line-height: 32px;",
        "text-3xl" => "font-size: 30px; line-height: 36px;",
        "text-4xl" => "font-size: 36px; line-height: 40px;",
        "text-left" => "text-align: left;",
        "text-center" => "text-align: center;",
        "text-right" => "text-align: right;",
        "text-ellipsis" => "text-overflow: ellipsis;",
        "text-clip" => "text-overflow: clip;",
        "truncate" => "overflow: hidden; text-overflow: ellipsis; white-space: nowrap;",
        "whitespace-normal" => "white-space: normal;",
        "whitespace-nowrap" => "white-space: nowrap;",
        "whitespace-pre" => "white-space: pre;",
        "underline" => "text-decoration: underline;",
        "no-underline" => "text-decoration: none;",
        "font-thin" => "font-weight: 100;",
        "font-light" => "font-weight: 300;",
        "font-normal" => "font-weight: 400;",
        "font-medium" => "font-weight: 500;",
        "font-semibold" => "font-weight: 600;",
        "font-bold" => "font-weight: 700;",
        "font-extrabold" => "font-weight: 800;",
        "font-black" => "font-weight: 900;",
        "italic" => "font-style: italic;",
        "not-italic" => "font-style: normal;",
        "tabular-nums" => "font-feature-settings: \"tnum\" 1;",
        "leading-none" => "line-height: 1;",
        "leading-tight" => "line-height: 1.25;",
        "leading-normal" => "line-height: 1.5;",
        "leading-relaxed" => "line-height: 1.625;",
        "tracking-tight" => "letter-spacing: -0.025em;",
        "tracking-normal" => "letter-spacing: 0em;",
        "tracking-wide" => "letter-spacing: 0.025em;",
        "wrap-normal" => "overflow-wrap: normal;",
        "wrap-break-word" => "overflow-wrap: break-word;",
        "wrap-anywhere" => "overflow-wrap: anywhere;",
        _ => {
            if let Some(sz) = core.strip_prefix("text-").and_then(unwrap_arbitrary)
                && (sz.contains("px")
                    || sz.contains("rem")
                    || sz.contains("em")
                    || sz.contains("clamp"))
            {
                return Some(format!("font-size: {};", sz.replace('_', " ")));
            }
            if let Some(ff) = core.strip_prefix("font-features-").and_then(unwrap_arbitrary) {
                return Some(format!("font-feature-settings: {};", ff.replace('_', " ")));
            }
            if let Some(lh) = core.strip_prefix("leading-") {
                return Some(format!("line-height: {};", parse_tw_dim(lh, true)?));
            }
            if let Some(tab) = core.strip_prefix("tab-") {
                let n = tab.parse::<u32>().ok()?;
                return Some(format!("tab-size: {n};"));
            }
            return None;
        }
    };
    Some(fixed.to_owned())
}

fn expand_effects(core: &str) -> Option<String> {
    let fixed = match core {
        "shadow-none" => "box-shadow: none;",
        "shadow-sm" => "box-shadow: 0px 1px 2px rgba(0, 0, 0, 0.2);",
        "shadow" | "shadow-md" => "box-shadow: 0px 4px 10px rgba(0, 0, 0, 0.25);",
        "shadow-lg" => "box-shadow: 0px 10px 20px rgba(0, 0, 0, 0.3);",
        "shadow-xl" => "box-shadow: 0px 14px 32px rgba(0, 0, 0, 0.35);",
        "shadow-2xl" => "box-shadow: 0px 24px 48px rgba(0, 0, 0, 0.45);",
        "text-shadow-none" => "text-shadow: none;",
        "text-shadow-sm" => "text-shadow: 0px 1px 2px rgba(0, 0, 0, 0.35);",
        "text-shadow-md" => "text-shadow: 0px 2px 4px rgba(0, 0, 0, 0.45);",
        "text-shadow-lg" => "text-shadow: 0px 4px 8px rgba(0, 0, 0, 0.55);",
        "drop-shadow-sm" => "filter: drop-shadow(0px 1px 2px rgba(0, 0, 0, 0.25));",
        "drop-shadow-md" => "filter: drop-shadow(0px 4px 6px rgba(0, 0, 0, 0.3));",
        "drop-shadow-lg" => "filter: drop-shadow(0px 10px 14px rgba(0, 0, 0, 0.35));",
        "blur-sm" => "filter: blur(4px);",
        "blur-md" => "filter: blur(12px);",
        "blur-lg" => "filter: blur(16px);",
        "backdrop-blur-sm" => "backdrop-filter: blur(4px);",
        "backdrop-blur-md" => "backdrop-filter: blur(12px);",
        "backdrop-blur-lg" => "backdrop-filter: blur(16px);",
        "mask-b-from-0%" => "mask-image: linear-gradient(to bottom, rgba(0,0,0,1), rgba(0,0,0,0));",
        "transition" => "transition: all 150ms ease;",
        "transition-colors" => {
            "transition: color 150ms ease, background-color 150ms ease, border-color 150ms ease;"
        }
        "transition-transform" => "transition: transform 150ms ease;",
        "transition-opacity" => "transition: opacity 150ms ease;",
        "ease-linear" => "transition-timing-function: linear;",
        "ease-in" => "transition-timing-function: ease-in;",
        "ease-out" => "transition-timing-function: ease-out;",
        "ease-in-out" => "transition-timing-function: ease-in-out;",
        _ => {
            if let Some(prop) = core.strip_prefix("transition-").and_then(unwrap_arbitrary) {
                return Some(format!("transition-property: {prop}; transition-duration: 150ms;"));
            }
            if let Some(op) = core.strip_prefix("opacity-") {
                let p = op.parse::<f32>().ok()?.clamp(0.0, 100.0) / 100.0;
                return Some(format!("opacity: {p};"));
            }
            if let Some(ms) = core.strip_prefix("duration-") {
                let d = ms.parse::<u32>().ok()?;
                return Some(format!("transition-duration: {d}ms;"));
            }
            return None;
        }
    };
    Some(fixed.to_owned())
}
