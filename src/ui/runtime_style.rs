//! Stylesheet utility expansion, text display resolution, and scroll sync helpers.

use std::collections::{BTreeSet, HashMap, HashSet};

use crate::css::{Stylesheet, expand_utility_class, parse_stylesheet};
use crate::ir::{ComputedStyle, Diagnostic, DisplayMode, NodeId, OverflowMode, ResolvedNode};

use super::node::{Node, NodeKind};

pub(super) fn collect_class_signature(root: &Node) -> Vec<String> {
    let mut tokens: BTreeSet<&str> = BTreeSet::new();
    collect_classes(root, &mut tokens);
    tokens.into_iter().map(str::to_owned).collect()
}

pub(super) fn build_combined_stylesheet_from_sig(
    tokens: &[String],
    base: &Stylesheet,
) -> (Stylesheet, Vec<String>, bool) {
    let base_classes: HashSet<&str> = base
        .cascade_rules
        .iter()
        .flat_map(|r| r.selector.split('.').skip(1))
        .map(|s| {
            s.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_'))
                .next()
                .unwrap_or("")
        })
        .collect();

    let mut unexpanded = Vec::new();
    let mut css = String::new();
    for tok in tokens {
        if let Some(rule) = expand_utility_class(tok) {
            let block = if rule.important {
                rule.declarations
                    .split(';')
                    .filter(|s| !s.trim().is_empty())
                    .map(|s| format!("{} !important;", s.trim()))
                    .collect::<Vec<_>>()
                    .join(" ")
            } else {
                rule.declarations
            };
            let mut line = format!("{} {{ {block} }}", rule.selector);
            if let Some(cq) = rule.container {
                line = format!("@container {cq} {{ {line} }}");
            }
            if let Some(mq) = rule.media {
                line = format!("@media {mq} {{ {line} }}");
            }
            css.push_str(&line);
            css.push('\n');
        } else if !matches!(tok.as_str(), "group" | "peer" | "dark")
            && !base_classes.contains(tok.as_str())
        {
            unexpanded.push(tok.clone());
        }
    }

    let mut combined = base.clone();
    if let Ok(extra) = parse_stylesheet(&css) {
        let base_order = combined.cascade_rules.len();
        for (idx, mut rule) in extra.cascade_rules.into_iter().enumerate() {
            rule.source_order = base_order + idx;
            combined.cascade_rules.push(rule);
        }
        combined.rules.extend(extra.rules);
    }
    let has_sibling_comb = combined
        .cascade_rules
        .iter()
        .any(|r| r.selector.contains('+') || r.selector.contains('~'));
    (combined, unexpanded, has_sibling_comb)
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

pub(super) fn inject_focused_input_caret_and_selection(
    app: &mut super::runtime::AppState,
    dl: &mut crate::paint::DisplayList,
    scale: f32,
) {
    let Some(fid) = app.focused else {
        return;
    };
    let Some(ui_node) = super::query::find_node(&app.root, fid) else {
        return;
    };
    if ui_node.kind != NodeKind::Input || ui_node.disabled {
        return;
    }
    let Some(rn) = app.resolved.iter().find(|n| n.id == fid) else {
        return;
    };
    let text_str = if let Some((pre, _)) = &ui_node.preedit {
        let mut s = ui_node.value.clone();
        let at = clamp_boundary(&s, ui_node.caret);
        s.insert_str(at, pre);
        s
    } else {
        ui_node.value.clone()
    };
    let (content_rect, _) =
        crate::paint::inner_border_box(rn.bounds, rn.style.radii, rn.style.borders);
    let (caret_rect, sel_rects) = app.layout_tree.measure_input_caret_and_selection(
        &text_str,
        &rn.style.text,
        content_rect,
        ui_node.caret,
        ui_node.selection,
    );
    let _ = scale;
    let sel_color = crate::ir::Color::from_srgb_u8(59, 130, 246, 96);
    let caret_color = rn.style.text.color;
    let clip = rn.clip_rect.or(Some(content_rect));
    let mut insert_at = dl.commands.len();
    for (i, cmd) in dl.commands.iter().enumerate() {
        if let crate::paint::DrawCommand::TextRun {
            bounds,
            ..
        } = cmd
            && (*bounds == content_rect || *bounds == rn.bounds)
        {
            insert_at = i;
            break;
        }
    }
    for rect in sel_rects.into_iter().rev() {
        dl.commands.insert(
            insert_at,
            crate::paint::DrawCommand::FillRect {
                rect,
                radii: crate::ir::CornerRadii::ZERO,
                color: sel_color,
                clip,
            },
        );
    }
    if let Some(cr) = caret_rect {
        dl.commands.push(crate::paint::DrawCommand::FillRect {
            rect: cr,
            radii: crate::ir::CornerRadii::ZERO,
            color: caret_color,
            clip,
        });
    }
}
