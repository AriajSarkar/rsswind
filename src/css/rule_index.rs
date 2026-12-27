//! Fast subject-selector bucket index for O(matching rules) CSS cascade lookups.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use super::Stylesheet;
use super::media::CustomVariant;
use super::palette::build_theme_map;
use super::selector::ElementState;
use super::selector_scan::{for_each_top_level_comma, read_ident, tokenize_combinators};

/// Pre-indexed rule buckets and cached theme variables derived from a [`Stylesheet`].
#[derive(Debug, Clone, Default)]
pub struct RuleIndex {
    pub(crate) theme_vars: Arc<BTreeMap<String, String>>,
    pub(crate) has_starting_style: bool,
    has_interactive_rules: bool,
    by_class: HashMap<String, Vec<usize>>,
    by_id: HashMap<String, Vec<usize>>,
    by_tag: HashMap<String, Vec<usize>>,
    universal: Vec<usize>,
}

impl RuleIndex {
    /// Builds a selector lookup index and theme-variable cache for `sheet`.
    #[must_use]
    pub fn from_stylesheet(sheet: &Stylesheet) -> Self {
        let mut idx = Self {
            theme_vars: Arc::new(build_theme_map(sheet)),
            has_starting_style: false,
            has_interactive_rules: false,
            by_class: HashMap::new(),
            by_id: HashMap::new(),
            by_tag: HashMap::new(),
            universal: Vec::new(),
        };
        let interactive_variants: BTreeSet<&str> = sheet
            .custom_variants
            .iter()
            .filter(|v| selector_is_interactive(&v.selector_template))
            .map(|v| v.name.as_str())
            .collect();
        for (rule_idx, rule) in sheet.cascade_rules.iter().enumerate() {
            if rule.starting_style {
                idx.has_starting_style = true;
            }
            if !idx.has_interactive_rules
                && (selector_is_interactive(&rule.selector)
                    || interactive_variants.iter().any(|name| rule.selector.contains(name)))
            {
                idx.has_interactive_rules = true;
            }
            match subject_bucket(&rule.selector, &sheet.custom_variants) {
                Bucket::Class(cls) => idx.by_class.entry(cls).or_default().push(rule_idx),
                Bucket::Id(id) => idx.by_id.entry(id).or_default().push(rule_idx),
                Bucket::Tag(tag) => idx.by_tag.entry(tag).or_default().push(rule_idx),
                Bucket::Universal => idx.universal.push(rule_idx),
            }
        }
        idx
    }

    /// Returns `true` if any rule in the indexed stylesheet targets pointer/focus pseudo-states.
    #[must_use]
    pub const fn has_interactive_rules(&self) -> bool {
        self.has_interactive_rules
    }

    /// Collects candidate rule indices that could possibly match `elem`.
    pub fn gather_candidates(&self, elem: &ElementState, out: &mut Vec<usize>) {
        out.clear();
        out.extend_from_slice(&self.universal);
        if let Some(id) = elem.id.as_deref()
            && let Some(list) = self.by_id.get(id)
        {
            out.extend_from_slice(list);
        }
        let tag_lower: Cow<'_, str> = if elem.tag.bytes().any(|b| b.is_ascii_uppercase()) {
            Cow::Owned(elem.tag.to_ascii_lowercase())
        } else {
            Cow::Borrowed(&elem.tag)
        };
        if let Some(list) = self.by_tag.get(tag_lower.as_ref()) {
            out.extend_from_slice(list);
        }
        for cls in &elem.classes {
            if let Some(list) = self.by_class.get(cls) {
                out.extend_from_slice(list);
            }
        }
    }
}

enum Bucket {
    Class(String),
    Id(String),
    Tag(String),
    Universal,
}

fn selector_is_interactive(selector: &str) -> bool {
    let lower = selector.to_ascii_lowercase();
    [
        ":hover",
        ":active",
        ":focus",
        ":focus-visible",
        ":focus-within",
        ":checked",
        ":open",
        ":required",
        ":invalid",
        ":read-only",
    ]
    .iter()
    .any(|pseudo| lower.contains(pseudo))
}

fn subject_bucket(selector_list: &str, variants: &[CustomVariant]) -> Bucket {
    let mut single: Option<&str> = None;
    let mut count = 0_usize;
    for_each_top_level_comma(selector_list, |sel| {
        if count == 0 {
            single = Some(sel);
        }
        count += 1;
    });
    let Some(selector) = single.filter(|_| count == 1) else {
        return Bucket::Universal;
    };
    let tokens = tokenize_combinators(selector);
    let Some((_, last)) = tokens.last().copied() else {
        return Bucket::Universal;
    };
    let bytes = last.as_bytes();
    let mut best_class: Option<String> = None;
    let mut found_id: Option<String> = None;
    let mut found_tag: Option<String> = None;
    let (mut i, mut paren, mut bracket) = (0_usize, 0_usize, 0_usize);
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b'(' => {
                paren += 1;
                i += 1;
            }
            b')' => {
                paren = paren.saturating_sub(1);
                i += 1;
            }
            b'[' => {
                bracket += 1;
                i += 1;
            }
            b']' => {
                bracket = bracket.saturating_sub(1);
                i += 1;
            }
            b'.' if paren == 0 && bracket == 0 => {
                let (cls, next) = read_ident(last, i + 1);
                if next == i + 1 || cls.is_empty() {
                    return Bucket::Universal;
                }
                if variants
                    .iter()
                    .any(|v| cls.strip_prefix(v.name.as_str()).is_some_and(|r| r.starts_with(':')))
                {
                    return Bucket::Universal;
                }
                if best_class.as_ref().is_none_or(|b| cls.len() > b.len()) {
                    best_class = Some(cls.into_owned());
                }
                i = next;
            }
            b'#' if paren == 0 && bracket == 0 => {
                let (id, next) = read_ident(last, i + 1);
                if next == i + 1 || id.is_empty() {
                    return Bucket::Universal;
                }
                found_id = Some(id.into_owned());
                i = next;
            }
            b':' if paren == 0 && bracket == 0 => {
                let start = if bytes.get(i + 1) == Some(&b':') {
                    i + 2
                } else {
                    i + 1
                };
                let (_, next) = read_ident(last, start);
                i = next.max(i + 1);
            }
            b'*' if paren == 0 && bracket == 0 => i += 1,
            b if paren == 0 && bracket == 0 && i == 0 && b.is_ascii_alphabetic() => {
                let (tag, next) = read_ident(last, i);
                if !tag.is_empty() {
                    found_tag = Some(tag.to_ascii_lowercase());
                }
                i = next.max(i + 1);
            }
            _ => i += 1,
        }
    }
    if let Some(cls) = best_class {
        Bucket::Class(cls)
    } else if let Some(id) = found_id {
        Bucket::Id(id)
    } else if let Some(tag) = found_tag {
        Bucket::Tag(tag)
    } else {
        Bucket::Universal
    }
}
