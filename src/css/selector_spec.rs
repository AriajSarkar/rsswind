//! CSS Selectors 4 specificity computation for `:is()`, `:not()`, `:where()`, and variants.

use super::media::CustomVariant;
use super::selector::{ElementState, Specificity};
use super::selector_scan::{
    for_each_top_level_comma, has_combinator_byte, maybe_expand_variant, read_balanced, read_ident,
    tokenize_combinators,
};

pub(super) fn match_structural_pseudo(elem: &ElementState, pseudo: &str) -> bool {
    let has_sib = elem.sibling_count > 0;
    let has_type = elem.type_count > 0;
    match pseudo {
        "first-child" => (has_sib && elem.sibling_index == 0) || (!has_sib && elem.is_first_child),
        "last-child" => {
            (has_sib && elem.sibling_index + 1 == elem.sibling_count)
                || (!has_sib && elem.is_last_child)
        }
        "only-child" => {
            (has_sib && elem.sibling_count == 1)
                || (!has_sib && elem.is_first_child && elem.is_last_child)
        }
        "first-of-type" => {
            (has_type && elem.type_index == 0)
                || (!has_type
                    && !elem.prev_siblings.iter().any(|s| s.tag.eq_ignore_ascii_case(&elem.tag)))
        }
        "last-of-type" => {
            (has_type && elem.type_index + 1 == elem.type_count)
                || (!has_type && elem.is_last_child)
        }
        "only-of-type" => {
            (has_type && elem.type_count == 1)
                || (!has_type && elem.is_first_child && elem.is_last_child)
        }
        "empty" => elem.is_empty || elem.attrs.get("data-empty").is_some_and(|v| v == "true"),
        "placeholder-shown" => {
            elem.placeholder_shown
                || elem.attrs.get("data-placeholder-shown").is_some_and(|v| v == "true")
                || elem.attrs.get("value").is_some_and(String::is_empty)
        }
        "indeterminate" => {
            elem.indeterminate || elem.attrs.get("data-indeterminate").is_some_and(|v| v == "true")
        }
        _ => false,
    }
}

/// Structural/An+B matcher used by `:nth-child(...)`.
pub(super) fn match_an_plus_b(raw: &str, one_based_idx: usize) -> bool {
    let t = raw.trim().to_ascii_lowercase().replace(' ', "");
    match t.as_str() {
        "odd" | "2n+1" => one_based_idx % 2 == 1,
        "even" | "2n" => one_based_idx.is_multiple_of(2),
        _ => {
            if let Ok(exact) = t.parse::<usize>() {
                return one_based_idx == exact;
            }
            let Some((a_s, b_s)) = t.split_once('n') else {
                return false;
            };
            let a = match a_s {
                "" | "+" => 1_isize,
                "-" => -1_isize,
                _ => match a_s.parse::<isize>() {
                    Ok(v) => v,
                    Err(_) => return false,
                },
            };
            let b = if b_s.is_empty() {
                0_isize
            } else if let Ok(v) = b_s.parse::<isize>() {
                v
            } else {
                return false;
            };
            let Ok(idx) = isize::try_from(one_based_idx) else {
                return false;
            };
            if a == 0 {
                return idx == b;
            }
            let diff = idx - b;
            diff % a == 0 && diff / a >= 0
        }
    }
}

/// Computes the highest CSS specificity across a comma-separated selector list.
pub(super) fn max_selector_list_specificity(
    selector_list: &str,
    variants: &[CustomVariant],
) -> Specificity {
    let mut best = Specificity::default();
    for_each_top_level_comma(selector_list, |sel| {
        best = best.max(max_single_specificity(sel, variants));
    });
    best
}

fn max_single_specificity(selector: &str, variants: &[CustomVariant]) -> Specificity {
    if let Some(exp) = maybe_expand_variant(selector, variants) {
        return max_selector_list_specificity(&exp, &[]);
    }
    if !has_combinator_byte(selector) {
        return max_compound_specificity(selector, variants);
    }
    let mut total = Specificity::default();
    for (_op, part) in tokenize_combinators(selector) {
        total = total.add(max_compound_specificity(part, variants));
    }
    total
}

fn max_compound_specificity(compound: &str, variants: &[CustomVariant]) -> Specificity {
    let mut spec = Specificity::default();
    let bytes = compound.as_bytes();
    let mut i = 0_usize;
    while i < bytes.len() {
        match bytes[i] {
            b'*' => i += 1,
            b'.' => {
                let (cls, next) = read_ident(compound, i + 1);
                if !cls.is_empty() {
                    spec.classes = spec.classes.saturating_add(1);
                }
                i = next;
            }
            b'#' => {
                let (id, next) = read_ident(compound, i + 1);
                if !id.is_empty() {
                    spec.ids = spec.ids.saturating_add(1);
                }
                i = next;
            }
            b'[' => {
                let Some((_expr, next)) = read_balanced(compound, i, b'[', b']') else {
                    break;
                };
                spec.classes = spec.classes.saturating_add(1);
                i = next;
            }
            b':' => {
                let start = if bytes.get(i + 1) == Some(&b':') {
                    i + 2
                } else {
                    i + 1
                };
                let (pseudo, next) = read_ident(compound, start);
                let (arg, after_arg) = if bytes.get(next) == Some(&b'(') {
                    let Some((a, n)) = read_balanced(compound, next, b'(', b')') else {
                        break;
                    };
                    (Some(a), n)
                } else {
                    (None, next)
                };
                i = after_arg;
                if pseudo.eq_ignore_ascii_case("where") {
                    continue;
                }
                if pseudo.eq_ignore_ascii_case("is")
                    || pseudo.eq_ignore_ascii_case("not")
                    || pseudo.eq_ignore_ascii_case("has")
                {
                    if let Some(a) = arg {
                        spec = spec.add(max_selector_list_specificity(a, variants));
                    }
                } else {
                    spec.classes = spec.classes.saturating_add(1);
                }
            }
            _ => {
                let (tag, next) = read_ident(compound, i);
                if !tag.is_empty() {
                    spec.elements = spec.elements.saturating_add(1);
                } else if next == i {
                    i += 1;
                    continue;
                }
                i = next;
            }
        }
    }
    spec
}
