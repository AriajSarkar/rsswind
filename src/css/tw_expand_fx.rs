//! Typography utility expanders (effects moved to `tw_expand_anim`).

use super::tw_expand::unwrap_arbitrary;
use super::tw_expand_color::resolve_tw_color;
use super::tw_expand_space::parse_tw_dim;

pub(super) fn expand_typography(core: &str) -> Option<String> {
    let fixed = match core {
        "text-xs" => "font-size: 12px; line-height: 16px;",
        "text-sm" => "font-size: 14px; line-height: 20px;",
        "text-base" => "font-size: 16px; line-height: 24px;",
        "text-lg" => "font-size: 18px; line-height: 28px;",
        "text-xl" => "font-size: 20px; line-height: 28px;",
        "text-2xl" => "font-size: 24px; line-height: 32px;",
        "text-3xl" => "font-size: 30px; line-height: 36px;",
        "text-4xl" => "font-size: 36px; line-height: 40px;",
        "text-5xl" => "font-size: 48px; line-height: 48px;",
        "text-6xl" => "font-size: 60px; line-height: 60px;",
        "text-7xl" => "font-size: 72px; line-height: 72px;",
        "text-8xl" => "font-size: 96px; line-height: 96px;",
        "text-9xl" => "font-size: 128px; line-height: 128px;",
        "text-left" | "text-center" | "text-right" | "text-justify" | "text-start" | "text-end" => {
            return Some(format!("text-align: {};", &core[5..]));
        }
        "text-ellipsis" | "text-clip" => return Some(format!("text-overflow: {};", &core[5..])),
        "text-wrap" | "text-nowrap" | "text-balance" | "text-pretty" => {
            return Some(format!("text-wrap: {};", &core[5..]));
        }
        "truncate" => "overflow: hidden; text-overflow: ellipsis; white-space: nowrap;",
        "whitespace-normal"
        | "whitespace-nowrap"
        | "whitespace-pre"
        | "whitespace-pre-wrap"
        | "whitespace-pre-line"
        | "whitespace-break-spaces" => return Some(format!("white-space: {};", &core[11..])),
        "mask-alpha" | "mask-luminance" => return Some(format!("mask-mode: {};", &core[5..])),
        "underline" | "line-through" | "overline" => {
            return Some(format!("text-decoration-line: {core};"));
        }
        "no-underline" => "text-decoration-line: none;",
        "uppercase" | "lowercase" | "capitalize" => {
            return Some(format!("text-transform: {core};"));
        }
        "normal-case" => "text-transform: none;",
        "break-normal" => "word-break: normal;",
        "break-all" => "word-break: break-all;",
        "break-words" => "word-break: break-word;",
        "break-keep" => "word-break: keep-all;",
        "font-sans" => "font-family: ui-sans-serif, system-ui, sans-serif;",
        "font-serif" => "font-family: ui-serif, Georgia, serif;",
        "font-mono" => "font-family: ui-monospace, monospace;",
        "font-thin" => "font-weight: 100;",
        "font-extralight" => "font-weight: 200;",
        "font-light" => "font-weight: 300;",
        "font-normal" => "font-weight: 400;",
        "font-medium" => "font-weight: 500;",
        "font-semibold" => "font-weight: 600;",
        "font-bold" => "font-weight: 700;",
        "font-extrabold" => "font-weight: 800;",
        "font-black" => "font-weight: 900;",
        "italic" => "font-style: italic;",
        "not-italic" => "font-style: normal;",
        "antialiased" => "-webkit-font-smoothing: antialiased;",
        "subpixel-antialiased" => "-webkit-font-smoothing: auto;",
        "normal-nums" | "ordinal" | "slashed-zero" | "lining-nums" | "oldstyle-nums"
        | "proportional-nums" | "tabular-nums" | "diagonal-fractions" | "stacked-fractions" => {
            return Some(format!("font-variant-numeric: {core};"));
        }
        "leading-none" => "line-height: 1;",
        "leading-tight" => "line-height: 1.25;",
        "leading-snug" => "line-height: 1.375;",
        "leading-normal" => "line-height: 1.5;",
        "leading-relaxed" => "line-height: 1.625;",
        "leading-loose" => "line-height: 2;",
        "tracking-tighter" => "letter-spacing: -0.05em;",
        "tracking-tight" => "letter-spacing: -0.025em;",
        "tracking-normal" => "letter-spacing: 0em;",
        "tracking-wide" => "letter-spacing: 0.025em;",
        "tracking-wider" => "letter-spacing: 0.05em;",
        "tracking-widest" => "letter-spacing: 0.1em;",
        "wrap-normal" | "wrap-break-word" | "wrap-anywhere" => {
            return Some(format!("overflow-wrap: {};", &core[5..]));
        }
        _ => return expand_typography_prefix(core),
    };
    Some(fixed.to_owned())
}

fn expand_typography_prefix(core: &str) -> Option<String> {
    if let Some(sz) = core.strip_prefix("text-").and_then(unwrap_arbitrary)
        && (sz.contains("px")
            || sz.contains("rem")
            || sz.contains("em")
            || sz.contains("clamp")
            || sz.contains("vw")
            || sz.contains("vh")
            || sz.contains("ch")
            || sz.contains('%'))
    {
        return Some(format!("font-size: {};", sz.replace('_', " ")));
    }
    if let Some(ff) = core.strip_prefix("font-features-").and_then(unwrap_arbitrary) {
        return Some(format!("font-feature-settings: {};", ff.replace('_', " ")));
    }
    if let Some(ff) = core.strip_prefix("font-").and_then(unwrap_arbitrary) {
        return Some(format!("font-family: {};", ff.replace('_', " ")));
    }
    if let Some(lh) = core.strip_prefix("leading-") {
        return Some(format!("line-height: {};", parse_tw_dim(lh, true)?));
    }
    let (neg, rest) = core.strip_prefix('-').map_or((false, core), |s| (true, s));
    let sign = if neg {
        "-"
    } else {
        ""
    };
    if let Some(tr) = rest.strip_prefix("tracking-").and_then(unwrap_arbitrary) {
        return Some(format!("letter-spacing: {sign}{};", tr.replace('_', " ")));
    }
    if let Some(ind) = rest.strip_prefix("indent-") {
        return Some(format!("text-indent: {sign}{};", parse_tw_dim(ind, false)?));
    }
    if neg {
        return None;
    }
    if let Some(lc) = core.strip_prefix("line-clamp-") {
        let v = if lc == "none" {
            "none"
        } else {
            let _ = lc.parse::<u16>().ok()?;
            lc
        };
        return Some(format!("line-clamp: {v};"));
    }
    if let Some(off) = core.strip_prefix("underline-offset-") {
        let v = if off == "auto" {
            "auto".to_owned()
        } else if let Some(arb) = unwrap_arbitrary(off) {
            arb.to_owned()
        } else {
            format!("{}px", off.parse::<f32>().ok()?)
        };
        return Some(format!("text-underline-offset: {v};"));
    }
    if let Some(dec) = core.strip_prefix("decoration-") {
        return match dec {
            "solid" | "dashed" | "dotted" | "double" | "wavy" => {
                Some(format!("text-decoration-style: {dec};"))
            }
            "auto" | "from-font" => Some(format!("text-decoration-thickness: {dec};")),
            d if d.parse::<f32>().is_ok() => Some(format!("text-decoration-thickness: {d}px;")),
            _ => Some(format!("text-decoration-color: {};", resolve_tw_color(dec))),
        };
    }
    let tab = core.strip_prefix("tab-")?;
    let n = tab.parse::<u32>().ok()?;
    Some(format!("tab-size: {n};"))
}
