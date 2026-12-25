//! Cycle-breaking and edge-attachment helpers for [`super::tree_reconcile`].

use std::collections::{HashMap, HashSet};

use taffy::prelude::*;

use crate::error::{Result, RsswindError};
use crate::ir::NodeId;
use crate::layout::style_convert::{sanitize_zoom, to_taffy_style};
use crate::layout::tree_types::{TreeEntry, map_taffy_error};

pub(super) fn propagate_zoom(
    taffy: &mut TaffyTree<NodeId>,
    entries: &mut HashMap<NodeId, TreeEntry>,
    id: NodeId,
    parent_zoom: f32,
) {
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
    children: &[NodeId],
) -> Result<Vec<taffy::NodeId>> {
    children
        .iter()
        .map(|cid| {
            entries.get(cid).map(|e| e.taffy_id).ok_or_else(|| RsswindError::Layout {
                message: format!("unknown node id {}", cid.0),
            })
        })
        .collect()
}

pub(super) fn attach_children(
    taffy: &mut TaffyTree<NodeId>,
    entries: &mut HashMap<NodeId, TreeEntry>,
    parent_id: NodeId,
    children: &[NodeId],
) -> Result<Vec<taffy::NodeId>> {
    for &cid in children {
        detach_from_parent(taffy, entries, cid, Some(parent_id))?;
    }
    let taffy_children = resolve_taffy_children(entries, children)?;
    for &cid in children {
        if let Some(child) = entries.get_mut(&cid) {
            child.parent = Some(parent_id);
        }
    }
    Ok(taffy_children)
}
