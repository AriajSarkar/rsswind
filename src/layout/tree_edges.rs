//! Cycle-breaking and edge-attachment helpers for [`super::tree_reconcile`].

use std::collections::{HashMap, HashSet};

use taffy::prelude::*;

use crate::error::{Result, RsswindError};
use crate::ir::{DisplayMode, NodeId};
use crate::layout::style_convert::{sanitize_zoom, to_taffy_style};
use crate::layout::tree_types::TreeEntry;

pub(crate) fn retain_live_nodes(
    taffy: &mut TaffyTree<NodeId>,
    entries: &mut HashMap<NodeId, TreeEntry>,
    order: &mut Vec<NodeId>,
    root: &mut Option<NodeId>,
    scroll_offsets: &mut HashMap<NodeId, [f32; 2]>,
    keep: &HashSet<NodeId>,
) {
    let stale: Vec<(NodeId, taffy::NodeId)> = entries
        .iter()
        .filter(|(id, _)| !keep.contains(id))
        .map(|(&id, e)| (id, e.taffy_id))
        .collect();
    if stale.is_empty() {
        return;
    }
    let stale_set: HashSet<NodeId> = stale.iter().map(|&(id, _)| id).collect();
    for entry in entries.values_mut() {
        if entry.parent.is_some_and(|p| stale_set.contains(&p)) {
            entry.parent = None;
        }
        entry.children.retain(|c| !stale_set.contains(c));
    }
    for (id, taffy_id) in stale {
        entries.remove(&id);
        let _ = taffy.remove(taffy_id);
        scroll_offsets.remove(&id);
    }
    order.retain(|id| keep.contains(id));
    if root.is_some_and(|r| !keep.contains(&r)) {
        *root = None;
    }
}

pub(crate) fn make_leaf_entry(
    taffy: &mut TaffyTree<NodeId>,
    id: NodeId,
    style: crate::ir::ComputedStyle,
    text: Option<String>,
    image: Option<std::sync::Arc<crate::ir::RgbaImage>>,
) -> Result<TreeEntry> {
    let zoom = sanitize_zoom(style.zoom);
    let taffy_id = taffy
        .new_leaf_with_context(to_taffy_style(&style, zoom), id)
        .map_err(|err| map_taffy_error(&err))?;
    Ok(TreeEntry {
        taffy_id,
        parent: None,
        children: Vec::new(),
        style,
        text,
        image,
        effective_zoom: zoom,
        dirty: true,
        last_bounds: crate::ir::Rect::ZERO,
    })
}

pub(crate) fn map_taffy_error(err: &taffy::TaffyError) -> RsswindError {
    RsswindError::Layout {
        message: err.to_string(),
    }
}

pub(super) fn propagate_zoom(
    taffy: &mut TaffyTree<NodeId>,
    entries: &mut HashMap<NodeId, TreeEntry>,
    id: NodeId,
    parent_zoom: f32,
) {
    let Some(first) = entries.get(&id).map(|e| {
        let own = sanitize_zoom(e.style.zoom);
        (e.effective_zoom, parent_zoom * own)
    }) else {
        return;
    };
    if (first.0 - first.1).abs() <= f32::EPSILON {
        return;
    }
    let mut visited = HashSet::new();
    let mut stack = vec![(id, parent_zoom)];
    while let Some((cur_id, pzoom)) = stack.pop() {
        if !visited.insert(cur_id) {
            continue;
        }
        let Some((prev_eff, own_zoom, taffy_id, children, style)) = entries.get(&cur_id).map(|e| {
            let own = sanitize_zoom(e.style.zoom);
            let eff = pzoom * own;
            if (e.effective_zoom - eff).abs() <= f32::EPSILON {
                (e.effective_zoom, own, e.taffy_id, Vec::new(), None)
            } else {
                (e.effective_zoom, own, e.taffy_id, e.children.clone(), Some(e.style.clone()))
            }
        }) else {
            continue;
        };
        let eff = pzoom * own_zoom;
        if (prev_eff - eff).abs() <= f32::EPSILON {
            continue;
        }
        if let Some(entry) = entries.get_mut(&cur_id) {
            entry.effective_zoom = eff;
        }
        if let Some(style) = style {
            let _ = taffy.set_style(taffy_id, to_taffy_style(&style, eff));
        }
        for child_id in children {
            stack.push((child_id, eff));
        }
    }
}

pub(super) fn mark_ancestors_dirty(entries: &mut HashMap<NodeId, TreeEntry>, id: NodeId) {
    let mut visited = HashSet::new();
    visited.insert(id);
    let mut cursor = entries.get(&id).and_then(|e| e.parent);
    while let Some(pid) = cursor {
        if !visited.insert(pid) {
            break;
        }
        let Some(parent) = entries.get_mut(&pid) else {
            break;
        };
        parent.dirty = true;
        cursor = parent.parent;
    }
}

pub(super) fn parent_zoom_of(entries: &HashMap<NodeId, TreeEntry>, id: NodeId) -> f32 {
    entries
        .get(&id)
        .and_then(|e| e.parent)
        .and_then(|pid| entries.get(&pid))
        .map_or(1.0, |p| p.effective_zoom)
}

pub(super) fn detach_from_parent(
    taffy: &mut TaffyTree<NodeId>,
    entries: &mut HashMap<NodeId, TreeEntry>,
    child_id: NodeId,
    keep_if_parent: Option<NodeId>,
) -> Result<()> {
    let Some(old_parent_id) = entries.get(&child_id).and_then(|e| e.parent) else {
        return Ok(());
    };
    if keep_if_parent == Some(old_parent_id) {
        return Ok(());
    }
    if let Some(child) = entries.get_mut(&child_id) {
        child.parent = None;
    }
    let old_info = entries.get_mut(&old_parent_id).map(|p| {
        p.children.retain(|&c| c != child_id);
        p.dirty = true;
        (p.taffy_id, p.children.clone())
    });
    if let Some((parent_taffy, remaining)) = old_info {
        let taffy_children: Vec<taffy::NodeId> = remaining
            .iter()
            .filter_map(|cid| entries.get(cid).map(|e| e.taffy_id))
            .collect();
        taffy
            .set_children(parent_taffy, &taffy_children)
            .map_err(|err| map_taffy_error(&err))?;
        taffy.mark_dirty(parent_taffy).map_err(|err| map_taffy_error(&err))?;
    }
    Ok(())
}

pub(super) fn dedup_children(children: &[NodeId]) -> Vec<NodeId> {
    let mut seen = HashSet::with_capacity(children.len());
    children.iter().copied().filter(|id| seen.insert(*id)).collect()
}

pub(super) fn break_ancestor_cycle_for_children(
    taffy: &mut TaffyTree<NodeId>,
    entries: &mut HashMap<NodeId, TreeEntry>,
    container_id: NodeId,
    children: &[NodeId],
) -> Result<()> {
    if children.contains(&container_id) {
        return Err(RsswindError::Layout {
            message: format!("layout node {} cannot be its own child", container_id.0),
        });
    }
    let mut visited = HashSet::new();
    let mut stack: Vec<NodeId> = children.to_vec();
    while let Some(cur) = stack.pop() {
        if !visited.insert(cur) {
            continue;
        }
        let Some(kids) = entries.get(&cur).map(|e| e.children.clone()) else {
            continue;
        };
        if kids.contains(&container_id) {
            detach_from_parent(taffy, entries, container_id, None)?;
        }
        stack.extend(kids);
    }
    Ok(())
}

pub(super) fn resolve_taffy_children(
    entries: &HashMap<NodeId, TreeEntry>,
    parent_display: DisplayMode,
    children: &[NodeId],
) -> Result<Vec<taffy::NodeId>> {
    let mut resolved: Vec<(i32, usize, taffy::NodeId)> = Vec::new();
    let mut dom_idx = 0_usize;
    collect_taffy_children(entries, children, &mut dom_idx, &mut resolved)?;
    if matches!(parent_display, DisplayMode::Flex | DisplayMode::Grid) {
        resolved.sort_by_key(|&(ord, idx, _)| (ord, idx));
    }
    Ok(resolved.into_iter().map(|(_, _, tid)| tid).collect())
}

fn collect_taffy_children(
    entries: &HashMap<NodeId, TreeEntry>,
    children: &[NodeId],
    dom_idx: &mut usize,
    out: &mut Vec<(i32, usize, taffy::NodeId)>,
) -> Result<()> {
    for cid in children {
        let entry = entries.get(cid).ok_or_else(|| RsswindError::Layout {
            message: format!("unknown node id {}", cid.0),
        })?;
        // Flatten `display: contents` so its children participate directly in the parent container.
        if entry.style.display == DisplayMode::Contents {
            collect_taffy_children(entries, &entry.children, dom_idx, out)?;
        } else {
            out.push((entry.style.order, *dom_idx, entry.taffy_id));
            *dom_idx = dom_idx.saturating_add(1);
        }
    }
    Ok(())
}

pub(super) fn sync_parent_child_order(
    taffy: &mut TaffyTree<NodeId>,
    entries: &HashMap<NodeId, TreeEntry>,
    child_id: NodeId,
) -> Result<()> {
    let mut cursor = entries.get(&child_id).and_then(|e| e.parent);
    while let Some(parent_id) = cursor {
        let Some(parent) = entries.get(&parent_id) else {
            return Ok(());
        };
        if parent.style.display == DisplayMode::Contents {
            cursor = parent.parent;
            continue;
        }
        if !matches!(parent.style.display, DisplayMode::Flex | DisplayMode::Grid) {
            return Ok(());
        }
        let ordered = resolve_taffy_children(entries, parent.style.display, &parent.children)?;
        return taffy
            .set_children(parent.taffy_id, &ordered)
            .map_err(|err| map_taffy_error(&err));
    }
    Ok(())
}

pub(super) fn attach_children(
    taffy: &mut TaffyTree<NodeId>,
    entries: &mut HashMap<NodeId, TreeEntry>,
    parent_id: NodeId,
    parent_display: DisplayMode,
    children: &[NodeId],
) -> Result<Vec<taffy::NodeId>> {
    for &cid in children {
        detach_from_parent(taffy, entries, cid, Some(parent_id))?;
    }
    let taffy_children = resolve_taffy_children(entries, parent_display, children)?;
    for &cid in children {
        if let Some(child) = entries.get_mut(&cid) {
            child.parent = Some(parent_id);
        }
    }
    Ok(taffy_children)
}
