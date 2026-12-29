//! Incremental node reconciliation helpers (`upsert_leaf`, `upsert_container`, `retain_nodes`)
//! for [`super::tree::LayoutTree`].

use std::collections::HashMap;
use std::sync::Arc;

use taffy::prelude::*;

use crate::error::Result;
use crate::ir::{ComputedStyle, NodeId, Rect, RgbaImage};
use crate::layout::style_convert::{sanitize_zoom, to_taffy_style};
pub(crate) use crate::layout::tree_edges::retain_live_nodes;
use crate::layout::tree_edges::{
    attach_children, break_ancestor_cycle_for_children, dedup_children, mark_ancestors_dirty,
    parent_zoom_of, propagate_zoom, sync_parent_child_order,
};
use crate::layout::tree_types::{TreeEntry, make_leaf_entry, map_taffy_error};

fn sync_and_zoom(
    taffy: &mut TaffyTree<NodeId>,
    entries: &mut HashMap<NodeId, TreeEntry>,
    id: NodeId,
    parent_zoom: f32,
    order_chg: bool,
    zoom_chg: bool,
) -> Result<()> {
    if order_chg {
        sync_parent_child_order(taffy, entries, id)?;
    }
    if zoom_chg {
        propagate_zoom(taffy, entries, id, parent_zoom);
    }
    Ok(())
}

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
    let (
        style_changed,
        text_changed,
        image_changed,
        old_children,
        taffy_id,
        old_zoom,
        new_zoom,
        old_order,
        old_display,
        new_order,
        new_display,
    ) = {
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
        let oz = entry.effective_zoom;
        let oo = entry.style.order;
        let od = entry.style.display;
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
        (sc, tc, ic, old, entry.taffy_id, oz, nz, oo, od, entry.style.order, entry.style.display)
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
    if style_changed && let Some(ts) = entries.get(&id).map(|e| to_taffy_style(&e.style, new_zoom))
    {
        taffy.set_style(taffy_id, ts).map_err(|err| map_taffy_error(&err))?;
        let ord_chg = old_order != new_order || old_display != new_display;
        let zoom_chg = (old_zoom - new_zoom).abs() > f32::EPSILON;
        sync_and_zoom(taffy, entries, id, parent_zoom, ord_chg, zoom_chg)?;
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
    let Some((
        style_changed,
        children_changed,
        old_children,
        taffy_id,
        old_zoom,
        new_zoom,
        old_order,
        old_display,
        had_leaf,
    )) = apply_container_fields(entries, id, style, &unique, parent_zoom)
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
    if style_changed
        && let Some((ts, new_order)) =
            entries.get(&id).map(|e| (to_taffy_style(&e.style, new_zoom), e.style.order))
    {
        taffy.set_style(taffy_id, ts).map_err(|err| map_taffy_error(&err))?;
        if !children_changed && old_display != display_mode {
            let ordered =
                crate::layout::tree_edges::resolve_taffy_children(entries, display_mode, &unique)?;
            taffy.set_children(taffy_id, &ordered).map_err(|err| map_taffy_error(&err))?;
        }
        let ord_chg = old_order != new_order || old_display != display_mode;
        let zoom_chg = (old_zoom - new_zoom).abs() > f32::EPSILON;
        if ord_chg {
            sync_parent_child_order(taffy, entries, id)?;
        }
        if zoom_chg || children_changed {
            for &cid in &unique {
                propagate_zoom(taffy, entries, cid, new_zoom);
            }
        }
    } else if children_changed {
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

type ContainerDiff =
    (bool, bool, Vec<NodeId>, taffy::NodeId, f32, f32, i32, crate::ir::DisplayMode, bool);

fn apply_container_fields(
    entries: &mut HashMap<NodeId, TreeEntry>,
    id: NodeId,
    style: ComputedStyle,
    children: &[NodeId],
    parent_zoom: f32,
) -> Option<ContainerDiff> {
    let entry = entries.get_mut(&id)?;
    let (sc, cc, hl) = (
        entry.style != style,
        entry.children.as_slice() != children,
        entry.text.is_some() || entry.image.is_some(),
    );
    let old = if cc {
        entry.children.clone()
    } else {
        Vec::new()
    };
    let oz = entry.effective_zoom;
    let oo = entry.style.order;
    let od = entry.style.display;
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
    Some((sc, cc, old, entry.taffy_id, oz, nz, oo, od, hl))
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
