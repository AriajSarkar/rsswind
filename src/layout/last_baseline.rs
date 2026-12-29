//! Post-layout CSS `last baseline` alignment bridge for `taffy 0.17.0`.
//!
//! **Upstream gap bridge (`taffy 0.17.0`):** `taffy::AlignItemsKeyword` only provides `Baseline`
//! (first baseline) without `LastBaseline`. When a flex/grid container sets
//! `align_items: LastBaseline` or a child sets `align_self: LastBaseline`, this pass measures each
//! item's actual last-line baseline via `parley` and shifts items vertically so their last
//! baselines align to the maximum baseline in the row. Zero work when unused. Remove once upstream
//! `taffy` supports `AlignItems::LAST_BASELINE`.

use std::collections::HashMap;

use crate::ir::{AlignMode, DisplayMode, FlexDirection, NodeId, ResolvedNode};
use crate::layout::style_convert::scale_text_style;
use crate::layout::text::{TextDirection, TextMeasurer};

pub(crate) fn uses_last_baseline(style: &crate::ir::ComputedStyle) -> bool {
    style.align_items == AlignMode::LastBaseline
        || style.align_self == Some(AlignMode::LastBaseline)
}

pub(crate) fn apply_last_baseline_alignment(
    nodes: &mut [ResolvedNode],
    text_measurer: &mut TextMeasurer,
) {
    let index_map: HashMap<NodeId, usize> =
        nodes.iter().enumerate().map(|(i, n)| (n.id, i)).collect();
    let container_ids: Vec<usize> = nodes
        .iter()
        .enumerate()
        .filter(|(_, n)| {
            matches!(n.style.display, DisplayMode::Flex | DisplayMode::Grid)
                && (n.style.align_items == AlignMode::LastBaseline
                    || n.children.iter().any(|cid| {
                        index_map.get(cid).is_some_and(|&ci| {
                            nodes[ci].style.align_self == Some(AlignMode::LastBaseline)
                        })
                    }))
        })
        .map(|(i, _)| i)
        .collect();
    for cidx in container_ids {
        let is_col_flex = nodes[cidx].style.display == DisplayMode::Flex
            && matches!(
                nodes[cidx].style.flex_direction,
                FlexDirection::Column | FlexDirection::ColumnReverse
            );
        if is_col_flex {
            continue;
        }
        let parent_align = nodes[cidx].style.align_items;
        let children = nodes[cidx].children.clone();
        let mut group: Vec<(usize, f32)> = Vec::new();
        let mut max_baseline = 0.0_f32;
        for cid in children {
            let Some(&idx) = index_map.get(&cid) else {
                continue;
            };
            let effective = nodes[idx].style.align_self.unwrap_or(parent_align);
            if effective != AlignMode::LastBaseline {
                continue;
            }
            let base = node_last_baseline(nodes, &index_map, idx, text_measurer);
            let abs_base = nodes[idx].bounds.y + base;
            max_baseline = max_baseline.max(abs_base);
            group.push((idx, abs_base));
        }
        for (idx, abs_base) in group {
            let delta = max_baseline - abs_base;
            if delta.abs() > 0.1 {
                shift_subtree_y(nodes, &index_map, idx, delta);
            }
        }
    }
}

fn node_last_baseline(
    nodes: &[ResolvedNode],
    index_map: &HashMap<NodeId, usize>,
    idx: usize,
    text_measurer: &mut TextMeasurer,
) -> f32 {
    let node = &nodes[idx];
    if let Some(text) = node.text.as_deref()
        && !text.is_empty()
    {
        let pad_top = node.style.padding.top + node.style.borders.top.width;
        let pad_x = node.style.padding.left
            + node.style.padding.right
            + node.style.borders.left.width
            + node.style.borders.right.width;
        let max_w = (node.bounds.width - pad_x).max(0.0);
        let scaled = scale_text_style(&node.style.text, node.style.zoom);
        let metrics = text_measurer.measure_cached(text, &scaled, Some(max_w), TextDirection::Auto);
        if metrics.line_count > 0 {
            return pad_top + metrics.last_baseline;
        }
    }
    if let Some(&last_cid) = node.children.last()
        && let Some(&child_idx) = index_map.get(&last_cid)
    {
        return (nodes[child_idx].bounds.y - node.bounds.y)
            + node_last_baseline(nodes, index_map, child_idx, text_measurer);
    }
    node.bounds.height
}

fn shift_subtree_y(
    nodes: &mut [ResolvedNode],
    index_map: &HashMap<NodeId, usize>,
    root_idx: usize,
    delta_y: f32,
) {
    let mut stack = vec![root_idx];
    while let Some(idx) = stack.pop() {
        nodes[idx].bounds.y += delta_y;
        let kids = nodes[idx].children.clone();
        for cid in kids {
            if let Some(&cidx) = index_map.get(&cid) {
                stack.push(cidx);
            }
        }
    }
}
