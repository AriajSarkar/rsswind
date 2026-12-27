//! Incremental node reconciliation helpers (`upsert_leaf`, `upsert_container`, `retain_nodes`)
//! for [`super::tree::LayoutTree`].

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use taffy::prelude::*;

use crate::error::Result;
use crate::ir::{ComputedStyle, NodeId, Rect, RgbaImage};
use crate::layout::style_convert::{sanitize_zoom, to_taffy_style};
use crate::layout::tree_edges::{
    attach_children, break_ancestor_cycle_for_children, dedup_children, mark_ancestors_dirty,
    parent_zoom_of, propagate_zoom, sync_parent_child_order,
};
use crate::layout::tree_types::{TreeEntry, make_leaf_entry, map_taffy_error};

pub(crate) fn upsert_leaf_entry(
    taffy: &mut TaffyTree<NodeId>,
    entries: &mut HashMap<NodeId, TreeEntry>,
    order: &mut Vec<NodeId>,
    id: NodeId,
    style: ComputedStyle,
    text: Option<String>,
    image: Option<Arc<RgbaImage>>,
) -> Result<bool> {
    if let std::collections::hash_map::Entry::Vacant(slot) = entries.entry(id) {
        let entry = make_leaf_entry(taffy, id, style, text, image)?;
        slot.insert(entry);
        order.push(id);
        return Ok(true);
    }
    let parent_zoom = parent_zoom_of(entries, id);
    let (style_changed, text_changed, image_changed, old_children, taffy_id, new_zoom) = {
        let Some(entry) = entries.get_mut(&id) else {
            return Ok(false);
        };
        let sc = entry.style != style;
        let tc = entry.text != text;
        let ic = match (&entry.image, &image) {
            (Some(a), Some(b)) => !Arc::ptr_eq(a, b),
            (None, None) => false,
            _ => true,
        };
        let old = std::mem::take(&mut entry.children);
        if sc {
            entry.style = style;
        }
        if tc {
            entry.text = text;
        }
        if ic {
            entry.image = image;
        }
        let nz = parent_zoom * sanitize_zoom(entry.style.zoom);
        if sc {
            entry.effective_zoom = nz;
        }
        (sc, tc, ic, old, entry.taffy_id, nz)
    };
    let had_children = !old_children.is_empty();
    if !style_changed && !text_changed && !image_changed && !had_children {
        return Ok(false);
    }
    if had_children {
        for old_cid in old_children {
            if let Some(child) = entries.get_mut(&old_cid)
                && child.parent == Some(id)
            {
                child.parent = None;
            }
        }
        taffy.set_children(taffy_id, &[]).map_err(|err| map_taffy_error(&err))?;
    }
    if style_changed {
        let taffy_style = entries.get(&id).map(|e| to_taffy_style(&e.style, new_zoom));
        if let Some(ts) = taffy_style {
            taffy.set_style(taffy_id, ts).map_err(|err| map_taffy_error(&err))?;
        }
        sync_parent_child_order(taffy, entries, id)?;
        propagate_zoom(taffy, entries, id, parent_zoom);
    }
    if let Some(entry) = entries.get_mut(&id) {
        entry.dirty = true;
    }
    taffy.mark_dirty(taffy_id).map_err(|err| map_taffy_error(&err))?;
    mark_ancestors_dirty(entries, id);
    Ok(true)
}

fn insert_new_container(
    taffy: &mut TaffyTree<NodeId>,
    entries: &mut HashMap<NodeId, TreeEntry>,
    order: &mut Vec<NodeId>,
    id: NodeId,
    style: ComputedStyle,
    children: &[NodeId],
) -> Result<bool> {
    let zoom = sanitize_zoom(style.zoom);
    let taffy_children = attach_children(taffy, entries, id, style.display, children)?;
    let taffy_id = taffy
        .new_with_children(to_taffy_style(&style, zoom), &taffy_children)
        .map_err(|err| map_taffy_error(&err))?;
    taffy
        .set_node_context(taffy_id, Some(id))
        .map_err(|err| map_taffy_error(&err))?;
    entries.insert(
        id,
        TreeEntry {
            taffy_id,
            parent: None,
            children: children.to_vec(),
            style,
            text: None,
            image: None,
            effective_zoom: zoom,
            dirty: true,
            last_bounds: Rect::ZERO,
        },
    );
    order.push(id);
    propagate_zoom(taffy, entries, id, 1.0);
    Ok(true)
}

pub(crate) fn upsert_container_entry(
    taffy: &mut TaffyTree<NodeId>,
    entries: &mut HashMap<NodeId, TreeEntry>,
    order: &mut Vec<NodeId>,
    id: NodeId,
    style: ComputedStyle,
    children: &[NodeId],
) -> Result<bool> {
    let unique = dedup_children(children);
    if !entries.contains_key(&id) {
        return insert_new_container(taffy, entries, order, id, style, &unique);
    }
    let parent_zoom = parent_zoom_of(entries, id);
    let display_mode = style.display;
    let Some((style_changed, children_changed, old_children, taffy_id, new_zoom, had_leaf)) =
        apply_container_fields(entries, id, style, &unique, parent_zoom)
    else {
        return Ok(false);
    };
    if !style_changed && !children_changed && !had_leaf {
        return Ok(false);
    }
    if children_changed {
        replace_container_children(
            taffy,
            entries,
            id,
            taffy_id,
            display_mode,
            old_children,
            &unique,
        )?;
    }
    if style_changed && let Some(ts) = entries.get(&id).map(|e| to_taffy_style(&e.style, new_zoom))
    {
        taffy.set_style(taffy_id, ts).map_err(|err| map_taffy_error(&err))?;
        if !children_changed {
            let ordered =
                crate::layout::tree_edges::resolve_taffy_children(entries, display_mode, &unique)?;
            taffy.set_children(taffy_id, &ordered).map_err(|err| map_taffy_error(&err))?;
        }
        sync_parent_child_order(taffy, entries, id)?;
    }
    if style_changed || children_changed {
        for &cid in &unique {
            propagate_zoom(taffy, entries, cid, new_zoom);
        }
    }
    if let Some(entry) = entries.get_mut(&id) {
        entry.dirty = true;
    }
    taffy.mark_dirty(taffy_id).map_err(|err| map_taffy_error(&err))?;
    mark_ancestors_dirty(entries, id);
    Ok(true)
}

fn apply_container_fields(
    entries: &mut HashMap<NodeId, TreeEntry>,
    id: NodeId,
    style: ComputedStyle,
    children: &[NodeId],
    parent_zoom: f32,
) -> Option<(bool, bool, Vec<NodeId>, taffy::NodeId, f32, bool)> {
    let entry = entries.get_mut(&id)?;
    let sc = entry.style != style;
    let cc = entry.children.as_slice() != children;
    let hl = entry.text.is_some() || entry.image.is_some();
    let old = if cc {
        entry.children.clone()
    } else {
        Vec::new()
    };
    if sc {
        entry.style = style;
    }
    if hl {
        entry.text = None;
        entry.image = None;
    }
    let nz = parent_zoom * sanitize_zoom(entry.style.zoom);
    if sc {
        entry.effective_zoom = nz;
    }
    Some((sc, cc, old, entry.taffy_id, nz, hl))
}

fn replace_container_children(
    taffy: &mut TaffyTree<NodeId>,
    entries: &mut HashMap<NodeId, TreeEntry>,
    id: NodeId,
    taffy_id: taffy::NodeId,
    display_mode: crate::ir::DisplayMode,
    old_children: Vec<NodeId>,
    children: &[NodeId],
) -> Result<()> {
    break_ancestor_cycle_for_children(taffy, entries, id, children)?;
    if let Some(entry) = entries.get_mut(&id) {
        entry.children = children.to_vec();
    }
    for old_cid in old_children {
        if !children.contains(&old_cid)
            && let Some(old_child) = entries.get_mut(&old_cid)
            && old_child.parent == Some(id)
        {
            old_child.parent = None;
        }
    }
    let taffy_children = attach_children(taffy, entries, id, display_mode, children)?;
    taffy
        .set_children(taffy_id, &taffy_children)
        .map_err(|err| map_taffy_error(&err))
}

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
