//! Fast subject-selector bucket index for O(matching rules) CSS cascade lookups.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use super::Stylesheet;
use super::cascade::CascadeRule;
use super::intern::{CssInterner, selector_bucket_key};
use super::media::CustomVariant;
use super::palette::build_theme_map_arc;
use super::selector::ElementState;

/// Pre-indexed rule buckets, bounded atom interner, and cached theme variables for [`Stylesheet`].
#[derive(Debug, Clone, Default)]
pub struct RuleIndex {
    pub(crate) theme_vars: Arc<BTreeMap<String, String>>,
    pub(crate) has_starting_style: bool,
    has_interactive_rules: bool,
    base_rule_count: usize,
    delta_rule_count: usize,
    interner: CssInterner,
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
            theme_vars: build_theme_map_arc(sheet),
            has_starting_style: false,
            has_interactive_rules: false,
            base_rule_count: sheet.cascade_rules.len(),
            delta_rule_count: 0,
            interner: CssInterner::new(),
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
            idx.index_one_rule(rule_idx, rule, &sheet.custom_variants, &interactive_variants);
        }
        idx
    }

    /// Incrementally indexes newly appended rules starting at `start_idx` (zero full rebuild!).
    ///
    /// Returns `true` if compaction via [`Self::from_stylesheet`] is recommended
    /// (`delta_rule_count > 2 * base_rule_count.max(1)`).
    pub fn insert_rule_delta(&mut self, sheet: &Stylesheet, start_idx: usize) -> bool {
        let interactive_variants: BTreeSet<&str> = sheet
            .custom_variants
            .iter()
            .filter(|v| selector_is_interactive(&v.selector_template))
            .map(|v| v.name.as_str())
            .collect();
        for (offset, rule) in sheet.cascade_rules.iter().skip(start_idx).enumerate() {
            self.index_one_rule(
                start_idx + offset,
                rule,
                &sheet.custom_variants,
                &interactive_variants,
            );
            self.delta_rule_count = self.delta_rule_count.saturating_add(1);
        }
        self.needs_compaction()
    }

    /// Appends `rules` directly into both `sheet` and `self`, avoiding full clone/re-index.
    ///
    /// Returns `true` if compaction is recommended after the append.
    pub fn append_rules(&mut self, sheet: &mut Stylesheet, rules: Vec<CascadeRule>) -> bool {
        if rules.is_empty() {
            return self.needs_compaction();
        }
        let start = sheet.cascade_rules.len();
        for (offset, mut rule) in rules.into_iter().enumerate() {
            rule.source_order = start + offset;
            sheet.cascade_rules.push(rule);
        }
        self.insert_rule_delta(sheet, start)
    }

    /// Returns `true` when incremental delta growth exceeds `2 * base_rule_count`.
    #[must_use]
    pub const fn needs_compaction(&self) -> bool {
        let base = if self.base_rule_count == 0 {
            1
        } else {
            self.base_rule_count
        };
        self.delta_rule_count > base.saturating_mul(2)
    }

    /// Applies token overrides into `theme_vars` via copy-on-write (`O(overrides)`).
    pub fn override_theme_tokens<'a>(
        &mut self,
        overrides: impl IntoIterator<Item = (&'a str, &'a str)>,
    ) {
        let map = Arc::make_mut(&mut self.theme_vars);
        for (name, value) in overrides {
            let key = if name.starts_with("--") {
                name.to_owned()
            } else {
                format!("--{name}")
            };
            map.insert(key, value.to_owned());
        }
    }

    /// Returns the number of atoms retained in the bounded interner.
    #[must_use]
    pub const fn interned_atom_count(&self) -> usize {
        self.interner.len()
    }

    fn index_one_rule(
        &mut self,
        rule_idx: usize,
        rule: &CascadeRule,
        custom_variants: &[CustomVariant],
        interactive_variants: &BTreeSet<&str>,
    ) {
        if rule.starting_style {
            self.has_starting_style = true;
        }
        if !self.has_interactive_rules
            && (selector_is_interactive(&rule.selector)
                || interactive_variants.iter().any(|name| rule.selector.contains(name)))
        {
            self.has_interactive_rules = true;
        }
        match selector_bucket_key(&rule.selector, custom_variants) {
            Bucket::Class(cls) => {
                let _ = self.interner.intern(&cls);
                self.by_class.entry(cls).or_default().push(rule_idx);
            }
            Bucket::Id(id) => {
                let _ = self.interner.intern(&id);
                self.by_id.entry(id).or_default().push(rule_idx);
            }
            Bucket::Tag(tag) => {
                let _ = self.interner.intern(&tag);
                self.by_tag.entry(tag).or_default().push(rule_idx);
            }
            Bucket::Universal => self.universal.push(rule_idx),
        }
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

pub(super) enum Bucket {
    Class(String),
    Id(String),
    Tag(String),
    Universal,
}

fn selector_is_interactive(selector: &str) -> bool {
    const PSEUDOS: &[&str] = &[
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
    ];
    let lower = selector.to_ascii_lowercase();
    PSEUDOS.iter().any(|pseudo| lower.contains(pseudo))
}
