//! CSS 2.1 / CSS 3 stacking context builder over resolved layout nodes.

use std::collections::HashMap;

use crate::ir::{
    BlendMode, ComputedStyle, DisplayMode, MaskSpec, NodeId, PositionMode, ResolvedNode,
    StackingItem,
};

/// Returns `true` if `style` establishes a new CSS stacking context (assuming a positioned or
/// flex/grid item context for `z-index`).
#[must_use]
pub fn creates_stacking_context(style: &ComputedStyle) -> bool {
    creates_stacking_context_in(style, true)
}

pub(crate) fn creates_stacking_context_in(style: &ComputedStyle, z_index_applies: bool) -> bool {
    (z_index_applies && style.z_index.is_some())
        || style.opacity < 0.999
        || style.blur > 0.05
        || !style.filters.is_identity()
        || !style.backdrop_filters.is_identity()
        || style.mix_blend_mode != BlendMode::Normal
        || !matches!(style.mask, MaskSpec::None)
        || !style.drop_shadows.is_empty()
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

fn ordered_children(
    nodes: &[ResolvedNode],
    index_map: &HashMap<NodeId, usize>,
    parent: &ResolvedNode,
) -> Vec<usize> {
    let mut child_indices: Vec<(usize, usize)> = parent
        .children
        .iter()
        .enumerate()
        .filter_map(|(dom_i, cid)| index_map.get(cid).map(|&cidx| (dom_i, cidx)))
        .collect();
    if matches!(parent.style.display, DisplayMode::Flex | DisplayMode::Grid) {
        child_indices.sort_by_key(|&(dom_i, cidx)| (nodes[cidx].style.order, dom_i));
    }
    child_indices.into_iter().map(|(_, cidx)| cidx).collect()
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
    if root.style.display != DisplayMode::Contents {
        push_item(root, creates_stacking_context_in(&root.style, true), out, paint_order);
    }

    let mut buckets = ContextBuckets::default();
    let mut seq = 0usize;
    let root_is_flex_grid = matches!(root.style.display, DisplayMode::Flex | DisplayMode::Grid);
    for child_idx in ordered_children(nodes, index_map, root) {
        collect_descendant(
            nodes,
            index_map,
            child_idx,
            false,
            root_is_flex_grid,
            &mut buckets,
            &mut seq,
        );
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
    let parent_fg = matches!(node.style.display, DisplayMode::Flex | DisplayMode::Grid);
    for child_idx in ordered_children(nodes, index_map, node) {
        emit_static_descendants(nodes, index_map, child_idx, parent_fg, out, paint_order);
    }
}

fn emit_static_descendants(
    nodes: &[ResolvedNode],
    index_map: &HashMap<NodeId, usize>,
    idx: usize,
    parent_is_flex_grid: bool,
    out: &mut Vec<StackingItem>,
    paint_order: &mut u32,
) {
    let node = &nodes[idx];
    let z_applies = parent_is_flex_grid || node.style.position != PositionMode::Static;
    if node.style.display == DisplayMode::None
        || creates_stacking_context_in(&node.style, z_applies)
        || node.style.position != PositionMode::Static
    {
        return;
    }
    push_item(node, false, out, paint_order);
    let child_fg = matches!(node.style.display, DisplayMode::Flex | DisplayMode::Grid);
    for child_idx in ordered_children(nodes, index_map, node) {
        emit_static_descendants(nodes, index_map, child_idx, child_fg, out, paint_order);
    }
}

fn collect_descendant(
    nodes: &[ResolvedNode],
    index_map: &HashMap<NodeId, usize>,
    idx: usize,
    inside_pos: bool,
    parent_is_flex_grid: bool,
    buckets: &mut ContextBuckets,
    seq: &mut usize,
) {
    let node = &nodes[idx];
    if node.style.display == DisplayMode::None {
        return;
    }
    if node.style.display == DisplayMode::Contents {
        for child_idx in ordered_children(nodes, index_map, node) {
            collect_descendant(
                nodes,
                index_map,
                child_idx,
                inside_pos,
                parent_is_flex_grid,
                buckets,
                seq,
            );
        }
        return;
    }

    let z = node.style.z_index;
    let is_positioned = node.style.position != PositionMode::Static;
    let z_applies = is_positioned || parent_is_flex_grid;
    let is_context = creates_stacking_context_in(&node.style, z_applies);

    if is_context {
        let order = *seq;
        *seq = seq.saturating_add(1);
        match (z_applies, z) {
            (true, Some(zv)) if zv < 0 => buckets.negative_z.push((zv, order, idx)),
            (true, Some(zv)) if zv > 0 => buckets.positive_z.push((zv, order, idx)),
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
    let child_fg = matches!(node.style.display, DisplayMode::Flex | DisplayMode::Grid);
    for child_idx in ordered_children(nodes, index_map, node) {
        collect_descendant(nodes, index_map, child_idx, next_inside, child_fg, buckets, seq);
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
