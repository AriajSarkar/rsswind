//! Recursive CSS 2.1 / CSS 3 stacking-context emitter for [`super::display_list`].

use std::collections::HashMap;

use crate::ir::{DisplayMode, NodeId, PositionMode, Rect, ResolvedNode, StackingItem, Visibility};
use crate::layout::creates_stacking_context;

use super::display_list::DrawCommand;
use super::display_list_geom::emit_node_body;
use super::display_list_layer::{
    ScrollbarUiState, emit_node_overlay, has_horizontal_scrollbar, has_overlay_scrollbar,
    node_needs_layer, push_begin_layer,
};
use super::scrollbar::{ScrollbarAxis, ScrollbarInteractionState};

pub(super) enum ScrollbarStates<'a> {
    Legacy(&'a [NodeId]),
    PerAxis {
        hovered: Option<(NodeId, ScrollbarAxis)>,
        active: Option<(NodeId, ScrollbarAxis)>,
    },
}

impl ScrollbarStates<'_> {
    fn for_node(&self, id: NodeId) -> ScrollbarUiState {
        match *self {
            Self::Legacy(ids) => {
                let state = ScrollbarInteractionState::from_flags(ids.contains(&id), false);
                ScrollbarUiState {
                    vertical: state,
                    horizontal: state,
                }
            }
            Self::PerAxis {
                hovered,
                active,
            } => ScrollbarUiState {
                vertical: ScrollbarInteractionState::from_flags(
                    hovered == Some((id, ScrollbarAxis::Vertical)),
                    active == Some((id, ScrollbarAxis::Vertical)),
                ),
                horizontal: ScrollbarInteractionState::from_flags(
                    hovered == Some((id, ScrollbarAxis::Horizontal)),
                    active == Some((id, ScrollbarAxis::Horizontal)),
                ),
            },
        }
    }
}

#[derive(Default)]
struct ContextBuckets<'a> {
    negative_z: Vec<(i32, u32, &'a ResolvedNode)>,
    blocks: Vec<&'a ResolvedNode>,
    positioned_or_zero: Vec<(bool, u32, &'a ResolvedNode)>,
    positive_z: Vec<(i32, u32, &'a ResolvedNode)>,
}

pub(super) fn emit_context_subtree<'a>(
    out: &mut Vec<DrawCommand>,
    root: &'a ResolvedNode,
    by_id: &HashMap<NodeId, &'a ResolvedNode>,
    order_map: &HashMap<NodeId, &StackingItem>,
    scrollbar_states: &ScrollbarStates<'_>,
) {
    if root.style.display == DisplayMode::None || root.style.sr_only {
        return;
    }
    let Some(&item) = order_map.get(&root.id) else {
        return;
    };
    let clip = item.clip_rect.or(root.clip_rect);
    let bounds = item.bounds;
    let is_contents = root.style.display == DisplayMode::Contents;
    let needs_layer = !is_contents && node_needs_layer(root);
    if needs_layer {
        push_begin_layer(out, root, bounds, clip);
    }

    let visible = !is_contents && root.style.visibility == Visibility::Visible;
    if visible {
        emit_node_body(out, root, bounds, clip);
    }

    if !root.children.is_empty() {
        let mut buckets = ContextBuckets::default();
        for cid in &root.children {
            if let Some(&child) = by_id.get(cid) {
                collect_descendant(child, by_id, order_map, false, &mut buckets);
            }
        }
        buckets.negative_z.sort_by_key(|&(z, po, _)| (z, po));
        buckets.positioned_or_zero.sort_by_key(|&(_, po, _)| po);
        buckets.positive_z.sort_by_key(|&(z, po, _)| (z, po));

        for (_, _, child) in buckets.negative_z {
            emit_context_subtree(out, child, by_id, order_map, scrollbar_states);
        }
        for block in buckets.blocks {
            if let Some(&bitem) = order_map.get(&block.id)
                && block.style.visibility == Visibility::Visible
            {
                let bclip = bitem.clip_rect.or(block.clip_rect);
                emit_node_body(out, block, bitem.bounds, bclip);
                emit_node_overlay(
                    out,
                    block,
                    bitem.bounds,
                    bclip,
                    scrollbar_states.for_node(block.id),
                );
            }
        }
        for (is_boundary, _, child) in buckets.positioned_or_zero {
            if is_boundary {
                emit_context_subtree(out, child, by_id, order_map, scrollbar_states);
            } else {
                emit_non_ctx_positioned(out, child, by_id, order_map, scrollbar_states);
            }
        }
        for (_, _, child) in buckets.positive_z {
            emit_context_subtree(out, child, by_id, order_map, scrollbar_states);
        }
    }

    if visible {
        emit_node_overlay(out, root, bounds, clip, scrollbar_states.for_node(root.id));
    }
    if needs_layer {
        out.push(DrawCommand::EndLayer);
    }
}

pub(super) fn emit_single_node(
    out: &mut Vec<DrawCommand>,
    node: &ResolvedNode,
    item: &StackingItem,
    scrollbar_states: &ScrollbarStates<'_>,
) {
    if node.style.sr_only {
        return;
    }
    let clip = item.clip_rect.or(node.clip_rect);
    let needs_layer = node_needs_layer(node);
    if needs_layer {
        push_begin_layer(out, node, item.bounds, clip);
    }
    let visible = node.style.visibility == Visibility::Visible;
    if visible {
        emit_node_body(out, node, item.bounds, clip);
        emit_node_overlay(out, node, item.bounds, clip, scrollbar_states.for_node(node.id));
    }
    if needs_layer {
        out.push(DrawCommand::EndLayer);
    }
}

fn is_layer_boundary(node: &ResolvedNode, bounds: Rect) -> bool {
    creates_stacking_context(&node.style)
        || node_needs_layer(node)
        || has_overlay_scrollbar(node, bounds)
        || has_horizontal_scrollbar(node, bounds)
}

fn emit_non_ctx_positioned<'a>(
    out: &mut Vec<DrawCommand>,
    node: &'a ResolvedNode,
    by_id: &HashMap<NodeId, &'a ResolvedNode>,
    order_map: &HashMap<NodeId, &StackingItem>,
    scrollbar_states: &ScrollbarStates<'_>,
) {
    if node.style.sr_only {
        return;
    }
    let Some(&item) = order_map.get(&node.id) else {
        return;
    };
    let clip = item.clip_rect.or(node.clip_rect);
    let visible = node.style.visibility == Visibility::Visible;
    if visible {
        emit_node_body(out, node, item.bounds, clip);
    }
    for cid in &node.children {
        if let Some(&child) = by_id.get(cid) {
            emit_static_descendants(out, child, by_id, order_map, scrollbar_states);
        }
    }
    if visible {
        emit_node_overlay(out, node, item.bounds, clip, scrollbar_states.for_node(node.id));
    }
}

fn emit_static_descendants<'a>(
    out: &mut Vec<DrawCommand>,
    node: &'a ResolvedNode,
    by_id: &HashMap<NodeId, &'a ResolvedNode>,
    order_map: &HashMap<NodeId, &StackingItem>,
    scrollbar_states: &ScrollbarStates<'_>,
) {
    if node.style.display == DisplayMode::None || node.style.sr_only {
        return;
    }
    if node.style.display == DisplayMode::Contents {
        for cid in &node.children {
            if let Some(&child) = by_id.get(cid) {
                emit_static_descendants(out, child, by_id, order_map, scrollbar_states);
            }
        }
        return;
    }
    let Some(&item) = order_map.get(&node.id) else {
        return;
    };
    if is_layer_boundary(node, item.bounds) || node.style.position != PositionMode::Static {
        return;
    }
    let clip = item.clip_rect.or(node.clip_rect);
    let visible = node.style.visibility == Visibility::Visible;
    if visible {
        emit_node_body(out, node, item.bounds, clip);
    }
    for cid in &node.children {
        if let Some(&child) = by_id.get(cid) {
            emit_static_descendants(out, child, by_id, order_map, scrollbar_states);
        }
    }
    if visible {
        emit_node_overlay(out, node, item.bounds, clip, scrollbar_states.for_node(node.id));
    }
}

fn collect_descendant<'a>(
    node: &'a ResolvedNode,
    by_id: &HashMap<NodeId, &'a ResolvedNode>,
    order_map: &HashMap<NodeId, &StackingItem>,
    inside_pos: bool,
    buckets: &mut ContextBuckets<'a>,
) {
    if node.style.display == DisplayMode::None || node.style.sr_only {
        return;
    }
    if node.style.display == DisplayMode::Contents {
        for cid in &node.children {
            if let Some(&child) = by_id.get(cid) {
                collect_descendant(child, by_id, order_map, inside_pos, buckets);
            }
        }
        return;
    }
    let Some(&item) = order_map.get(&node.id) else {
        return;
    };
    let is_ctx = creates_stacking_context(&node.style);
    if is_layer_boundary(node, item.bounds) {
        match (is_ctx, node.style.z_index) {
            (true, Some(z)) if z < 0 => buckets.negative_z.push((z, item.paint_order, node)),
            (true, Some(z)) if z > 0 => buckets.positive_z.push((z, item.paint_order, node)),
            _ => buckets.positioned_or_zero.push((true, item.paint_order, node)),
        }
        return;
    }
    let next_inside = if node.style.position == PositionMode::Static {
        if !inside_pos {
            buckets.blocks.push(node);
        }
        inside_pos
    } else {
        // Non-stacking, non-layer positioned elements paint in step 4 without trapping child
        // `z-index` stacking contexts (e.g. `relative` button wrappers around `z-50` popups).
        buckets.positioned_or_zero.push((false, item.paint_order, node));
        true
    };
    for cid in &node.children {
        if let Some(&child) = by_id.get(cid) {
            collect_descendant(child, by_id, order_map, next_inside, buckets);
        }
    }
}
