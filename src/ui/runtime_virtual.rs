//! Virtualized row/heights child population and `ElementState` construction helpers.

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::css::ElementState;
use crate::error::Result;
use crate::ir::{ComputedStyle, NodeId};

use super::events::PseudoState;
use super::node::{Node, NodeKind};
use super::query::effective_tag;
use super::runtime_populate::{LayoutBuildCtx, populate_children};
use super::runtime_style::{next_synthetic, spacer_style};
use super::virtual_rows::{VirtualHeights, VirtualRows, VirtualWindow};

impl super::runtime::AppState {
    /// Computes the active [`VirtualWindow`] for a `VirtualRows` or `VirtualHeights` node.
    #[must_use]
    pub fn virtual_window(&self, id: NodeId) -> Option<VirtualWindow> {
        let node = super::query::find_node(&self.root, id)?;
        let scroll_y = self.scroll_offset(id)[1];
        let resolved_h = self
            .resolved
            .iter()
            .find(|n| n.id == id)
            .map(|n| n.bounds.height)
            .filter(|&h| h > 0.0);
        if let Some(heights) = node.virtual_heights.as_ref() {
            let vh = resolved_h.unwrap_or(0.0);
            let (visible_range, top_spacer, bottom_spacer) = heights.window_at(scroll_y, vh);
            let total_height = heights.total_height();
            #[allow(clippy::cast_precision_loss)]
            let avg_h = if heights.is_empty() {
                0.0
            } else {
                total_height / (heights.len() as f32)
            };
            let spec = VirtualRows::new(heights.len(), avg_h, vh).scroll_offset(scroll_y);
            return Some(VirtualWindow {
                spec,
                visible_range,
                top_spacer,
                bottom_spacer,
                total_height,
            });
        }
        let spec = node.virtual_rows?;
        Some(spec.window_at(scroll_y, resolved_h.unwrap_or(spec.viewport_height)))
    }

    /// Returns the active visible row range for a `VirtualRows` container node.
    #[must_use]
    pub fn virtual_slice(&self, id: NodeId) -> Option<std::ops::Range<usize>> {
        self.virtual_window(id).map(|w| w.visible_range)
    }
}

pub(super) fn build_descendants(
    node: &Node,
    pseudo_states: &std::collections::HashMap<NodeId, PseudoState>,
) -> Vec<ElementState> {
    let len = node.children.len();
    let mut type_counts: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    for c in &node.children {
        *type_counts.entry(effective_tag(c)).or_insert(0) += 1;
    }
    let mut type_seen: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    let mut out = Vec::with_capacity(len);
    for (i, child) in node.children.iter().enumerate() {
        let tag = effective_tag(child);
        let t_idx = *type_seen.get(tag).unwrap_or(&0);
        let t_cnt = *type_counts.get(tag).unwrap_or(&1);
        type_seen.insert(tag, t_idx + 1);
        let pseudo = pseudo_states.get(&child.node_id).copied().unwrap_or_default();
        let mut s = build_element_summary(child, pseudo, (i, len, t_idx, t_cnt), false);
        s.descendants = build_descendants(child, pseudo_states);
        out.push(s);
    }
    out
}

pub(super) fn build_element_summary(
    node: &Node,
    pseudo: PseudoState,
    sibling_pos: (usize, usize, usize, usize),
    is_root: bool,
) -> ElementState {
    let (sib_idx, sib_cnt, type_idx, type_cnt) = sibling_pos;
    let is_empty = node.children.is_empty()
        && node.virtual_rows.is_none()
        && node.virtual_heights.is_none()
        && node.text.as_deref().is_none_or(str::is_empty)
        && node.image.is_none();
    let placeholder_shown = node.kind == NodeKind::Input
        && node.value.is_empty()
        && node.preedit.is_none()
        && node.placeholder.as_deref().is_some_and(|p| !p.is_empty());
    ElementState {
        tag: effective_tag(node).to_owned(),
        id: node.element_id.clone(),
        classes: node.classes.clone(),
        attrs: node.attrs.clone(),
        hover: pseudo.hovered,
        focus: pseudo.focused,
        focus_visible: pseudo.focus_visible,
        focus_within: pseudo.focus_within,
        active: pseudo.active,
        disabled: node.disabled,
        checked: node.checked.unwrap_or(false),
        open: node.open || node.expanded.unwrap_or(false),
        required: node.required,
        invalid: node.invalid,
        read_only: node.read_only,
        is_first_child: sib_idx == 0,
        is_last_child: sib_idx + 1 == sib_cnt,
        is_root,
        is_rtl: false,
        sibling_index: sib_idx,
        sibling_count: sib_cnt.max(1),
        type_index: type_idx,
        type_count: type_cnt.max(1),
        is_empty,
        placeholder_shown,
        indeterminate: node.indeterminate,
        ancestors: Vec::new(),
        prev_siblings: Vec::new(),
        descendants: Vec::new(),
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn populate_virtual_children(
    node: &Node,
    spec: VirtualRows,
    child_ancestors: &[ElementState],
    child_prev: &mut Vec<ElementState>,
    style: &ComputedStyle,
    vars: &Arc<BTreeMap<String, String>>,
    ctx: &mut LayoutBuildCtx<'_>,
    child_ids: &mut Vec<NodeId>,
) -> Result<()> {
    let vh = ctx.prev_bounds.get(&node.node_id).map_or(spec.viewport_height, |r| r.height);
    let scroll_y = ctx.scroll_offsets.get(&node.node_id).copied().unwrap_or([0.0, 0.0])[1];
    let win = spec.window_at(scroll_y, vh);
    if win.top_spacer > 0.0 {
        let sid = next_synthetic(&mut ctx.synthetic_id);
        ctx.live_ids.insert(sid);
        let _ = ctx.tree.upsert_leaf(sid, spacer_style(win.top_spacer), None, None)?;
        child_ids.push(sid);
    }
    let slice = if node.children.len() == spec.total_count {
        node.children.get(win.visible_range.clone()).unwrap_or(&node.children)
    } else {
        &node.children
    };
    populate_children(slice, child_ancestors, child_prev, style, vars, ctx, child_ids)?;
    if win.bottom_spacer > 0.0 {
        let sid = next_synthetic(&mut ctx.synthetic_id);
        ctx.live_ids.insert(sid);
        let _ = ctx.tree.upsert_leaf(sid, spacer_style(win.bottom_spacer), None, None)?;
        child_ids.push(sid);
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn populate_virtual_heights(
    node: &Node,
    heights: &VirtualHeights,
    child_ancestors: &[ElementState],
    child_prev: &mut Vec<ElementState>,
    style: &ComputedStyle,
    vars: &Arc<BTreeMap<String, String>>,
    ctx: &mut LayoutBuildCtx<'_>,
    child_ids: &mut Vec<NodeId>,
) -> Result<()> {
    let vh = ctx.prev_bounds.get(&node.node_id).map_or(ctx.env.viewport_height, |r| {
        if r.height > 0.0 {
            r.height
        } else {
            ctx.env.viewport_height
        }
    });
    let scroll_y = ctx.scroll_offsets.get(&node.node_id).copied().unwrap_or([0.0, 0.0])[1];
    let (range, top_spacer, bottom_spacer) = heights.window_at(scroll_y, vh);
    if top_spacer > 0.0 {
        let sid = next_synthetic(&mut ctx.synthetic_id);
        ctx.live_ids.insert(sid);
        let _ = ctx.tree.upsert_leaf(sid, spacer_style(top_spacer), None, None)?;
        child_ids.push(sid);
    }
    let slice = if node.children.len() == heights.len() {
        node.children.get(range).unwrap_or(&node.children)
    } else {
        &node.children
    };
    populate_children(slice, child_ancestors, child_prev, style, vars, ctx, child_ids)?;
    if bottom_spacer > 0.0 {
        let sid = next_synthetic(&mut ctx.synthetic_id);
        ctx.live_ids.insert(sid);
        let _ = ctx.tree.upsert_leaf(sid, spacer_style(bottom_spacer), None, None)?;
        child_ids.push(sid);
    }
    Ok(())
}
