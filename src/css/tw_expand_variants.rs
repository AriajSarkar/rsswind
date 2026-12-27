//! Tailwind v4 variant prefix parser (rejects unknown variants instead of dropping them!).

use std::fmt::Write as _;

pub(super) fn build_selector_for_base(
    base_sel: &str,
    variants: &[&str],
) -> Option<(String, Option<String>, Option<String>)> {
    let mut sel = base_sel.to_owned();
    let mut prefix = String::new();
    let mut suffix = String::new();
    let mut media_parts: Vec<String> = Vec::new();
    let mut container_parts: Vec<String> = Vec::new();
    for &var in variants {
        if !apply_single_variant(
            var,
            &mut sel,
            &mut prefix,
            &mut suffix,
            &mut media_parts,
            &mut container_parts,
        ) {
            return None;
        }
    }
    let full = format!("{prefix}{sel}{suffix}");
    let media = (!media_parts.is_empty()).then(|| media_parts.join(" and "));
    let container = (!container_parts.is_empty()).then(|| container_parts.join(" and "));
    Some((full, media, container))
}

fn apply_single_variant(
    var: &str,
    sel: &mut String,
    prefix: &mut String,
    suffix: &mut String,
    media_parts: &mut Vec<String>,
    container_parts: &mut Vec<String>,
) -> bool {
    match var {
        "hover" => sel.push_str(":hover"),
        "focus" => sel.push_str(":focus"),
        "focus-within" => sel.push_str(":focus-within"),
        "focus-visible" => sel.push_str(":focus-visible"),
        "active" => sel.push_str(":active"),
        "disabled" => sel.push_str(":disabled"),
        "enabled" => sel.push_str(":enabled"),
        "checked" => sel.push_str(":checked"),
        "indeterminate" => sel.push_str(":indeterminate"),
        "required" => sel.push_str(":required"),
        "invalid" => sel.push_str(":invalid"),
        "valid" => sel.push_str(":valid"),
        "read-only" => sel.push_str(":read-only"),
        "open" => sel.push_str(":open"),
        "first" => sel.push_str(":first-child"),
        "last" => sel.push_str(":last-child"),
        "only" => sel.push_str(":only-child"),
        "odd" => sel.push_str(":nth-child(odd)"),
        "even" => sel.push_str(":nth-child(even)"),
        "first-of-type" => sel.push_str(":first-of-type"),
        "last-of-type" => sel.push_str(":last-of-type"),
        "only-of-type" => sel.push_str(":only-of-type"),
        "placeholder-shown" => sel.push_str(":placeholder-shown"),
        "empty" => sel.push_str(":empty"),
        "selection" => suffix.push_str("::selection"),
        "placeholder" => suffix.push_str("::placeholder"),
        "*" => suffix.push_str(" > *"),
        "**" => suffix.push_str(" *"),
        "rtl" => sel.push_str(":dir(rtl)"),
        "ltr" => sel.push_str(":dir(ltr)"),
        "before" => suffix.push_str("::before"),
        "after" => suffix.push_str("::after"),
        "marker" => suffix.push_str("::marker"),
        "dark" => media_parts.push("(prefers-color-scheme: dark)".to_owned()),
        "motion-reduce" => media_parts.push("(prefers-reduced-motion: reduce)".to_owned()),
        "motion-safe" => media_parts.push("(prefers-reduced-motion: no-preference)".to_owned()),
        "any-hover" => media_parts.push("(any-hover: hover)".to_owned()),
        "pointer-fine" => media_parts.push("(pointer: fine)".to_owned()),
        "pointer-coarse" => media_parts.push("(pointer: coarse)".to_owned()),
        "any-pointer-fine" => media_parts.push("(any-pointer: fine)".to_owned()),
        "any-pointer-coarse" => media_parts.push("(any-pointer: coarse)".to_owned()),
        "sm" => media_parts.push("(min-width: 640px)".to_owned()),
        "md" => media_parts.push("(min-width: 768px)".to_owned()),
        "lg" => media_parts.push("(min-width: 1024px)".to_owned()),
        "xl" => media_parts.push("(min-width: 1280px)".to_owned()),
        "2xl" => media_parts.push("(min-width: 1536px)".to_owned()),
        "max-sm" => media_parts.push("(max-width: 639.98px)".to_owned()),
        "max-md" => media_parts.push("(max-width: 767.98px)".to_owned()),
        "max-lg" => media_parts.push("(max-width: 1023.98px)".to_owned()),
        "max-xl" => media_parts.push("(max-width: 1279.98px)".to_owned()),
        "max-2xl" => media_parts.push("(max-width: 1535.98px)".to_owned()),
        "@sm" => container_parts.push("(min-width: 24rem)".to_owned()),
        "@md" => container_parts.push("(min-width: 28rem)".to_owned()),
        "@lg" => container_parts.push("(min-width: 32rem)".to_owned()),
        "@xl" => container_parts.push("(min-width: 36rem)".to_owned()),
        "@2xl" => container_parts.push("(min-width: 42rem)".to_owned()),
        "@3xl" => container_parts.push("(min-width: 48rem)".to_owned()),
        "@4xl" => container_parts.push("(min-width: 56rem)".to_owned()),
        "@max-sm" => container_parts.push("(max-width: 23.98rem)".to_owned()),
        "@max-md" => container_parts.push("(max-width: 27.98rem)".to_owned()),
        "@max-lg" => container_parts.push("(max-width: 31.98rem)".to_owned()),
        "@max-xl" => container_parts.push("(max-width: 35.98rem)".to_owned()),
        "@max-2xl" => container_parts.push("(max-width: 41.98rem)".to_owned()),
        "@max-3xl" => container_parts.push("(max-width: 47.98rem)".to_owned()),
        "@max-4xl" => container_parts.push("(max-width: 55.98rem)".to_owned()),
        "group-hover" => prefix.push_str(".group:hover "),
        "group-focus" => prefix.push_str(".group:focus "),
        "group-focus-visible" => prefix.push_str(".group:focus-visible "),
        "group-focus-within" => prefix.push_str(".group:focus-within "),
        "group-active" => prefix.push_str(".group:active "),
        "group-disabled" => prefix.push_str(".group:disabled "),
        "peer-hover" => prefix.push_str(".peer:hover ~ "),
        "peer-checked" => prefix.push_str(".peer:checked ~ "),
        "peer-focus" => prefix.push_str(".peer:focus ~ "),
        "peer-disabled" => prefix.push_str(".peer:disabled ~ "),
        "peer-invalid" => prefix.push_str(".peer:invalid ~ "),
        other => return apply_dynamic_variant(other, sel, prefix),
    }
    true
}

fn apply_dynamic_variant(other: &str, sel: &mut String, _prefix: &mut String) -> bool {
    if let Some(inner) = other.strip_prefix("data-[").and_then(|s| s.strip_suffix(']')) {
        let _ = write!(sel, "[data-{inner}]");
        return true;
    }
    if let Some(inner) = other.strip_prefix("aria-[").and_then(|s| s.strip_suffix(']')) {
        let _ = write!(sel, "[aria-{inner}]");
        return true;
    }
    if let Some(aria) = other.strip_prefix("aria-") {
        let _ = write!(sel, "[aria-{aria}=\"true\"]");
        return true;
    }
    if let Some(inner) = other.strip_prefix("not-[").and_then(|s| s.strip_suffix(']')) {
        let _ = write!(sel, ":not({inner})");
        return true;
    }
    if let Some(inner) = other.strip_prefix("has-[").and_then(|s| s.strip_suffix(']')) {
        let _ = write!(sel, ":has({inner})");
        return true;
    }
    if let Some(inner) = other.strip_prefix("supports-[").and_then(|s| s.strip_suffix(']')) {
        let norm = inner.replace('_', " ");
        return super::media::matches_supports(&if norm.starts_with('(') {
            norm
        } else {
            format!("({norm})")
        });
    }
    false
}
