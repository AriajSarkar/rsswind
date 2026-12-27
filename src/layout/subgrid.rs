//! Two-pass CSS `subgrid` bridge over `taffy 0.17.0`'s `DetailedGridInfo`.
//!
//! **Upstream gap bridge (`taffy 0.17.0`):** `taffy 0.17.0` computes full parent grid track
//! positions in `DetailedGridInfo`, but lacks native `grid-template-{columns,rows}: subgrid`.
//! When any node sets `grid_subgrid_cols || grid_subgrid_rows`, this bridge slices the parent
//! grid's resolved pixel track sizes and gaps across the child's `(start, end)` span (supporting
//! nested subgrids up to `MAX_SUBGRID_PASSES = 4`), injects explicit `px` tracks into `taffy`, and
//! re-runs layout. Zero overhead when no subgrid node is present. Remove once upstream `taffy`
//! supports native CSS `subgrid`.

use std::collections::HashMap;

use taffy::prelude::*;
use taffy::{DetailedGridInfo, DetailedGridTracksInfo, DetailedLayoutInfo};

use crate::ir::{DisplayMode, NodeId, PositionMode, Rect};
use crate::layout::style_convert::to_taffy_style;
use crate::layout::text::TextMeasurer;
use crate::layout::tree_types::{TreeEntry, measure_entry};

const MAX_SUBGRID_PASSES: usize = 4;

pub(crate) fn has_subgrid(entries: &HashMap<NodeId, TreeEntry>) -> bool {
    entries.values().any(|e| e.style.grid_subgrid_cols || e.style.grid_subgrid_rows)
}

pub(crate) fn run_subgrid_passes(
    taffy: &mut TaffyTree<NodeId>,
    entries: &HashMap<NodeId, TreeEntry>,
    root_taffy: taffy::NodeId,
    available: Size<AvailableSpace>,
    text_measurer: &mut TextMeasurer,
    measure_calls: &mut usize,
) -> Option<Vec<(NodeId, taffy::Style)>> {
    if !has_subgrid(entries) {
        return None;
    }
    let mut saved: HashMap<NodeId, taffy::Style> = HashMap::new();
    for _ in 0..MAX_SUBGRID_PASSES {
        let updates = collect_subgrid_updates(taffy, entries);
        if updates.is_empty() {
            break;
        }
        let mut changed = false;
        for (id, cols, rows, gap_x, gap_y) in updates {
            let Some(entry) = entries.get(&id) else {
                continue;
            };
            let current = taffy
                .style(entry.taffy_id)
                .ok()
                .cloned()
                .unwrap_or_else(|| to_taffy_style(&entry.style, entry.effective_zoom));
            saved.entry(id).or_insert_with(|| current.clone());
            let mut next = current.clone();
            if let Some(c) = cols {
                next.grid_template_columns = c;
            }
            if let Some(r) = rows {
                next.grid_template_rows = r;
            }
            if let Some(gx) = gap_x {
                next.gap.width = length(gx);
            }
            if let Some(gy) = gap_y {
                next.gap.height = length(gy);
            }
            if next != current && taffy.set_style(entry.taffy_id, next).is_ok() {
                changed = true;
            }
        }
        if !changed {
            break;
        }
        let _ = taffy.compute_layout_with_measure(root_taffy, available, |inputs, _n, ctx, st| {
            measure_entry(inputs, st, ctx, entries, text_measurer, measure_calls)
        });
    }
    Some(saved.into_iter().collect())
}

type SubgridUpdate = (
    NodeId,
    Option<Vec<GridTemplateComponent<String>>>,
    Option<Vec<GridTemplateComponent<String>>>,
    Option<f32>,
    Option<f32>,
);

fn collect_subgrid_updates(
    taffy: &TaffyTree<NodeId>,
    entries: &HashMap<NodeId, TreeEntry>,
) -> Vec<SubgridUpdate> {
    let mut updates = Vec::new();
    for (&id, entry) in entries {
        if entry.style.display != DisplayMode::Grid
            || (!entry.style.grid_subgrid_cols && !entry.style.grid_subgrid_rows)
        {
            continue;
        }
        let Some(parent_id) = entry.parent else {
            continue;
        };
        let Some(parent) = entries.get(&parent_id) else {
            continue;
        };
        if parent.style.display != DisplayMode::Grid {
            continue;
        }
        let DetailedLayoutInfo::Grid(grid_info) = taffy.detailed_layout_info(parent.taffy_id)
        else {
            continue;
        };
        // `taffy 0.17.0` lists `grid_info.items` in in-flow `order`-sorted child order.
        let Some(child_pos) = inflow_grid_child_index(parent, entries, id) else {
            continue;
        };
        let Some(item_info) = find_grid_item_info(grid_info, child_pos) else {
            continue;
        };
        let cols = entry.style.grid_subgrid_cols.then(|| {
            slice_tracks(&grid_info.columns, item_info.column_start, item_info.column_end)
        });
        let rows = entry
            .style
            .grid_subgrid_rows
            .then(|| slice_tracks(&grid_info.rows, item_info.row_start, item_info.row_end));
        let gap_x = entry
            .style
            .grid_subgrid_cols
            .then_some(parent.style.gap[0] * parent.effective_zoom);
        let gap_y = entry
            .style
            .grid_subgrid_rows
            .then_some(parent.style.gap[1] * parent.effective_zoom);
        updates.push((id, cols, rows, gap_x, gap_y));
    }
    updates
}

fn inflow_grid_child_index(
    parent: &TreeEntry,
    entries: &HashMap<NodeId, TreeEntry>,
    target: NodeId,
) -> Option<usize> {
    let mut inflow: Vec<(i32, usize, NodeId)> = parent
        .children
        .iter()
        .enumerate()
        .filter_map(|(dom_i, &cid)| {
            let entry = entries.get(&cid)?;
            if entry.style.display == DisplayMode::None
                || matches!(entry.style.position, PositionMode::Absolute | PositionMode::Fixed)
            {
                return None;
            }
            Some((entry.style.order, dom_i, cid))
        })
        .collect();
    inflow.sort_by_key(|&(ord, dom_i, _)| (ord, dom_i));
    inflow.iter().position(|&(_, _, cid)| cid == target)
}

fn find_grid_item_info(
    grid_info: &DetailedGridInfo,
    child_pos: usize,
) -> Option<&taffy::DetailedGridItemsInfo> {
    grid_info.items.get(child_pos)
}

fn slice_tracks(
    tracks: &DetailedGridTracksInfo,
    start_1based: u16,
    end_1based: u16,
) -> Vec<GridTemplateComponent<String>> {
    let total = tracks.positions.len();
    if total == 0 {
        return Vec::new();
    }
    let start = usize::from(start_1based.saturating_sub(1)).min(total.saturating_sub(1));
    let end = usize::from(end_1based.saturating_sub(1)).clamp(start.saturating_add(1), total);
    tracks.positions[start..end]
        .iter()
        .map(|pos| GridTemplateComponent::Single(length((pos.end - pos.start).max(0.0))))
        .collect()
}

/// Computes root-space border-box bounds helper used in tests and diagnostics.
#[allow(dead_code)]
pub(crate) fn rect_close(a: Rect, b: Rect, tol: f32) -> bool {
    (a.x - b.x).abs() <= tol
        && (a.y - b.y).abs() <= tol
        && (a.width - b.width).abs() <= tol
        && (a.height - b.height).abs() <= tol
}
