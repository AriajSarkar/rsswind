//! Pure-Rust Tailwind CSS v4.3.5 utility class expander (zero Node / CLI required).

use std::fmt::Write as _;

use super::tw_expand_layout::{expand_layout_decl, expand_spacing_or_size};
use super::tw_expand_visual::{combine_gradient_tokens, expand_visual_decl};

/// Result of expanding a single Tailwind utility token into a CSS rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExpandedRule {
    pub selector: String,
    pub declarations: String,
    pub media: Option<String>,
    pub container: Option<String>,
    pub important: bool,
}

/// Expands a list of class tokens (from a single node or utility) into CSS rules.
#[must_use]
pub fn expand_class_list(tokens: &[&str]) -> String {
    let mut out = String::new();
    for rule in expand_tokens_to_rules(tokens) {
        push_expanded_rule(&mut out, rule);
    }
    out
}

/// Expands individual class tokens without cross-node gradient merging.
pub(super) fn expand_individual_classes(tokens: &[&str]) -> String {
    let mut out = String::new();
    for &raw in tokens {
        if let Some(rule) = expand_utility_class(raw) {
            push_expanded_rule(&mut out, rule);
        }
    }
    out
}

fn push_expanded_rule(out: &mut String, rule: ExpandedRule) {
    let block = if rule.important {
        add_important(&rule.declarations)
    } else {
        rule.declarations
    };
    let mut inner = format!("{} {{ {block} }}", rule.selector);
    if let Some(cq) = rule.container {
        inner = format!("@container {cq} {{ {inner} }}");
    }
    if let Some(mq) = rule.media {
        let _ = writeln!(out, "@media {mq} {{ {inner} }}");
    } else {
        let _ = writeln!(out, "{inner}");
    }
}

/// Expands a slice of class tokens into structured [`ExpandedRule`] entries.
#[must_use]
pub fn expand_tokens_to_rules(tokens: &[&str]) -> Vec<ExpandedRule> {
    let mut out = Vec::new();
    if let Some(grad_rule) = combine_gradient_tokens(tokens) {
        out.push(grad_rule);
    }
    for &raw in tokens {
        if let Some(rule) = expand_utility_class(raw) {
            out.push(rule);
        }
    }
    out
}

/// Expands a single Tailwind v4.3.5 utility token (including variants and `!important`).
#[must_use]
pub fn expand_utility_class(raw: &str) -> Option<ExpandedRule> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let (variants, core_raw) = split_variants(trimmed);
    let (core, important) = strip_important(core_raw);
    let declarations = expand_core_decl(core)?;
    let (selector, media, container) = build_selector_and_media(trimmed, &variants);
    Some(ExpandedRule {
        selector,
        declarations,
        media,
        container,
        important,
    })
}

/// Escapes special characters in a CSS class selector (matching `selector_scan::unescape_css`).
#[must_use]
pub fn escape_class_selector(class_name: &str) -> String {
    let mut out = String::with_capacity(class_name.len() + 4);
    out.push('.');
    for ch in class_name.chars() {
        if matches!(
            ch,
            ':' | '/'
                | '['
                | ']'
                | '('
                | ')'
                | '.'
                | '#'
                | '%'
                | '!'
                | ','
                | '&'
                | '='
                | '\''
                | '@'
        ) {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

/// Expands a bare utility string (`"flex gap-2 p-4 hover:bg-blue-500"`) into rules for `target_sel`.
#[must_use]
pub fn expand_for_selector(target_sel: &str, classes: &str) -> String {
    let tokens: Vec<&str> = classes.split_whitespace().collect();
    let mut base_decls = Vec::new();
    let mut scoped_rules = String::new();
    if let Some(grad) = combine_gradient_tokens(&tokens) {
        base_decls.push(grad.declarations);
    }
    for tok in tokens {
        let (variants, core_raw) = split_variants(tok);
        let (core, imp) = strip_important(core_raw);
        let Some(d) = expand_core_decl(core) else {
            continue;
        };
        let body = if imp {
            add_important(&d)
        } else {
            d
        };
        if variants.is_empty() {
            base_decls.push(body);
        } else {
            let (sel, media, container) = build_selector_for_base(target_sel, &variants);
            let mut inner = format!("{sel} {{ {body} }}");
            if let Some(cq) = container {
                inner = format!("@container {cq} {{ {inner} }}");
            }
            if let Some(mq) = media {
                let _ = writeln!(scoped_rules, "  @media {mq} {{ {inner} }}");
            } else {
                let _ = writeln!(scoped_rules, "  {inner}");
            }
        }
    }
    let mut out = String::new();
    if !base_decls.is_empty() {
        let _ = writeln!(out, "  {target_sel} {{ {} }}", base_decls.join(" "));
    }
    out.push_str(&scoped_rules);
    out
}

fn split_variants(token: &str) -> (Vec<&str>, &str) {
    let mut parts = Vec::new();
    let mut start = 0_usize;
    let mut depth = 0_usize;
    for (idx, ch) in token.char_indices() {
        match ch {
            '[' | '(' => depth += 1,
            ']' | ')' => depth = depth.saturating_sub(1),
            ':' if depth == 0 => {
                parts.push(&token[start..idx]);
                start = idx + 1;
            }
            _ => {}
        }
    }
    (parts, &token[start..])
}

fn strip_important(core: &str) -> (&str, bool) {
    if let Some(s) = core.strip_prefix('!') {
        (s, true)
    } else if let Some(s) = core.strip_suffix('!') {
        (s, true)
    } else {
        (core, false)
    }
}

fn add_important(decls: &str) -> String {
    decls
        .split(';')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|d| format!("{d} !important;"))
        .collect::<Vec<_>>()
        .join(" ")
}

fn build_selector_and_media(
    raw: &str,
    variants: &[&str],
) -> (String, Option<String>, Option<String>) {
    build_selector_for_base(&escape_class_selector(raw), variants)
}

fn build_selector_for_base(
    base_sel: &str,
    variants: &[&str],
) -> (String, Option<String>, Option<String>) {
    let mut sel = base_sel.to_owned();
    let mut prefix = String::new();
    let mut media_parts = Vec::new();
    let mut container_parts = Vec::new();
    for &var in variants {
        match var {
            "hover" => sel.push_str(":hover"),
            "focus" => sel.push_str(":focus"),
            "focus-visible" => sel.push_str(":focus-visible"),
            "active" => sel.push_str(":active"),
            "disabled" => sel.push_str(":disabled"),
            "checked" => sel.push_str(":checked"),
            "first" => sel.push_str(":first-child"),
            "last" => sel.push_str(":last-child"),
            "dark" => media_parts.push("(prefers-color-scheme: dark)"),
            "motion-reduce" => media_parts.push("(prefers-reduced-motion: reduce)"),
            "sm" => media_parts.push("(min-width: 640px)"),
            "md" => media_parts.push("(min-width: 768px)"),
            "lg" => media_parts.push("(min-width: 1024px)"),
            "xl" => media_parts.push("(min-width: 1280px)"),
            "2xl" => media_parts.push("(min-width: 1536px)"),
            "@sm" => container_parts.push("(min-width: 24rem)"),
            "@md" => container_parts.push("(min-width: 28rem)"),
            "@lg" => container_parts.push("(min-width: 32rem)"),
            "@xl" => container_parts.push("(min-width: 36rem)"),
            "@2xl" => container_parts.push("(min-width: 42rem)"),
            "@3xl" => container_parts.push("(min-width: 48rem)"),
            "@4xl" => container_parts.push("(min-width: 56rem)"),
            "group-hover" => prefix.push_str(".group:hover "),
            "group-focus" => prefix.push_str(".group:focus "),
            "peer-checked" => prefix.push_str(".peer:checked ~ "),
            "peer-focus" => prefix.push_str(".peer:focus ~ "),
            _ => {}
        }
    }
    let full = format!("{prefix}{sel}");
    let media = (!media_parts.is_empty()).then(|| media_parts.join(" and "));
    let container = (!container_parts.is_empty()).then(|| container_parts.join(" and "));
    (full, media, container)
}

fn expand_core_decl(core: &str) -> Option<String> {
    if let Some(d) = expand_layout_decl(core) {
        return Some(d);
    }
    if let Some(d) = expand_spacing_or_size(core) {
        return Some(d);
    }
    expand_visual_decl(core)
}

pub(super) fn unwrap_arbitrary(token: &str) -> Option<&str> {
    token.strip_prefix('[').and_then(|s| s.strip_suffix(']'))
}
