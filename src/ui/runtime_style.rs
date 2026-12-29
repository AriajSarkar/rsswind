//! Stylesheet utility expansion, text display resolution, and scroll sync helpers.

use std::collections::{BTreeSet, HashMap, HashSet};

use crate::css::{CascadeRule, Stylesheet, expand_class_delta};
use crate::ir::{ComputedStyle, Diagnostic, DisplayMode, NodeId, OverflowMode, ResolvedNode};

use super::node::{Node, NodeKind};

pub(super) fn collect_class_signature(root: &Node) -> Vec<String> {
    let mut tokens: BTreeSet<&str> = BTreeSet::new();
    collect_classes(root, &mut tokens);
    tokens.into_iter().map(str::to_owned).collect()
}

pub(super) fn base_class_set(base: &Stylesheet) -> HashSet<&str> {
    base.cascade_rules
        .iter()
        .flat_map(|r| r.selector.split('.').skip(1))
        .map(|s| {
            s.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_'))
                .next()
                .unwrap_or("")
        })
        .collect()
}

pub(super) fn rule_flags(rules: &[CascadeRule]) -> (bool, bool, bool) {
    let mut sib = false;
    let mut desc = false;
    let mut exact_nth = false;
    for r in rules {
        sib |= r.selector.contains('+') || r.selector.contains('~');
        desc |= r.selector.contains(":has(");
        if let Some(pos) = r.selector.find(":nth-") {
            let tail = &r.selector[pos..];
            let is_parity = tail.contains("(odd)")
                || tail.contains("(even)")
                || tail.contains("(2n)")
                || tail.contains("(2n+1)");
            if !is_parity {
                exact_nth = true;
            }
        }
    }
    (sib, desc, exact_nth)
}

pub(super) fn build_combined_stylesheet_from_sig(
    tokens: &[String],
    base: &Stylesheet,
) -> (Stylesheet, Vec<String>, (bool, bool, bool)) {
    let base_classes = base_class_set(base);
    let token_refs: Vec<&str> = tokens.iter().map(String::as_str).collect();
    let delta = expand_class_delta(&token_refs);
    let unexpanded: Vec<String> = delta
        .unexpanded
        .into_iter()
        .filter(|tok| !base_classes.contains(tok.as_str()))
        .collect();
    let mut combined = base.clone();
    let base_order = combined.cascade_rules.len();
    for (idx, mut rule) in delta.rules.into_iter().enumerate() {
        rule.source_order = base_order + idx;
        combined.cascade_rules.push(rule);
    }
    let flags = rule_flags(&combined.cascade_rules);
    (combined, unexpanded, flags)
}

pub(super) fn apply_class_delta(
    base: &Stylesheet,
    sig: &[String],
    combined: &mut Stylesheet,
    rule_index: &mut crate::css::RuleIndex,
    cached_sig: &mut Vec<String>,
    unexpanded_out: &mut Vec<String>,
    flags: &mut (bool, bool, bool),
) -> (bool, bool) {
    let known: HashSet<&str> = cached_sig.iter().map(String::as_str).collect();
    let added: Vec<&str> = sig.iter().map(String::as_str).filter(|t| !known.contains(t)).collect();
    if added.is_empty() {
        return (false, false);
    }
    let delta = expand_class_delta(&added);
    let base_classes = base_class_set(base);
    for tok in delta.unexpanded {
        if !base_classes.contains(tok.as_str()) && !unexpanded_out.contains(&tok) {
            unexpanded_out.push(tok);
        }
    }
    let (sib, desc, exact_nth) = rule_flags(&delta.rules);
    flags.0 |= sib;
    flags.1 |= desc;
    flags.2 |= exact_nth;
    let needs_compact = rule_index.append_rules(combined, delta.rules);
    for tok in added {
        cached_sig.push(tok.to_owned());
    }
    (true, needs_compact)
}

fn collect_classes<'a>(node: &'a Node, out: &mut BTreeSet<&'a str>) {
    for cls in &node.classes {
        out.insert(cls.as_str());
    }
    for child in &node.children {
        collect_classes(child, out);
    }
}

pub(super) fn input_or_node_text(
    node: &Node,
    mut style: ComputedStyle,
) -> (ComputedStyle, Option<String>) {
    if node.kind == NodeKind::Input {
        if let Some((pre, _)) = &node.preedit {
            let mut s = node.value.clone();
            let at = node.caret.min(s.len());
            if s.is_char_boundary(at) {
                s.insert_str(at, pre);
            } else {
                s.push_str(pre);
            }
            return (style, Some(s));
        }
        if !node.value.is_empty() {
            return (style, Some(node.value.clone()));
        }
        if let Some(ph) = &node.placeholder {
            style.text.color.a *= 0.55;
            return (style, Some(ph.clone()));
        }
        return (style, None);
    }
    (style, node.text.clone())
}

pub(super) fn spacer_style(height: f32) -> ComputedStyle {
    ComputedStyle {
        display: DisplayMode::Block,
        height: Some(height.max(0.0)),
        min_height: Some(height.max(0.0)),
        flex_shrink: 0.0,
        ..ComputedStyle::default()
    }
}

pub(super) fn next_synthetic(counter: &mut u64) -> NodeId {
    *counter = counter.saturating_add(1);
    NodeId(*counter)
}

pub(super) fn sync_clamped_scroll_offsets(
    offsets: &mut HashMap<NodeId, [f32; 2]>,
    nodes: &[ResolvedNode],
) {
    for node in nodes {
        let scrollable = matches!(node.style.overflow_y, OverflowMode::Scroll | OverflowMode::Auto)
            || matches!(node.style.overflow_x, OverflowMode::Scroll | OverflowMode::Auto);
        if scrollable || offsets.contains_key(&node.id) {
            offsets.insert(node.id, node.scroll_offset);
        }
    }
}

pub(super) fn push_unique_diagnostics(out: &mut Vec<Diagnostic>, incoming: &[Diagnostic]) {
    for diag in incoming {
        if !out.contains(diag) {
            out.push(diag.clone());
        }
    }
}

pub(super) fn delete_selection(node: &mut Node) -> bool {
    let Some((a, b)) = node.selection.take() else {
        return false;
    };
    let start = clamp_boundary(&node.value, a.min(b));
    let end = clamp_boundary(&node.value, a.max(b));
    if start < end {
        node.value.drain(start..end);
        node.caret = start;
        return true;
    }
    false
}

pub(super) fn clamp_boundary(s: &str, mut idx: usize) -> usize {
    idx = idx.min(s.len());
    while idx > 0 && !s.is_char_boundary(idx) {
        idx -= 1;
    }
    idx
}

pub(super) fn prev_char_boundary(s: &str, idx: usize) -> usize {
    let mut i = clamp_boundary(s, idx);
    if i == 0 {
        return 0;
    }
    i -= 1;
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

pub(super) fn next_char_boundary(s: &str, idx: usize) -> usize {
    let mut i = clamp_boundary(s, idx);
    if i >= s.len() {
        return s.len();
    }
    i += 1;
    while i < s.len() && !s.is_char_boundary(i) {
        i += 1;
    }
    i
}
