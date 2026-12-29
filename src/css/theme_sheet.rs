//! Rust-native `styles.rs` theme sheet replacing Vite's `src/index.css`.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use crate::error::Result;
use crate::ui::Node;

use super::tw_expand::{expand_for_selector, expand_individual_classes};
use super::tw_expand_visual::combine_gradient_tokens;
use super::{Stylesheet, parse_stylesheet};

/// Pure-Rust replacement for a Vite global stylesheet (`@theme`, `@layer`, `@utility`).
#[derive(Debug, Clone, Default)]
pub struct ThemeSheet {
    pub(super) tokens: Vec<(String, String)>,
    custom_variants: Vec<(String, String)>,
    base_rules: Vec<(String, String)>,
    utilities: Vec<(String, String)>,
    pub(super) safelisted: Vec<String>,
    raw_blocks: Vec<String>,
}

impl ThemeSheet {
    /// Creates an empty [`ThemeSheet`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a `@theme` color token (`--color-<name>`).
    #[must_use]
    pub fn color(self, name: &str, value: &str) -> Self {
        self.token(&format!("--color-{name}"), value)
    }

    /// Registers a `@theme` border-radius token (`--radius-<name>`).
    #[must_use]
    pub fn radius(self, name: &str, value: &str) -> Self {
        self.token(&format!("--radius-{name}"), value)
    }

    /// Registers a `@theme` font-family token (`--font-<name>`).
    #[must_use]
    pub fn font(self, name: &str, value: &str) -> Self {
        self.token(&format!("--font-{name}"), value)
    }

    /// Registers a `@theme` spacing token (`--spacing-<name>`).
    #[must_use]
    pub fn spacing(self, name: &str, value: &str) -> Self {
        self.token(&format!("--spacing-{name}"), value)
    }

    /// Registers any arbitrary `@theme` custom property token (e.g. `"--color-brand"`).
    #[must_use]
    pub fn token(mut self, name: &str, value: &str) -> Self {
        let key = if name.starts_with("--") {
            name.to_owned()
        } else {
            format!("--{name}")
        };
        self.tokens.push((key, value.to_owned()));
        self
    }

    /// Registers a Tailwind v4 `@custom-variant <name> (<selector>)`.
    #[must_use]
    pub fn custom_variant(mut self, name: &str, selector: &str) -> Self {
        self.custom_variants.push((name.to_owned(), selector.to_owned()));
        self
    }

    /// Adds a `@layer base` rule whose body is authored in Tailwind utility classes.
    #[must_use]
    pub fn base(mut self, selector: &str, tw_classes: &str) -> Self {
        self.base_rules.push((selector.to_owned(), tw_classes.to_owned()));
        self
    }

    /// Registers a reusable utility class (equivalent to Tailwind v4 `@utility <name>`).
    #[must_use]
    pub fn utility(mut self, name: &str, tw_classes: &str) -> Self {
        self.utilities.push((name.to_owned(), tw_classes.to_owned()));
        self
    }

    /// Appends raw CSS as an escape hatch for rules outside utility shorthand.
    #[must_use]
    pub fn raw_css(mut self, css: &str) -> Self {
        self.raw_blocks.push(css.to_owned());
        self
    }

    /// Generates CSS text covering this theme plus all utilities used by `classes`.
    #[must_use]
    pub fn to_css_for_classes(&self, classes: &[&str]) -> String {
        let mut out = String::from("@layer theme, base, components, utilities;\n");
        if !self.tokens.is_empty() {
            out.push_str("@theme {\n");
            for (k, v) in &self.tokens {
                let _ = writeln!(out, "  {k}: {v};");
            }
            out.push_str("}\n");
        }
        for (name, sel) in &self.custom_variants {
            let _ = writeln!(out, "@custom-variant {name} ({sel});");
        }
        if !self.base_rules.is_empty() {
            out.push_str("@layer base {\n");
            for (sel, tw) in &self.base_rules {
                out.push_str(&expand_for_selector(sel, tw));
            }
            out.push_str("}\n");
        }
        if !self.utilities.is_empty() {
            out.push_str("@layer components {\n");
            for (name, tw) in &self.utilities {
                out.push_str(&expand_for_selector(&format!(".{name}"), tw));
            }
            out.push_str("}\n");
        }
        let mut merged_refs: Vec<&str> = self.safelisted.iter().map(String::as_str).collect();
        for &c in classes {
            if !merged_refs.contains(&c) {
                merged_refs.push(c);
            }
        }
        let expanded = expand_individual_classes(&merged_refs);
        if !expanded.is_empty() {
            out.push_str("@layer utilities {\n");
            out.push_str(&expanded);
            out.push_str("}\n");
        }
        for raw in &self.raw_blocks {
            out.push_str(raw);
            out.push('\n');
        }
        out
    }

    /// Generates CSS text covering this theme plus every class used anywhere inside `root`.
    #[must_use]
    pub fn to_css_for_tree(&self, root: &Node) -> String {
        let mut seen = BTreeSet::new();
        let mut ordered = Vec::new();
        let mut grad_seen = BTreeSet::new();
        let mut grad_rules = Vec::new();
        collect_node_classes(root, &mut seen, &mut ordered, &mut grad_seen, &mut grad_rules);
        let refs: Vec<&str> = ordered.iter().map(String::as_str).collect();
        let mut css = self.to_css_for_classes(&refs);
        if !grad_rules.is_empty() {
            css.push_str("@layer utilities {\n");
            for rule in grad_rules {
                css.push_str(&rule);
                css.push('\n');
            }
            css.push_str("}\n");
        }
        css
    }

    /// Compiles this theme plus `classes` directly into a [`Stylesheet`].
    ///
    /// # Errors
    /// Returns [`crate::RsswindError::CssParse`] if a token or raw CSS block is invalid.
    pub fn compile_classes(&self, classes: &[&str]) -> Result<Stylesheet> {
        parse_stylesheet(&self.to_css_for_classes(classes))
    }

    /// Compiles this theme plus every class referenced in `root` directly into a [`Stylesheet`].
    ///
    /// # Errors
    /// Returns [`crate::RsswindError::CssParse`] if a token or raw CSS block is invalid.
    pub fn compile_for_tree(&self, root: &Node) -> Result<Stylesheet> {
        parse_stylesheet(&self.to_css_for_tree(root))
    }
}

fn collect_node_classes(
    node: &Node,
    seen: &mut BTreeSet<String>,
    out: &mut Vec<String>,
    grad_seen: &mut BTreeSet<String>,
    grad_rules: &mut Vec<String>,
) {
    let refs: Vec<&str> = node.classes.iter().map(String::as_str).collect();
    if let Some(grad) = combine_gradient_tokens(&refs)
        && grad_seen.insert(grad.selector.clone())
    {
        grad_rules.push(format!("{} {{ {} }}", grad.selector, grad.declarations));
    }
    for cls in &node.classes {
        if seen.insert(cls.clone()) {
            out.push(cls.clone());
        }
    }
    for child in &node.children {
        collect_node_classes(child, seen, out, grad_seen, grad_rules);
    }
}
