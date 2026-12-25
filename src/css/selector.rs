//! CSS selector matching, specificity calculation, and DOM/variant state evaluation.

use std::collections::BTreeMap;

use super::media::CustomVariant;
use super::selector_scan::{
    Combinator, for_each_top_level_comma, has_combinator_byte, match_attr, maybe_expand_variant,
    read_balanced, read_ident, tokenize_combinators,
};
use super::selector_spec::max_selector_list_specificity;

/// CSS specificity tuple ordered by `(ids, classes/attrs/pseudos, elements)`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Specificity {
    pub ids: u16,
    pub classes: u16,
    pub elements: u16,
}

impl Specificity {
    #[must_use]
    pub const fn add(self, other: Self) -> Self {
        Self {
            ids: self.ids.saturating_add(other.ids),
            classes: self.classes.saturating_add(other.classes),
            elements: self.elements.saturating_add(other.elements),
        }
    }
}

/// Interactive and structural state of an element evaluated during cascade matching.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub struct ElementState {
    pub tag: String,
    pub id: Option<String>,
    pub classes: Vec<String>,
    pub attrs: BTreeMap<String, String>,
    pub hover: bool,
    pub focus: bool,
    pub focus_visible: bool,
    pub active: bool,
    pub disabled: bool,
    pub checked: bool,
    pub is_first_child: bool,
    pub is_last_child: bool,
    pub is_root: bool,
    pub is_rtl: bool,
    pub ancestors: Vec<ElementState>,
    pub prev_siblings: Vec<ElementState>,
}

impl ElementState {
    #[must_use]
    pub fn with_tag(tag: &str) -> Self {
        Self {
            tag: tag.to_owned(),
            ..Self::default()
        }
    }

    #[must_use]
    pub fn has_class(&self, name: &str) -> bool {
        self.classes.iter().any(|c| c == name)
    }

    /// Returns true if any ancestor with class `group` matches `pseudo` (e.g. `hover`).
    #[must_use]
    pub fn group_has_state(&self, pseudo: &str) -> bool {
        self.ancestors.iter().any(|a| a.has_class("group") && match_pseudo(a, pseudo))
    }

    /// Returns true if any preceding sibling with class `peer` matches `pseudo`.
    #[must_use]
    pub fn peer_has_state(&self, pseudo: &str) -> bool {
        self.prev_siblings
            .iter()
            .any(|s| s.has_class("peer") && match_pseudo(s, pseudo))
    }
}

/// Matches a comma-separated selector list and returns the highest matching [`Specificity`].
#[must_use]
pub fn match_selector_list(
    selector_list: &str,
    elem: &ElementState,
    variants: &[CustomVariant],
) -> Option<Specificity> {
    let mut best: Option<Specificity> = None;
    for_each_top_level_comma(selector_list, |sel| {
        if let Some(spec) = match_single_selector(sel, elem, variants) {
            best = Some(best.map_or(spec, |b| b.max(spec)));
        }
    });
    best
}

fn match_single_selector(
    selector: &str,
    elem: &ElementState,
    variants: &[CustomVariant],
) -> Option<Specificity> {
    if let Some(exp) = maybe_expand_variant(selector, variants) {
        return match_selector_list(&exp, elem, &[]);
    }
    if !has_combinator_byte(selector) {
        return match_compound(selector, elem, variants);
    }
    let parts = tokenize_combinators(selector);
    let (last_op, last_part) = parts.last()?;
    if *last_op != Combinator::None {
        return None;
    }
    let mut total = match_compound(last_part, elem, variants)?;
    let (mut cur_anc, mut cur_sib) = (elem.ancestors.len(), elem.prev_siblings.len());
    let mut idx = parts.len().saturating_sub(1);
    while idx > 0 {
        let (op, part) = &parts[idx - 1];
        idx -= 1;
        match op {
            Combinator::Descendant => {
                let (next_a, sp) = (0..cur_anc).rev().find_map(|a| {
                    match_compound(part, &elem.ancestors[a], variants).map(|s| (a, s))
                })?;
                cur_anc = next_a;
                total = total.add(sp);
            }
            Combinator::Child => {
                cur_anc = cur_anc.checked_sub(1)?;
                total = total.add(match_compound(part, &elem.ancestors[cur_anc], variants)?);
            }
            Combinator::AdjacentSibling => {
                cur_sib = cur_sib.checked_sub(1)?;
                total = total.add(match_compound(part, &elem.prev_siblings[cur_sib], variants)?);
            }
            Combinator::GeneralSibling => {
                let (next_s, sp) = (0..cur_sib).rev().find_map(|s| {
                    match_compound(part, &elem.prev_siblings[s], variants).map(|sp| (s, sp))
                })?;
                cur_sib = next_s;
                total = total.add(sp);
            }
            Combinator::None => return None,
        }
    }
    Some(total)
}

fn match_compound(
    compound: &str,
    elem: &ElementState,
    variants: &[CustomVariant],
) -> Option<Specificity> {
    let bytes = compound.as_bytes();
    if bytes.is_empty() {
        return None;
    }
    let mut spec = Specificity::default();
    let mut i = 0_usize;
    while i < bytes.len() {
        match bytes[i] {
            b'*' => i += 1,
            b'.' => {
                let (cls, next) = read_ident(compound, i + 1);
                if cls.is_empty() || !elem.has_class(&cls) {
                    return None;
                }
                spec.classes = spec.classes.saturating_add(1);
                i = next;
            }
            b'#' => {
                let (id, next) = read_ident(compound, i + 1);
                if elem.id.as_deref() != Some(id.as_ref()) {
                    return None;
                }
                spec.ids = spec.ids.saturating_add(1);
                i = next;
            }
            b'[' => {
                let (expr, next) = read_balanced(compound, i, b'[', b']')?;
                if !match_attr(elem, expr) {
                    return None;
                }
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
                    let (a, n) = read_balanced(compound, next, b'(', b')')?;
                    (Some(a), n)
                } else {
                    (None, next)
                };
                i = after_arg;
                if !match_pseudo_with_arg(elem, &pseudo, arg, variants, &mut spec) {
                    return None;
                }
            }
            _ => {
                let (tag, next) = read_ident(compound, i);
                if tag.is_empty() || !elem.tag.eq_ignore_ascii_case(&tag) {
                    return None;
                }
                spec.elements = spec.elements.saturating_add(1);
                i = next;
            }
        }
    }
    Some(spec)
}

fn match_pseudo_with_arg(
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
        return if let Some(a) = arg
            && match_selector_list(a, elem, variants).is_some()
        {
            *spec = spec.add(max_selector_list_specificity(a, variants));
            true
        } else {
            false
        };
    }
    if pseudo.eq_ignore_ascii_case("not") {
        return if let Some(a) = arg
            && match_selector_list(a, elem, variants).is_none()
        {
            *spec = spec.add(max_selector_list_specificity(a, variants));
            true
        } else {
            false
        };
    }
    if match_pseudo(elem, &pseudo.to_ascii_lowercase()) {
        spec.classes = spec.classes.saturating_add(1);
        true
    } else {
        false
    }
}

fn match_pseudo(elem: &ElementState, pseudo: &str) -> bool {
    match pseudo {
        "hover" => elem.hover,
        "focus" => elem.focus || elem.focus_visible,
        "focus-visible" => elem.focus_visible,
        "active" => elem.active,
        "disabled" => elem.disabled,
        "enabled" => !elem.disabled,
        "checked" => elem.checked,
        "first-child" => elem.is_first_child,
        "last-child" => elem.is_last_child,
        "root" => elem.is_root || elem.tag.eq_ignore_ascii_case("html"),
        _ => false,
    }
}
