//! Pseudo-class matching (`:where`, `:is`, `:has`, `:not`, `:dir`, `:nth-*`, states).

use super::media::CustomVariant;
use super::selector::{ElementState, Specificity, match_selector_list};
use super::selector_spec::{
    match_an_plus_b, match_structural_pseudo, max_selector_list_specificity,
};

pub(super) fn match_pseudo_with_arg(
    elem: &ElementState,
    pseudo: &str,
    arg: Option<&str>,
    variants: &[CustomVariant],
    spec: &mut Specificity,
) -> bool {
    if pseudo.eq_ignore_ascii_case("where") {
        return arg.is_some_and(|a| match_selector_list(a, elem, variants).is_some());
    }
    if pseudo.eq_ignore_ascii_case("is") {
        let Some(a) = arg.filter(|a| match_selector_list(a, elem, variants).is_some()) else {
            return false;
        };
        *spec = spec.add(max_selector_list_specificity(a, variants));
        return true;
    }
    if pseudo.eq_ignore_ascii_case("has") {
        let Some(a) = arg.filter(|a| has_matching_descendant(&elem.descendants, a, variants))
        else {
            return false;
        };
        *spec = spec.add(max_selector_list_specificity(a, variants));
        return true;
    }
    if pseudo.eq_ignore_ascii_case("dir") {
        let dir_ok = match arg.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
            Some("rtl") => elem.is_rtl,
            Some("ltr") => !elem.is_rtl,
            _ => false,
        };
        if dir_ok {
            spec.classes = spec.classes.saturating_add(1);
        }
        return dir_ok;
    }
    if pseudo.eq_ignore_ascii_case("not") {
        let Some(a) = arg.filter(|a| match_selector_list(a, elem, variants).is_none()) else {
            return false;
        };
        *spec = spec.add(max_selector_list_specificity(a, variants));
        return true;
    }
    if pseudo.eq_ignore_ascii_case("nth-child") {
        let idx = if elem.sibling_count > 0 {
            elem.sibling_index + 1
        } else {
            elem.prev_siblings.len() + 1
        };
        return match_indexed(arg, idx, spec);
    }
    if pseudo.eq_ignore_ascii_case("nth-last-child") {
        let Some(from_end) = (elem.sibling_count > 0)
            .then(|| elem.sibling_count.saturating_sub(elem.sibling_index))
            .or_else(|| elem.is_last_child.then_some(1))
        else {
            return false;
        };
        return match_indexed(arg, from_end, spec);
    }
    if pseudo.eq_ignore_ascii_case("nth-of-type") {
        return elem.type_count > 0 && match_indexed(arg, elem.type_index + 1, spec);
    }
    if pseudo.eq_ignore_ascii_case("nth-last-of-type") {
        let Some(from_end) =
            (elem.type_count > 0).then(|| elem.type_count.saturating_sub(elem.type_index))
        else {
            return false;
        };
        return match_indexed(arg, from_end, spec);
    }
    if match_pseudo(elem, &pseudo.to_ascii_lowercase()) {
        spec.classes = spec.classes.saturating_add(1);
        true
    } else {
        false
    }
}

fn match_indexed(arg: Option<&str>, one_based: usize, spec: &mut Specificity) -> bool {
    if arg.is_some_and(|a| match_an_plus_b(a, one_based)) {
        spec.classes = spec.classes.saturating_add(1);
        true
    } else {
        false
    }
}

fn has_matching_descendant(
    descendants: &[ElementState],
    selector_list: &str,
    variants: &[CustomVariant],
) -> bool {
    descendants.iter().any(|d| {
        match_selector_list(selector_list, d, variants).is_some()
            || has_matching_descendant(&d.descendants, selector_list, variants)
    })
}

pub(super) fn match_pseudo(elem: &ElementState, pseudo: &str) -> bool {
    match pseudo {
        "hover" => elem.hover,
        "focus" => elem.focus || elem.focus_visible,
        "focus-within" => elem.focus_within || elem.focus || elem.focus_visible,
        "focus-visible" => elem.focus_visible,
        "active" => elem.active,
        "disabled" => elem.disabled,
        "enabled" => !elem.disabled,
        "checked" => elem.checked,
        "open" => elem.open || elem.attrs.contains_key("open"),
        "required" => elem.required || elem.attrs.contains_key("required"),
        "invalid" => elem.invalid || elem.attrs.get("aria-invalid").is_some_and(|v| v == "true"),
        "valid" => !elem.invalid && elem.attrs.get("aria-invalid").is_none_or(|v| v != "true"),
        "read-only" => elem.read_only || elem.attrs.contains_key("readonly"),
        "root" => elem.is_root || elem.tag.eq_ignore_ascii_case("html"),
        _ => match_structural_pseudo(elem, pseudo),
    }
}
