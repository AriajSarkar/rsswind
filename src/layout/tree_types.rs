//! Snapshot types, measure callbacks, and resolved-node collection for `layout::tree`.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use taffy::prelude::*;
use taffy::{LayoutInput, LayoutOutput, compute_leaf_layout};

use crate::error::{Result, RsswindError};
use crate::ir::{ComputedStyle, DisplayMode, NodeId, Rect, ResolvedNode, RgbaImage, StackingItem};
use crate::layout::style_convert::scale_text_style;
use crate::layout::text::TextMeasurer;

pub(crate) use crate::layout::tree_edges::{make_leaf_entry, map_taffy_error};

/// Width and height of a container node for height-aware `@container-size` queries (Tailwind v4.3).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ContainerQuerySize {
    /// Computed width in logical pixels.
    pub width: f32,
    /// Computed height in logical pixels.
    pub height: f32,
}

/// Metrics describing how much work the most recent layout pass performed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RelayoutStats {
    /// Total nodes present in the layout tree.
    pub total_nodes: usize,
    /// Nodes marked dirty (including propagated ancestor chains) before layout ran.
    pub dirty_nodes_visited: usize,
    /// Clean nodes whose cached `taffy` layout was reused without dirtying.
    pub reused_nodes: usize,
    /// Number of times `taffy` invoked the text measure callback during this pass.
    pub measure_calls: usize,
    /// `TextMeasurer` cache hits recorded during this pass.
    pub cache_hits: u64,
    /// `TextMeasurer` cache misses recorded during this pass.
    pub cache_misses: u64,
}

/// Complete output of a [`crate::layout::LayoutTree::compute_layout`] pass.
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutSnapshot {
    /// Resolved node geometries, clips, and scroll offsets.
    pub nodes: Vec<ResolvedNode>,
    /// Paint / hit-test sequence ordered per CSS 2.1 / CSS 3 stacking rules.
    pub stacking: Vec<StackingItem>,
    /// Scrollbar tracks, thumbs, and reserved gutters for scroll containers.
    pub scrollbars: Vec<ScrollbarGeometry>,
    /// Incremental relayout statistics for the pass.
    pub stats: RelayoutStats,
}

use crate::layout::scrollbar::ScrollbarGeometry;

pub(crate) struct TreeEntry {
    pub(crate) taffy_id: taffy::NodeId,
    pub(crate) parent: Option<NodeId>,
    pub(crate) children: Vec<NodeId>,
    pub(crate) style: ComputedStyle,
    pub(crate) text: Option<String>,
    pub(crate) image: Option<Arc<RgbaImage>>,
    pub(crate) effective_zoom: f32,
    pub(crate) dirty: bool,
    pub(crate) last_bounds: Rect,
}

pub(crate) fn measure_entry(
    inputs: LayoutInput,
    style: &Style,
    context: Option<&mut NodeId>,
    entries: &HashMap<NodeId, TreeEntry>,
    text_measurer: &mut TextMeasurer,
    measure_calls: &mut usize,
) -> LayoutOutput {
    compute_leaf_layout(
        inputs,
        style,
        |_, _| 0.0,
        |known_dimensions, available_space| {
            let Some(node_id) = context else {
                return Size::ZERO;
            };
            let Some(entry) = entries.get(node_id) else {
                return Size::ZERO;
            };
            let Some(text) = entry.text.as_deref() else {
                if let Some(image) = entry.image.as_deref() {
                    *measure_calls = measure_calls.saturating_add(1);
                    #[allow(clippy::cast_precision_loss)]
                    let (iw, ih) = (
                        image.width as f32 * entry.effective_zoom,
                        image.height as f32 * entry.effective_zoom,
                    );
                    let aspect = if ih > 0.0 {
                        iw / ih
                    } else {
                        1.0
                    };
                    let width = known_dimensions
                        .width
                        .unwrap_or_else(|| known_dimensions.height.map_or(iw, |h| h * aspect));
                    let height = known_dimensions.height.unwrap_or_else(|| {
                        known_dimensions.width.map_or(ih, |w| w / aspect.max(1e-4))
                    });
                    return Size {
                        width,
                        height,
                    };
                }
                return Size::ZERO;
            };
            *measure_calls = measure_calls.saturating_add(1);
            let max_advance = match available_space.width {
                AvailableSpace::Definite(w) => Some(w.max(0.0)),
                AvailableSpace::MinContent => Some(0.0),
                AvailableSpace::MaxContent => None,
            };
            let scaled = scale_text_style(&entry.style.text, entry.effective_zoom);
            let indent = entry.style.text_indent * entry.effective_zoom;
            let (w, h) = text_measurer.measure_size_with_indent(text, &scaled, max_advance, indent);
            Size {
                width: known_dimensions.width.unwrap_or(w),
                height: known_dimensions.height.unwrap_or(h),
            }
        },
    )
}

pub(crate) fn collect_resolved(
    taffy: &TaffyTree<NodeId>,
    entries: &HashMap<NodeId, TreeEntry>,
    id: NodeId,
    origin_x: f32,
    origin_y: f32,
    out: &mut Vec<ResolvedNode>,
) -> Result<()> {
    let mut visited = HashSet::new();
    collect_resolved_inner(taffy, entries, id, origin_x, origin_y, &mut visited, out)
}

fn collect_resolved_inner(
    taffy: &TaffyTree<NodeId>,
    entries: &HashMap<NodeId, TreeEntry>,
    id: NodeId,
    origin_x: f32,
    origin_y: f32,
    visited: &mut HashSet<NodeId>,
    out: &mut Vec<ResolvedNode>,
) -> Result<()> {
    if !visited.insert(id) {
        return Err(RsswindError::Layout {
            message: format!("cycle detected in layout tree at node {}", id.0),
        });
    }
    let entry = entries.get(&id).ok_or_else(|| RsswindError::Layout {
        message: format!("unknown node id {}", id.0),
    })?;
    let (bounds, cx, cy) = if entry.style.display == DisplayMode::Contents {
        (Rect::ZERO, origin_x, origin_y)
    } else {
        let l = taffy.layout(entry.taffy_id).map_err(|err| map_taffy_error(&err))?;
        let r = Rect {
            x: origin_x + l.location.x,
            y: origin_y + l.location.y,
            width: l.size.width,
            height: l.size.height,
        };
        (r, r.x, r.y)
    };
    out.push(ResolvedNode {
        id,
        parent: entry.parent,
        bounds,
        clip_rect: None,
        scroll_offset: [0.0, 0.0],
        content_size: [bounds.width, bounds.height],
        style: entry.style.clone(),
        text: entry.text.clone(),
        image: entry.image.clone(),
        children: entry.children.clone(),
    });
    for &cid in &entry.children {
        collect_resolved_inner(taffy, entries, cid, cx, cy, visited, out)?;
    }
    Ok(())
}
