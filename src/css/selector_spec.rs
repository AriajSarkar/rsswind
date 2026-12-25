//! CSS Selectors 4 specificity computation for `:is()`, `:not()`, `:where()`, and variants.

use super::media::CustomVariant;
use super::selector::Specificity;
use super::selector_scan::{
    for_each_top_level_comma, has_combinator_byte, maybe_expand_variant, read_balanced, read_ident,
    tokenize_combinators,
};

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
                if pseudo.eq_ignore_ascii_case("is") || pseudo.eq_ignore_ascii_case("not") {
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
