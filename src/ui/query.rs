//! Tree lookup, focus-order, scroll-ancestor, and ID-preservation helpers for [`super::AppState`].

use std::collections::{HashMap, HashSet};

use crate::ir::{NodeId, OverflowMode, ResolvedNode};

use super::node::{Node, NodeKind};

pub(super) fn find_scrollable_ancestor(
    nodes: &[ResolvedNode],
    start: NodeId,
) -> Option<(NodeId, [f32; 2], [f32; 2])> {
    let mut cursor = Some(start);
    let mut steps = 0usize;
    while let Some(id) = cursor {
        if steps >= nodes.len() {
            return None;
        }
        steps += 1;
        let node = nodes.iter().find(|item| item.id == id)?;
        let scrollable = matches!(node.style.overflow_y, OverflowMode::Scroll | OverflowMode::Auto)
            || matches!(node.style.overflow_x, OverflowMode::Scroll | OverflowMode::Auto);
        if scrollable {
            return Some((node.id, node.content_size, [node.bounds.width, node.bounds.height]));
        }
        cursor = node.parent;
    }
    None
}

pub(super) fn find_scrollable_node(
    nodes: &[ResolvedNode],
    id: NodeId,
) -> Option<(NodeId, [f32; 2], [f32; 2])> {
    find_scrollable_ancestor(nodes, id)
}

pub(super) fn find_node(node: &Node, target: NodeId) -> Option<&Node> {
    if node.node_id == target {
        return Some(node);
    }
    node.children.iter().find_map(|child| find_node(child, target))
}

pub(super) fn find_node_mut(node: &mut Node, target: NodeId) -> Option<&mut Node> {
    if node.node_id == target {
        return Some(node);
    }
    node.children.iter_mut().find_map(|child| find_node_mut(child, target))
}

/// Visits nodes from `target` up to root (target first) with zero heap allocation.
pub(super) fn find_node_path<F>(root: &Node, target: NodeId, visit: &mut F) -> bool
where
    F: FnMut(&Node),
{
    if root.node_id == target {
        visit(root);
        return true;
    }
    for child in &root.children {
        if find_node_path(child, target, visit) {
            visit(root);
            return true;
        }
    }
    false
}

/// Visits nodes from `target` up to root returning their IDs without allocating.
pub(super) fn collect_node_path_ids(root: &Node, target: NodeId, out: &mut Vec<NodeId>) -> bool {
    out.clear();
    find_node_path(root, target, &mut |n| out.push(n.node_id))
}

pub(super) fn tab_order(root: &Node) -> Vec<NodeId> {
    let (mut pos, mut zero) = (Vec::new(), Vec::new());
    collect_tab(root, &mut pos, &mut zero);
    pos.sort_by_key(|(idx, _)| *idx);
    let mut out: Vec<NodeId> = pos.into_iter().map(|(_, id)| id).collect();
    out.extend(zero);
    out
}

fn collect_tab(node: &Node, pos: &mut Vec<(i32, NodeId)>, zero: &mut Vec<NodeId>) {
    if !node.disabled
        && let Some(idx) = node.tab_index
    {
        if idx > 0 {
            pos.push((idx, node.node_id));
        } else if idx == 0 {
            zero.push(node.node_id);
        }
    }
    for child in &node.children {
        collect_tab(child, pos, zero);
    }
}

pub(super) fn effective_tag(node: &Node) -> &str {
    if let Some(tag) = node.tag.as_deref() {
        return tag;
    }
    match node.kind {
        NodeKind::Text => "span",
        NodeKind::Button => "button",
        NodeKind::Input | NodeKind::Checkbox | NodeKind::Radio => "input",
        NodeKind::Progress => "progress",
        NodeKind::Container | NodeKind::ScrollView => "div",
    }
}

fn collect_prev_meta<'a>(
    node: &'a Node,
    by_elem_id: &mut HashMap<&'a str, NodeId>,
    meta_by_id: &mut HashMap<NodeId, (NodeKind, &'a str)>,
) {
    if node.node_id.0 != 0 {
        meta_by_id.insert(node.node_id, (node.kind, effective_tag(node)));
        if let Some(elem_id) = node.element_id.as_deref() {
            by_elem_id.insert(elem_id, node.node_id);
        }
    }
    for child in &node.children {
        collect_prev_meta(child, by_elem_id, meta_by_id);
    }
}

fn collect_explicit_ids(node: &Node, out: &mut HashSet<NodeId>) {
    if node.node_id.0 != 0 {
        out.insert(node.node_id);
    }
    for child in &node.children {
        collect_explicit_ids(child, out);
    }
}

fn apply_preserved_ids(
    node: &mut Node,
    by_elem_id: &HashMap<&str, NodeId>,
    meta_by_id: &HashMap<NodeId, (NodeKind, &str)>,
    used: &mut HashSet<NodeId>,
    matched: &mut HashSet<NodeId>,
) {
    if node.node_id.0 == 0
        && let Some(elem_id) = node.element_id.as_deref()
        && let Some(&prev_id) = by_elem_id.get(elem_id)
        && used.insert(prev_id)
    {
        node.node_id = prev_id;
        if meta_by_id.get(&prev_id) == Some(&(node.kind, effective_tag(node))) {
            matched.insert(prev_id);
        }
    }
    for child in &mut node.children {
        apply_preserved_ids(child, by_elem_id, meta_by_id, used, matched);
    }
}

fn collect_matched_explicit(
    node: &Node,
    explicit_next: &HashSet<NodeId>,
    meta_by_id: &HashMap<NodeId, (NodeKind, &str)>,
    matched: &mut HashSet<NodeId>,
) {
    if explicit_next.contains(&node.node_id)
        && meta_by_id.get(&node.node_id) == Some(&(node.kind, effective_tag(node)))
    {
        matched.insert(node.node_id);
    }
    for child in &node.children {
        collect_matched_explicit(child, explicit_next, meta_by_id, matched);
    }
}

fn preserve_aligned_unnamed_ids(
    prev: &Node,
    next: &mut Node,
    used: &mut HashSet<NodeId>,
    matched: &mut HashSet<NodeId>,
) {
    if (prev.kind, effective_tag(prev), prev.element_id.as_deref())
        != (next.kind, effective_tag(next), next.element_id.as_deref())
    {
        return;
    }
    if next.node_id.0 == 0 && prev.node_id.0 != 0 && used.insert(prev.node_id) {
        next.node_id = prev.node_id;
        matched.insert(prev.node_id);
    } else if prev.node_id.0 == 0 || prev.node_id != next.node_id {
        return;
    }
    if prev.children.len() == next.children.len() {
        for (p, n) in prev.children.iter().zip(&mut next.children) {
            preserve_aligned_unnamed_ids(p, n, used, matched);
        }
    }
}

pub(super) type InputSnapshot = (String, usize, Option<(usize, usize)>);

pub(super) fn collect_input_state(node: &Node, map: &mut HashMap<NodeId, InputSnapshot>) {
    if node.kind == NodeKind::Input && node.node_id.0 != 0 {
        map.insert(node.node_id, (node.value.clone(), node.caret, node.selection));
    }
    for child in &node.children {
        collect_input_state(child, map);
    }
}

/// Preserves stable IDs without recycling live IDs for unrelated nodes, returning reset IDs.
pub(super) fn preserve_root_state(
    prev_root: &Node,
    next_root: &mut Node,
    live_ids: &HashSet<NodeId>,
) -> HashSet<NodeId> {
    let (mut by_elem_id, mut meta_by_id) = (HashMap::new(), HashMap::new());
    collect_prev_meta(prev_root, &mut by_elem_id, &mut meta_by_id);
    let mut prev_inputs = HashMap::new();
    collect_input_state(prev_root, &mut prev_inputs);
    let mut explicit_next = HashSet::new();
    collect_explicit_ids(next_root, &mut explicit_next);
    let mut used = explicit_next.clone();
    let mut matched = HashSet::new();
    collect_matched_explicit(next_root, &explicit_next, &meta_by_id, &mut matched);
    apply_preserved_ids(next_root, &by_elem_id, &meta_by_id, &mut used, &mut matched);
    preserve_aligned_unnamed_ids(prev_root, next_root, &mut used, &mut matched);
    let mut occupied: HashSet<u64> = used.iter().map(|id| id.0).collect();
    occupied.extend(meta_by_id.keys().map(|id| id.0));
    occupied.extend(live_ids.iter().map(|id| id.0));
    let mut next = 0u64;
    next_root.assign_missing_ids(&mut next, &mut occupied);
    for (id, (prev_val, prev_caret, prev_sel)) in prev_inputs {
        if matched.contains(&id)
            && let Some(node) = find_node_mut(next_root, id)
            && node.kind == NodeKind::Input
            && node.value == prev_val
        {
            node.caret = prev_caret.min(node.value.len());
            node.selection =
                prev_sel.map(|(a, b)| (a.min(node.value.len()), b.min(node.value.len())));
        }
    }
    meta_by_id.into_keys().filter(|id| !matched.contains(id)).collect()
}

pub(super) fn find_auto_focus(node: &Node) -> Option<NodeId> {
    if node.disabled {
        return None;
    }
    if node.auto_focus && node.node_id.0 != 0 {
        return Some(node.node_id);
    }
    node.children.iter().find_map(find_auto_focus)
}

pub(super) fn collect_auto_focus_ids(node: &Node, out: &mut HashSet<NodeId>) {
    if node.disabled {
        return;
    }
    if node.auto_focus && node.node_id.0 != 0 {
        out.insert(node.node_id);
    }
    for child in &node.children {
        collect_auto_focus_ids(child, out);
    }
}

pub(super) fn find_new_auto_focus(node: &Node, prev: &HashSet<NodeId>) -> Option<NodeId> {
    if node.disabled {
        return None;
    }
    if node.auto_focus && node.node_id.0 != 0 && !prev.contains(&node.node_id) {
        return Some(node.node_id);
    }
    node.children.iter().find_map(|c| find_new_auto_focus(c, prev))
}
