//! Border, radius, and gradient TW v4.3.5 expanders (delegates typography/effects to `tw_expand_fx`).

use super::tw_expand::{ExpandedRule, escape_class_selector, unwrap_arbitrary};
use super::tw_expand_anim::expand_effects;
use super::tw_expand_color::expand_color_util;
pub(super) use super::tw_expand_color::resolve_tw_color;
use super::tw_expand_fx::expand_typography;
use super::tw_expand_space::parse_tw_dim;

pub(super) fn combine_gradient_tokens(tokens: &[&str]) -> Option<ExpandedRule> {
    let dir_tok = tokens
        .iter()
        .copied()
        .find(|t| t.starts_with("bg-linear-to-") || matches!(*t, "bg-radial" | "bg-conic"))?;
    let from_tok = tokens.iter().copied().find(|t| t.starts_with("from-"))?;
    let to_tok = tokens.iter().copied().find(|t| t.starts_with("to-"))?;
    let via_tok = tokens.iter().copied().find(|t| t.starts_with("via-"));
    let from = resolve_tw_color(from_tok.strip_prefix("from-")?);
    let to = resolve_tw_color(to_tok.strip_prefix("to-")?);
    let stops = match via_tok.and_then(|v| v.strip_prefix("via-")) {
        Some(v) => format!("{from}, {}, {to}", resolve_tw_color(v)),
        None => format!("{from}, {to}"),
    };
    let mut selector =
        format!("{}{}", escape_class_selector(dir_tok), escape_class_selector(from_tok));
    if let Some(vt) = via_tok {
        selector.push_str(&escape_class_selector(vt));
    }
    selector.push_str(&escape_class_selector(to_tok));
    let decl = match dir_tok {
        "bg-radial" => format!("background-image: radial-gradient(in oklch, {stops});"),
        "bg-conic" => format!("background-image: conic-gradient(in oklch, {stops});"),
        _ => {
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
            format!("background-image: linear-gradient({angle} in oklch, {stops});")
        }
    };
    Some(ExpandedRule {
        selector,
        declarations: decl,
        media: None,
        container: None,
        important: false,
    })
}

pub(super) fn expand_visual_decl(core: &str) -> Option<String> {
    if core.starts_with("bg-linear-to-")
        || matches!(core, "bg-radial" | "bg-conic")
        || core.starts_with("from-")
        || core.starts_with("via-")
        || core.starts_with("to-")
    {
        return None;
    }
    super::tw_expand_phase8::expand_phase8_util(core)
        .or_else(|| expand_border_and_radius(core))
        .or_else(|| expand_typography(core))
        .or_else(|| expand_effects(core))
        .or_else(|| expand_color_util(core))
}

fn expand_border_and_radius(core: &str) -> Option<String> {
    let fixed = match core {
        "border" => "border-width: 1px; border-style: solid;",
        "border-0" | "border-1" | "border-2" | "border-4" | "border-8" => {
            return Some(format!("border-width: {}px;", &core[7..]));
        }
        "border-x" => {
            "border-left-width: 1px; border-left-style: solid; border-right-width: 1px; border-right-style: solid;"
        }
        "border-y" => {
            "border-top-width: 1px; border-top-style: solid; border-bottom-width: 1px; border-bottom-style: solid;"
        }
        "border-t" => "border-top-width: 1px; border-top-style: solid;",
        "border-r" => "border-right-width: 1px; border-right-style: solid;",
        "border-b" => "border-bottom-width: 1px; border-bottom-style: solid;",
        "border-l" => "border-left-width: 1px; border-left-style: solid;",
        "border-s" => "border-inline-start-width: 1px; border-inline-start-style: solid;",
        "border-e" => "border-inline-end-width: 1px; border-inline-end-style: solid;",
        "border-bs" => "border-block-start-width: 1px; border-block-start-style: solid;",
        "border-be" => "border-block-end-width: 1px; border-block-end-style: solid;",
        "border-solid" | "border-dashed" | "border-dotted" | "border-double" | "border-hidden" => {
            return Some(format!("border-style: {};", &core[7..]));
        }
        "border-none" => "border: none;",
        "bg-clip-border" => "background-clip: border-box;",
        "bg-clip-padding" => "background-clip: padding-box;",
        "bg-clip-content" => "background-clip: content-box;",
        "bg-clip-text" => "background-clip: text;",
        "rounded-none" => "border-radius: 0px;",
        "rounded-xs" => "border-radius: var(--radius-xs);",
        "rounded-sm" | "rounded" => "border-radius: 4px;",
        "rounded-md" => "border-radius: 6px;",
        "rounded-lg" => "border-radius: 8px;",
        "rounded-xl" => "border-radius: 12px;",
        "rounded-2xl" => "border-radius: 16px;",
        "rounded-3xl" => "border-radius: 24px;",
        "rounded-full" => "border-radius: 999px;",
        "outline" => "outline-width: 1px; outline-style: solid;",
        "outline-none" => "outline: none;",
        "outline-0" | "outline-1" | "outline-2" | "outline-4" | "outline-8" => {
            return Some(format!("outline-width: {}px; outline-style: solid;", &core[8..]));
        }
        "outline-solid" | "outline-dashed" | "outline-dotted" | "outline-double"
        | "outline-hidden" => {
            return Some(format!("outline-style: {};", &core[8..]));
        }
        "ring" => "--tw-ring-width: 3px;",
        "ring-inset" => "--tw-ring-inset: inset;",
        "ring-0" | "ring-1" | "ring-2" | "ring-4" | "ring-8" => {
            return Some(format!("--tw-ring-width: {}px;", &core[5..]));
        }
        _ => return expand_border_radius_prefix(core),
    };
    Some(fixed.to_owned())
}

fn expand_border_radius_prefix(core: &str) -> Option<String> {
    if let Some(arb) = core.strip_prefix("border-").and_then(unwrap_arbitrary)
        && (arb.ends_with("px") || arb.ends_with("rem") || arb.ends_with("em"))
    {
        return Some(format!("border-width: {arb};"));
    }
    if let Some(r) = core.strip_prefix("rounded-") {
        for (prefix, props) in [
            ("tl-", &["border-top-left-radius"][..]),
            ("tr-", &["border-top-right-radius"][..]),
            ("br-", &["border-bottom-right-radius"][..]),
            ("bl-", &["border-bottom-left-radius"][..]),
            ("t-", &["border-top-left-radius", "border-top-right-radius"][..]),
            ("r-", &["border-top-right-radius", "border-bottom-right-radius"][..]),
            ("b-", &["border-bottom-left-radius", "border-bottom-right-radius"][..]),
            ("l-", &["border-top-left-radius", "border-bottom-left-radius"][..]),
        ] {
            if let Some(tok) = r.strip_prefix(prefix) {
                let v = resolve_radius_token(tok);
                return Some(
                    props.iter().map(|p| format!("{p}: {v};")).collect::<Vec<_>>().join(" "),
                );
            }
        }
        return Some(format!("border-radius: {};", resolve_radius_token(r)));
    }
    if let Some(o) = core.strip_prefix("outline-offset-") {
        let v = parse_tw_dim(o, false)?;
        return Some(format!("outline-offset: {v};"));
    }
    let o = core.strip_prefix("ring-offset-")?;
    if let Some(v) = parse_tw_dim(o, false) {
        return Some(format!("--tw-ring-offset-width: {v};"));
    }
    Some(format!("--tw-ring-offset-color: {};", resolve_tw_color(o)))
}

fn resolve_radius_token(r: &str) -> String {
    if let Some(arb) = unwrap_arbitrary(r) {
        return arb.to_owned();
    }
    match r {
        "none" => "0px".to_owned(),
        "sm" => "4px".to_owned(),
        "md" => "6px".to_owned(),
        "lg" => "8px".to_owned(),
        "xl" => "12px".to_owned(),
        "2xl" => "16px".to_owned(),
        "3xl" => "24px".to_owned(),
        "full" => "999px".to_owned(),
        _ => format!("var(--radius-{r})"),
    }
}
