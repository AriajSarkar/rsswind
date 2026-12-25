//! CSS 2.1 / CSS 3 stacking context builder over resolved layout nodes.

use std::collections::HashMap;

use crate::ir::{ComputedStyle, DisplayMode, NodeId, PositionMode, ResolvedNode, StackingItem};

/// Returns `true` if `style` establishes a new CSS stacking context.
#[must_use]
pub fn creates_stacking_context(style: &ComputedStyle) -> bool {
    style.z_index.is_some()
        || style.opacity < 1.0
        || !style.transform.is_identity()
        || style.backdrop_blur > 0.0
        || style.isolate
}

/// Builds the flat paint/hit-test sequence in CSS 2.1 / CSS 3 stacking order.
///
/// Within each stacking context the order is:
/// 1. Context root background / borders / self.
/// 2. Child stacking contexts with negative `z-index` (ascending).
/// 3. In-flow non-positioned blocks.
/// 4. Positioned descendants with `z-index: auto | 0` and non-positioned stacking roots.
/// 5. Child stacking contexts with positive `z-index` (ascending).
#[must_use]
pub fn build_stacking_order(nodes: &[ResolvedNode]) -> Vec<StackingItem> {
    let index_map: HashMap<NodeId, usize> =
        nodes.iter().enumerate().map(|(i, n)| (n.id, i)).collect();
    let roots: Vec<usize> = nodes
        .iter()
        .enumerate()
        .filter(|(_, n)| n.parent.is_none_or(|p| !index_map.contains_key(&p)))
        .map(|(i, _)| i)
        .collect();

    let mut out = Vec::with_capacity(nodes.len());
    let mut paint_order = 0u32;
    for root_idx in roots {
        emit_context(nodes, &index_map, root_idx, &mut out, &mut paint_order);
    }
    out
}

#[derive(Default)]
struct ContextBuckets {
    negative_z: Vec<(i32, usize, usize)>,
    blocks: Vec<usize>,
    positioned_or_zero: Vec<(bool, usize)>,
    positive_z: Vec<(i32, usize, usize)>,
}

fn emit_context(
    nodes: &[ResolvedNode],
    index_map: &HashMap<NodeId, usize>,
    root_idx: usize,
    out: &mut Vec<StackingItem>,
    paint_order: &mut u32,
) {
    let root = &nodes[root_idx];
    if root.style.display == DisplayMode::None {
        return;
    }

    push_item(root, creates_stacking_context(&root.style), out, paint_order);

    let mut buckets = ContextBuckets::default();
    let mut seq = 0usize;
    for child_id in &root.children {
        if let Some(&child_idx) = index_map.get(child_id) {
            collect_descendant(nodes, index_map, child_idx, false, &mut buckets, &mut seq);
        }
    }

    buckets.negative_z.sort_by_key(|&(z, order, _)| (z, order));
    buckets.positive_z.sort_by_key(|&(z, order, _)| (z, order));

    for (_, _, child_idx) in buckets.negative_z {
        emit_context(nodes, index_map, child_idx, out, paint_order);
    }
    for block_idx in buckets.blocks {
        push_item(&nodes[block_idx], false, out, paint_order);
    }
    for (is_ctx, pos_idx) in buckets.positioned_or_zero {
        if is_ctx {
            emit_context(nodes, index_map, pos_idx, out, paint_order);
        } else {
            emit_non_context_positioned(nodes, index_map, pos_idx, out, paint_order);
        }
    }
    for (_, _, child_idx) in buckets.positive_z {
        emit_context(nodes, index_map, child_idx, out, paint_order);
    }
}

fn emit_non_context_positioned(
    nodes: &[ResolvedNode],
    index_map: &HashMap<NodeId, usize>,
    idx: usize,
    out: &mut Vec<StackingItem>,
    paint_order: &mut u32,
) {
    let node = &nodes[idx];
    if node.style.display == DisplayMode::None {
        return;
    }
    push_item(node, false, out, paint_order);
    for child_id in &node.children {
        if let Some(&child_idx) = index_map.get(child_id) {
            emit_static_descendants(nodes, index_map, child_idx, out, paint_order);
        }
    }
}

fn emit_static_descendants(
    nodes: &[ResolvedNode],
    index_map: &HashMap<NodeId, usize>,
    idx: usize,
    out: &mut Vec<StackingItem>,
    paint_order: &mut u32,
) {
    let node = &nodes[idx];
    if node.style.display == DisplayMode::None
        || creates_stacking_context(&node.style)
        || node.style.position != PositionMode::Static
    {
        return;
    }
    push_item(node, false, out, paint_order);
    for child_id in &node.children {
        if let Some(&child_idx) = index_map.get(child_id) {
            emit_static_descendants(nodes, index_map, child_idx, out, paint_order);
        }
    }
}

fn collect_descendant(
    nodes: &[ResolvedNode],
    index_map: &HashMap<NodeId, usize>,
    idx: usize,
    inside_pos: bool,
    buckets: &mut ContextBuckets,
    seq: &mut usize,
) {
    let node = &nodes[idx];
    if node.style.display == DisplayMode::None {
        return;
    }

    let z = node.style.z_index;
    let is_positioned = node.style.position != PositionMode::Static;
    let is_context = creates_stacking_context(&node.style);

    if is_context {
        let order = *seq;
        *seq = seq.saturating_add(1);
        match z {
            Some(zv) if zv < 0 => buckets.negative_z.push((zv, order, idx)),
            Some(zv) if zv > 0 => buckets.positive_z.push((zv, order, idx)),
            _ => buckets.positioned_or_zero.push((true, idx)),
        }
        return;
    }

    let next_inside = if is_positioned {
        buckets.positioned_or_zero.push((false, idx));
        true
    } else {
        if !inside_pos {
            buckets.blocks.push(idx);
        }
        inside_pos
    };

    // Per CSS 2.1 Appendix E, non-stacking positioned elements (`z-index: auto`) still propagate
    // child stacking contexts (e.g. `z-index: 50` dropdowns inside a `relative` wrapper).
    for child_id in &node.children {
        if let Some(&child_idx) = index_map.get(child_id) {
            collect_descendant(nodes, index_map, child_idx, next_inside, buckets, seq);
        }
    }
}

fn push_item(
    node: &ResolvedNode,
    creates_context: bool,
    out: &mut Vec<StackingItem>,
    paint_order: &mut u32,
) {
    out.push(StackingItem {
        node_id: node.id,
        z_index: node.style.z_index.unwrap_or(0),
        creates_context,
        paint_order: *paint_order,
        bounds: node.bounds,
        clip_rect: node.clip_rect,
    });
    *paint_order = paint_order.saturating_add(1);
}
