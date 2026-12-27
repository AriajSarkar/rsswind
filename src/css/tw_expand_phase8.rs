//! Phase 8A Tailwind v4 expanders: bg/mask geometry, inset-shadow/ring, 3D, list, hints.

use super::tw_expand::unwrap_arbitrary;
use super::tw_expand_color::resolve_tw_color;
use super::tw_expand_space::parse_tw_dim;

pub(super) fn expand_phase8_util(core: &str) -> Option<String> {
    let fixed = match core {
        "contents" => "display: contents;",
        "flow-root" => "display: flow-root;",
        "bg-auto" => "background-size: auto;",
        "bg-cover" => "background-size: cover;",
        "bg-contain" => "background-size: contain;",
        "bg-repeat" => "background-repeat: repeat;",
        "bg-no-repeat" => "background-repeat: no-repeat;",
        "bg-repeat-x" => "background-repeat: repeat-x;",
        "bg-repeat-y" => "background-repeat: repeat-y;",
        "bg-repeat-round" => "background-repeat: round;",
        "bg-repeat-space" => "background-repeat: space;",
        "bg-fixed" => "background-attachment: fixed;",
        "bg-local" => "background-attachment: local;",
        "bg-scroll" => "background-attachment: scroll;",
        "bg-origin-border" => "background-origin: border-box;",
        "bg-origin-padding" => "background-origin: padding-box;",
        "bg-origin-content" => "background-origin: content-box;",
        "bg-center" => "background-position: center;",
        "bg-top" => "background-position: top;",
        "bg-bottom" => "background-position: bottom;",
        "bg-left" => "background-position: left;",
        "bg-right" => "background-position: right;",
        "bg-top-left" | "bg-left-top" => "background-position: left top;",
        "bg-top-right" | "bg-right-top" => "background-position: right top;",
        "bg-bottom-left" | "bg-left-bottom" => "background-position: left bottom;",
        "bg-bottom-right" | "bg-right-bottom" => "background-position: right bottom;",
        "bg-none" => "background-image: none;",
        "mask-add" => "mask-composite: add;",
        "mask-subtract" => "mask-composite: subtract;",
        "mask-intersect" => "mask-composite: intersect;",
        "mask-exclude" => "mask-composite: exclude;",
        "mask-auto" => "mask-size: auto;",
        "mask-cover" => "mask-size: cover;",
        "mask-contain" => "mask-size: contain;",
        "mask-repeat" => "mask-repeat: repeat;",
        "mask-no-repeat" => "mask-repeat: no-repeat;",
        "mask-repeat-x" => "mask-repeat: repeat-x;",
        "mask-repeat-y" => "mask-repeat: repeat-y;",
        "mask-repeat-round" => "mask-repeat: round;",
        "mask-repeat-space" => "mask-repeat: space;",
        "mask-origin-border" => "mask-origin: border-box;",
        "mask-origin-padding" => "mask-origin: padding-box;",
        "mask-origin-content" => "mask-origin: content-box;",
        "mask-clip-border" => "mask-clip: border-box;",
        "mask-clip-padding" => "mask-clip: padding-box;",
        "mask-clip-content" => "mask-clip: content-box;",
        "list-none" => "list-style-type: none;",
        "list-disc" => "list-style-type: disc;",
        "list-circle" => "list-style-type: circle;",
        "list-square" => "list-style-type: square;",
        "list-decimal" => "list-style-type: decimal;",
        "list-inside" => "list-style-position: inside;",
        "list-outside" => "list-style-position: outside;",
        "hyphens-none" => "hyphens: none;",
        "hyphens-manual" => "hyphens: manual;",
        "hyphens-auto" => "hyphens: auto;",
        "skip-ink-none" | "decoration-skip-ink-none" => "text-decoration-skip-ink: none;",
        "skip-ink-auto" | "decoration-skip-ink-auto" => "text-decoration-skip-ink: auto;",
        "appearance-none" => "appearance: none;",
        "appearance-auto" => "appearance: auto;",
        "forced-color-adjust-none" => "forced-color-adjust: none;",
        "forced-color-adjust-auto" => "forced-color-adjust: auto;",
        "will-change-auto" => "will-change: auto;",
        "will-change-scroll" => "will-change: scroll-position;",
        "will-change-contents" => "will-change: contents;",
        "will-change-transform" => "will-change: transform;",
        "will-change-opacity" => "will-change: opacity;",
        "inset-shadow-2xs" => "box-shadow: inset 0px 1px 0px rgba(0, 0, 0, 0.08);",
        "inset-shadow-xs" => "box-shadow: inset 0px 1px 1px rgba(0, 0, 0, 0.12);",
        "inset-shadow-sm" => "box-shadow: inset 0px 2px 4px rgba(0, 0, 0, 0.2);",
        "inset-shadow-none" => "box-shadow: none;",
        "inset-ring" => "--tw-ring-inset: inset; --tw-ring-width: 1px;",
        "inset-ring-0" | "inset-ring-1" | "inset-ring-2" | "inset-ring-4" | "inset-ring-8" => {
            return Some(format!("--tw-ring-inset: inset; --tw-ring-width: {}px;", &core[11..]));
        }
        "font-stretch-normal" => "font-stretch: normal;",
        "font-stretch-ultra-condensed" => "font-stretch: ultra-condensed;",
        "font-stretch-extra-condensed" => "font-stretch: extra-condensed;",
        "font-stretch-condensed" => "font-stretch: condensed;",
        "font-stretch-semi-condensed" => "font-stretch: semi-condensed;",
        "font-stretch-semi-expanded" => "font-stretch: semi-expanded;",
        "font-stretch-expanded" => "font-stretch: expanded;",
        "font-stretch-extra-expanded" => "font-stretch: extra-expanded;",
        "font-stretch-ultra-expanded" => "font-stretch: ultra-expanded;",
        "perspective-none" => "perspective: none;",
        "perspective-dramatic" => "perspective: 100px;",
        "perspective-near" => "perspective: 300px;",
        "perspective-normal" => "perspective: 500px;",
        "perspective-midrange" => "perspective: 800px;",
        "perspective-distant" => "perspective: 1200px;",
        "mask-radial-at-center" => "mask-position: center;",
        "mask-radial-at-top" => "mask-position: top;",
        "mask-radial-at-bottom" => "mask-position: bottom;",
        "mask-radial-at-left" => "mask-position: left;",
        "mask-radial-at-right" => "mask-position: right;",
        _ => return expand_phase8_prefix(core),
    };
    Some(fixed.to_owned())
}

fn expand_phase8_prefix(core: &str) -> Option<String> {
    if let Some(m) = core.strip_prefix("bg-blend-") {
        return is_valid_blend(m).then(|| format!("background-blend-mode: {m};"));
    }
    if let Some(m) = core.strip_prefix("mix-blend-") {
        return is_valid_blend(m).then(|| format!("mix-blend-mode: {m};"));
    }
    if let Some(n) = core.strip_prefix("backdrop-opacity-") {
        let pct = n.parse::<f32>().ok()?;
        return Some(format!("backdrop-filter: opacity({pct}%);"));
    }
    if let Some(p) = core.strip_prefix("font-stretch-") {
        return Some(format!("font-stretch: {};", unwrap_arbitrary(p).unwrap_or(p)));
    }
    if let Some(p) = core.strip_prefix("perspective-").and_then(unwrap_arbitrary) {
        return Some(format!("perspective: {p};"));
    }
    if let Some(c) = core.strip_prefix("inset-ring-") {
        return Some(format!("--tw-ring-inset: inset; --tw-ring-color: {};", resolve_tw_color(c)));
    }
    if let Some(s) = core.strip_prefix("inset-shadow-") {
        if let Some(arb) = unwrap_arbitrary(s) {
            return Some(format!("box-shadow: inset {};", arb.replace('_', " ")));
        }
        return Some(format!("--tw-inset-shadow-color: {};", resolve_tw_color(s)));
    }
    if let Some(url) = core.strip_prefix("bg-").and_then(unwrap_arbitrary)
        && url.starts_with("url(")
    {
        return Some(format!("background-image: {url};"));
    }
    if let Some(sz) = core.strip_prefix("mask-size-").and_then(unwrap_arbitrary) {
        return Some(format!("mask-size: {};", sz.replace('_', " ")));
    }
    if let Some(a) = core.strip_prefix("mask-linear-") {
        let deg = a.parse::<f32>().ok()?;
        return Some(format!(
            "mask-image: linear-gradient({deg}deg, rgba(0,0,0,1), rgba(0,0,0,0));"
        ));
    }
    if core.starts_with("mask-t-from-") {
        return Some(
            "mask-image: linear-gradient(to top, rgba(0,0,0,1), rgba(0,0,0,0));".to_owned(),
        );
    }
    if core.starts_with("mask-l-from-") {
        return Some(
            "mask-image: linear-gradient(to left, rgba(0,0,0,1), rgba(0,0,0,0));".to_owned(),
        );
    }
    if core.starts_with("mask-r-from-") {
        return Some(
            "mask-image: linear-gradient(to right, rgba(0,0,0,1), rgba(0,0,0,0));".to_owned(),
        );
    }
    if core == "mask-radial" || core.starts_with("mask-radial-from-") {
        return Some(
            "mask-image: radial-gradient(circle, rgba(0,0,0,1), rgba(0,0,0,0));".to_owned(),
        );
    }
    if core == "mask-conic" || core.starts_with("mask-conic-from-") {
        return Some("mask-image: conic-gradient(rgba(0,0,0,1), rgba(0,0,0,0));".to_owned());
    }
    expand_3d_transform_util(core)
}

fn expand_3d_transform_util(core: &str) -> Option<String> {
    let (neg, rest) = core.strip_prefix('-').map_or((false, core), |s| (true, s));
    let sign = if neg {
        "-"
    } else {
        ""
    };
    if let Some(z) = rest.strip_prefix("translate-z-") {
        return Some(format!("transform: translateZ({sign}{});", parse_tw_dim(z, false)?));
    }
    for (p, fn_name) in [("rotate-x-", "rotateX"), ("rotate-y-", "rotateY")] {
        if let Some(deg) = rest.strip_prefix(p) {
            let v = unwrap_arbitrary(deg).map_or_else(|| format!("{sign}{deg}deg"), str::to_owned);
            return Some(format!("transform: {fn_name}({v});"));
        }
    }
    None
}

pub(super) fn is_valid_blend(m: &str) -> bool {
    matches!(
        m,
        "normal"
            | "multiply"
            | "screen"
            | "overlay"
            | "darken"
            | "lighten"
            | "color-dodge"
            | "color-burn"
            | "hard-light"
            | "soft-light"
            | "difference"
            | "exclusion"
            | "hue"
            | "saturation"
            | "color"
            | "luminosity"
            | "plus-darker"
            | "plus-lighter"
    )
}
