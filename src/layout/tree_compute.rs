//! Incremental `taffy` compute pass, feature-count tracking, and snapshot caching for
//! [`super::tree::LayoutTree`].

use std::collections::HashMap;
use std::hash::BuildHasher;

use taffy::prelude::*;

use crate::error::{Result, RsswindError};
use crate::ir::{NodeId, Rect};
use crate::layout::scroll::apply_scroll_clip_and_positioning;
use crate::layout::stacking::build_stacking_order;
use crate::layout::text::TextMeasurer;
use crate::layout::tree_edges::map_taffy_error;
use crate::layout::tree_types::{
    LayoutSnapshot, RelayoutStats, TreeEntry, collect_resolved, measure_entry,
};

#[derive(Clone, Copy)]
pub(crate) struct ComputeFlags {
    pub(crate) intrinsic: usize,
    pub(crate) subgrid: usize,
    pub(crate) last_baseline: usize,
}

pub(crate) fn compute_feature_counts(entries: &HashMap<NodeId, TreeEntry>) -> ComputeFlags {
    let (mut intrinsic, mut subgrid, mut last_baseline) = (0usize, 0usize, 0usize);
    for e in entries.values() {
        if crate::layout::intrinsic_limits::has_intrinsic_limits(&e.style) {
            intrinsic = intrinsic.saturating_add(1);
        }
        if e.style.grid_subgrid_cols || e.style.grid_subgrid_rows {
            subgrid = subgrid.saturating_add(1);
        }
        if crate::layout::last_baseline::uses_last_baseline(&e.style) {
            last_baseline = last_baseline.saturating_add(1);
        }
    }
    ComputeFlags {
        intrinsic,
        subgrid,
        last_baseline,
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn run_taffy_compute<S: BuildHasher>(
    taffy: &mut TaffyTree<NodeId>,
    entries: &mut HashMap<NodeId, TreeEntry>,
    root_id: NodeId,
    last_viewport: &mut Option<Rect>,
    text_measurer: &mut TextMeasurer,
    viewport: Rect,
    scroll_offsets: &HashMap<NodeId, [f32; 2], S>,
    cached_snapshot: &mut Option<LayoutSnapshot>,
    last_scroll_offsets: &mut HashMap<NodeId, [f32; 2]>,
    last_intrinsic_vals: &mut HashMap<NodeId, [Option<f32>; 4]>,
    flags: ComputeFlags,
    structure_dirty: &mut bool,
) -> Result<LayoutSnapshot> {
    let order_len = entries.len();
    let root_taffy = entries
        .get(&root_id)
        .ok_or_else(|| RsswindError::Layout {
            message: format!("unknown node id {}", root_id.0),
        })?
        .taffy_id;
    let viewport_changed = *last_viewport != Some(viewport);
    if viewport_changed {
        taffy.mark_dirty(root_taffy).map_err(|err| map_taffy_error(&err))?;
        *last_viewport = Some(viewport);
        *structure_dirty = true;
    }
    let scroll_changed = last_scroll_offsets.len() != scroll_offsets.len()
        || scroll_offsets.iter().any(|(k, v)| last_scroll_offsets.get(k) != Some(v));

    if !*structure_dirty
        && !viewport_changed
        && !scroll_changed
        && let Some(prev) = cached_snapshot.as_ref()
    {
        let mut reused = prev.clone();
        reused.stats = RelayoutStats {
            total_nodes: order_len,
            reused_nodes: order_len,
            ..RelayoutStats::default()
        };
        return Ok(reused);
    }
    let dirty_nodes_visited = if *structure_dirty {
        entries
            .values()
            .filter(|e| e.dirty || taffy.dirty(e.taffy_id).unwrap_or(true))
            .count()
    } else {
        0
    };
    let hits_before = text_measurer.cache_hits();
    let misses_before = text_measurer.cache_misses();
    let mut measure_calls = 0usize;
    let saved_intrinsic = if flags.intrinsic > 0 && (*structure_dirty || viewport_changed) {
        super::intrinsic_limits::apply_intrinsic_limits(
            taffy,
            entries,
            text_measurer,
            viewport,
            last_intrinsic_vals,
        )
        .0
    } else {
        Vec::new()
    };
    let saved_subgrid = if *structure_dirty || viewport_changed || cached_snapshot.is_none() {
        run_primary_and_subgrid(
            taffy,
            entries,
            root_taffy,
            viewport,
            text_measurer,
            flags.subgrid > 0,
            &mut measure_calls,
        )?
    } else {
        None
    };
    let stats = RelayoutStats {
        total_nodes: order_len,
        dirty_nodes_visited,
        reused_nodes: order_len.saturating_sub(dirty_nodes_visited),
        measure_calls,
        cache_hits: text_measurer.cache_hits().saturating_sub(hits_before),
        cache_misses: text_measurer.cache_misses().saturating_sub(misses_before),
    };
    let snapshot = finalize_snapshot(
        taffy,
        entries,
        root_id,
        viewport,
        scroll_offsets,
        text_measurer,
        saved_intrinsic,
        saved_subgrid,
        flags.last_baseline > 0,
        last_scroll_offsets,
        stats,
    )?;
    *structure_dirty = false;
    *cached_snapshot = Some(snapshot.clone());
    Ok(snapshot)
}

fn run_primary_and_subgrid(
    taffy: &mut TaffyTree<NodeId>,
    entries: &HashMap<NodeId, TreeEntry>,
    root_taffy: taffy::NodeId,
    viewport: Rect,
    text_measurer: &mut TextMeasurer,
    has_subgrid: bool,
    measure_calls: &mut usize,
) -> Result<Option<Vec<(NodeId, taffy::Style)>>> {
    let available = Size {
        width: AvailableSpace::Definite(viewport.width),
        height: AvailableSpace::Definite(viewport.height),
    };
    taffy
        .compute_layout_with_measure(root_taffy, available, |inputs, _node, ctx, style| {
            measure_entry(inputs, style, ctx, entries, text_measurer, measure_calls)
        })
        .map_err(|err| map_taffy_error(&err))?;
    Ok(if has_subgrid {
        super::subgrid::run_subgrid_passes(
            taffy,
            entries,
            root_taffy,
            available,
            text_measurer,
            measure_calls,
        )
    } else {
        None
    })
}

#[allow(clippy::too_many_arguments)]
fn finalize_snapshot<S: BuildHasher>(
    taffy: &mut TaffyTree<NodeId>,
    entries: &mut HashMap<NodeId, TreeEntry>,
    root_id: NodeId,
    viewport: Rect,
    scroll_offsets: &HashMap<NodeId, [f32; 2], S>,
    text_measurer: &mut TextMeasurer,
    saved_intrinsic: Vec<(NodeId, taffy::Style)>,
    saved_subgrid: Option<Vec<(NodeId, taffy::Style)>>,
    has_last_baseline: bool,
    last_scroll_offsets: &mut HashMap<NodeId, [f32; 2]>,
    stats: RelayoutStats,
) -> Result<LayoutSnapshot> {
    let mut nodes = Vec::with_capacity(stats.total_nodes);
    collect_resolved(taffy, entries, root_id, viewport.x, viewport.y, &mut nodes)?;
    if let Some(sub_saved) = saved_subgrid {
        super::intrinsic_limits::restore_styles(taffy, entries, sub_saved);
    }
    if !saved_intrinsic.is_empty() {
        super::intrinsic_limits::restore_styles(taffy, entries, saved_intrinsic);
    }
    if has_last_baseline {
        super::last_baseline::apply_last_baseline_alignment(&mut nodes, text_measurer);
    }
    let scrollbars = apply_scroll_clip_and_positioning(&mut nodes, viewport, scroll_offsets);
    for node in &nodes {
        if let Some(entry) = entries.get_mut(&node.id) {
            entry.dirty = false;
            entry.last_bounds = node.bounds;
        }
    }
    let stacking = build_stacking_order(&nodes);
    last_scroll_offsets.clear();
    last_scroll_offsets.extend(scroll_offsets.iter().map(|(&k, &v)| (k, v)));
    Ok(LayoutSnapshot {
        nodes,
        stacking,
        scrollbars,
        stats,
    })
}
