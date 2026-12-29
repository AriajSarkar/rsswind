//! Pre-measured intrinsic `min-*` / `max-*` dimension limits bridge for `taffy 0.17.0`.
//!
//! **Upstream gap bridge (`taffy 0.17.0`):** `taffy::Dimension` supports `min_content`,
//! `max_content`, and `fit_content`, whereas `taffy::LengthPercentageAuto` (used by `min_size` /
//! `max_size`) only supports `length`, `percent`, `auto`, and `calc`. This bridge resolves
//! `min_width_intrinsic`, `max_width_intrinsic`, `min_height_intrinsic`, and
//! `max_height_intrinsic` safely into pixel overrides only when a node actually uses them, keeping
//! normal trees zero-overhead. Remove once upstream `taffy` adds intrinsic variants to
//! `LengthPercentageAuto`.

use std::collections::{HashMap, HashSet};

use taffy::prelude::*;

use crate::ir::{
    BoxSizing, ComputedStyle, DisplayMode, FlexDirection, IntrinsicSize, LineStyle, NodeId, Rect,
};
use crate::layout::style_convert::{sanitize_zoom, scale_text_style, to_taffy_style};
use crate::layout::text::TextMeasurer;
use crate::layout::tree_types::TreeEntry;

pub(crate) fn has_intrinsic_limits(style: &ComputedStyle) -> bool {
    style.min_width_intrinsic.is_some()
        || style.max_width_intrinsic.is_some()
        || style.min_height_intrinsic.is_some()
        || style.max_height_intrinsic.is_some()
}

pub(crate) fn apply_intrinsic_limits(
    taffy: &mut TaffyTree<NodeId>,
    entries: &HashMap<NodeId, TreeEntry>,
    text_measurer: &mut TextMeasurer,
    viewport: Rect,
    prev_vals: &mut HashMap<NodeId, [Option<f32>; 4]>,
) -> (Vec<(NodeId, taffy::Style)>, bool) {
    let targets: Vec<NodeId> = entries
        .iter()
        .filter(|(_, e)| has_intrinsic_limits(&e.style))
        .map(|(&id, _)| id)
        .collect();
    if targets.is_empty() {
        prev_vals.clear();
        return (Vec::new(), false);
    }
    let mut restored = Vec::with_capacity(targets.len());
    let mut any_changed = false;
    for id in targets {
        let Some(entry) = entries.get(&id) else {
            continue;
        };
        let mut tstyle = to_taffy_style(&entry.style, entry.effective_zoom);
        let original = tstyle.clone();
        let avail_w = entry
            .parent
            .and_then(|pid| entries.get(&pid))
            .and_then(|p| p.style.width.map(|w| w * p.effective_zoom))
            .unwrap_or(viewport.width)
            .max(0.0);
        let avail_h = entry
            .parent
            .and_then(|pid| entries.get(&pid))
            .and_then(|p| p.style.height.map(|h| h * p.effective_zoom))
            .unwrap_or(viewport.height)
            .max(0.0);
        let mut resolved = [None; 4];
        if let Some(kind) = entry.style.min_width_intrinsic {
            let v = resolve_axis_intrinsic(entries, text_measurer, id, kind, true, avail_w);
            tstyle.min_size.width = length(v);
            resolved[0] = Some(v);
        }
        if let Some(kind) = entry.style.max_width_intrinsic {
            let v = resolve_axis_intrinsic(entries, text_measurer, id, kind, true, avail_w);
            tstyle.max_size.width = length(v);
            resolved[1] = Some(v);
        }
        if let Some(kind) = entry.style.min_height_intrinsic {
            let v = resolve_axis_intrinsic(entries, text_measurer, id, kind, false, avail_h);
            tstyle.min_size.height = length(v);
            resolved[2] = Some(v);
        }
        if let Some(kind) = entry.style.max_height_intrinsic {
            let v = resolve_axis_intrinsic(entries, text_measurer, id, kind, false, avail_h);
            tstyle.max_size.height = length(v);
            resolved[3] = Some(v);
        }
        let changed = prev_vals.get(&id).is_none_or(|prev| {
            prev.iter().zip(resolved.iter()).any(|(a, b)| match (a, b) {
                (Some(x), Some(y)) => (x - y).abs() > 0.05,
                (None, None) => false,
                _ => true,
            })
        });
        if changed {
            prev_vals.insert(id, resolved);
            any_changed = true;
            let _ = taffy.mark_dirty(entry.taffy_id);
        }
        if taffy.set_style(entry.taffy_id, tstyle).is_ok() {
            restored.push((id, original));
        }
    }
    (restored, any_changed)
}

pub(crate) fn restore_styles(
    taffy: &mut TaffyTree<NodeId>,
    entries: &HashMap<NodeId, TreeEntry>,
    saved: Vec<(NodeId, taffy::Style)>,
) {
    for (id, style) in saved {
        if let Some(entry) = entries.get(&id) {
            let _ = taffy.set_style(entry.taffy_id, style);
        }
    }
}

fn resolve_axis_intrinsic(
    entries: &HashMap<NodeId, TreeEntry>,
    text_measurer: &mut TextMeasurer,
    id: NodeId,
    kind: IntrinsicSize,
    horizontal: bool,
    available: f32,
) -> f32 {
    let mut visited = HashSet::new();
    match kind {
        IntrinsicSize::Auto => 0.0,
        IntrinsicSize::MinContent => {
            measure_subtree(entries, text_measurer, id, true, horizontal, &mut visited)
        }
        IntrinsicSize::MaxContent => {
            measure_subtree(entries, text_measurer, id, false, horizontal, &mut visited)
        }
        IntrinsicSize::FitContent => {
            let min_c = measure_subtree(entries, text_measurer, id, true, horizontal, &mut visited);
            visited.clear();
            let max_c =
                measure_subtree(entries, text_measurer, id, false, horizontal, &mut visited);
            max_c.min(available).max(min_c)
        }
    }
}

fn edge_extra(style: &ComputedStyle, zoom: f32, horizontal: bool) -> f32 {
    if style.box_sizing == BoxSizing::BorderBox {
        let side = |s: &crate::ir::BorderSide| {
            if s.style == LineStyle::None {
                0.0
            } else {
                s.width.max(0.0) * zoom
            }
        };
        if horizontal {
            (style.padding.left + style.padding.right) * zoom
                + side(&style.borders.left)
                + side(&style.borders.right)
        } else {
            (style.padding.top + style.padding.bottom) * zoom
                + side(&style.borders.top)
                + side(&style.borders.bottom)
        }
    } else {
        0.0
    }
}

fn measure_subtree(
    entries: &HashMap<NodeId, TreeEntry>,
    text_measurer: &mut TextMeasurer,
    id: NodeId,
    min_mode: bool,
    horizontal: bool,
    visited: &mut HashSet<NodeId>,
) -> f32 {
    if !visited.insert(id) {
        return 0.0;
    }
    let Some(entry) = entries.get(&id) else {
        return 0.0;
    };
    let z = sanitize_zoom(entry.effective_zoom);
    let extra = edge_extra(&entry.style, z, horizontal);
    if entry.children.is_empty() {
        let content = measure_leaf_content(entry, text_measurer, min_mode, horizontal, z);
        visited.remove(&id);
        return content + extra;
    }
    let is_row = entry.style.display == DisplayMode::Flex
        && matches!(entry.style.flex_direction, FlexDirection::Row | FlexDirection::RowReverse);
    let is_col = entry.style.display == DisplayMode::Flex
        && matches!(
            entry.style.flex_direction,
            FlexDirection::Column | FlexDirection::ColumnReverse
        );
    let sum_axis = (horizontal && is_row) || (!horizontal && is_col);
    let gap = if horizontal {
        entry.style.gap[0] * z
    } else {
        entry.style.gap[1] * z
    };
    let mut acc = 0.0_f32;
    for (idx, &cid) in entry.children.iter().enumerate() {
        let child_val = measure_subtree(entries, text_measurer, cid, min_mode, horizontal, visited);
        if sum_axis {
            acc += child_val;
            if idx > 0 {
                acc += gap;
            }
        } else {
            acc = acc.max(child_val);
        }
    }
    visited.remove(&id);
    acc + extra
}

fn measure_leaf_content(
    entry: &TreeEntry,
    text_measurer: &mut TextMeasurer,
    min_mode: bool,
    horizontal: bool,
    zoom: f32,
) -> f32 {
    if let Some(text) = entry.text.as_deref() {
        let scaled = scale_text_style(&entry.style.text, zoom);
        let max_adv = if min_mode {
            Some(0.0)
        } else {
            None
        };
        let (w, h) = text_measurer.measure_size(text, &scaled, max_adv);
        return if horizontal {
            w
        } else {
            h
        };
    }
    if let Some(img) = entry.image.as_deref() {
        #[allow(clippy::cast_precision_loss)]
        return if horizontal {
            img.width as f32 * zoom
        } else {
            img.height as f32 * zoom
        };
    }
    if horizontal {
        entry.style.width.unwrap_or(0.0) * zoom
    } else {
        entry.style.height.unwrap_or(0.0) * zoom
    }
}
