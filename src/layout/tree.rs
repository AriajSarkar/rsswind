//! Incremental multi-node layout tree backed by `taffy` and [`TextMeasurer`].

use std::collections::HashMap;
use std::hash::BuildHasher;
use std::sync::Arc;

use taffy::prelude::*;

use crate::error::{Result, RsswindError};
use crate::ir::{ComputedStyle, NodeId, Rect, RgbaImage};
use crate::layout::style_convert::{sanitize_zoom, to_taffy_style};
use crate::layout::text::TextMeasurer;
use crate::layout::tree_edges::{attach_children, dedup_children, propagate_zoom};
pub use crate::layout::tree_types::{ContainerQuerySize, LayoutSnapshot, RelayoutStats};
use crate::layout::tree_types::{TreeEntry, make_leaf_entry, map_taffy_error, run_taffy_compute};

/// Multi-node layout engine combining `taffy` flex/grid/block layout with cached `parley` text.
pub struct LayoutTree {
    pub(crate) taffy: TaffyTree<NodeId>,
    pub(crate) entries: HashMap<NodeId, TreeEntry>,
    pub(crate) order: Vec<NodeId>,
    pub(crate) root: Option<NodeId>,
    pub(crate) text_measurer: TextMeasurer,
    pub(crate) scroll_offsets: HashMap<NodeId, [f32; 2]>,
    last_viewport: Option<Rect>,
    last_stats: RelayoutStats,
}

impl Default for LayoutTree {
    fn default() -> Self {
        Self::new()
    }
}

impl LayoutTree {
    /// Creates an empty layout tree at `1.0x` DPI scale.
    #[must_use]
    pub fn new() -> Self {
        Self {
            taffy: TaffyTree::new(),
            entries: HashMap::new(),
            order: Vec::new(),
            root: None,
            text_measurer: TextMeasurer::new(),
            scroll_offsets: HashMap::new(),
            last_viewport: None,
            last_stats: RelayoutStats::default(),
        }
    }

    /// Sets fractional DPI scaling (`0.5..=4.0`) on the underlying [`TextMeasurer`].
    pub fn set_dpi_scale(&mut self, scale: f32) {
        self.text_measurer.set_dpi_scale(scale);
    }

    /// Registers custom/icon font bytes (TTF/OTF/TTC) into the underlying [`TextMeasurer`].
    pub fn register_font_bytes(&mut self, bytes: Vec<u8>) -> usize {
        self.text_measurer.register_font_bytes(bytes)
    }

    /// Clears layout nodes for a fresh tree pass while keeping loaded fonts and text caches warm.
    pub fn reset_nodes(&mut self) {
        self.taffy.clear();
        self.entries.clear();
        self.order.clear();
        self.root = None;
        self.last_viewport = None;
    }

    /// Inserts a leaf node (optionally carrying text measured via `parley`).
    ///
    /// # Errors
    ///
    /// Returns [`RsswindError::Layout`] if `taffy` rejects node creation.
    pub fn insert_leaf(
        &mut self,
        id: NodeId,
        style: ComputedStyle,
        text: Option<String>,
    ) -> Result<()> {
        self.insert_leaf_with_image(id, style, text, None)
    }

    /// Inserts a leaf node carrying optional text and/or an RGBA8 raster image.
    ///
    /// # Errors
    ///
    /// Returns [`RsswindError::Layout`] if `taffy` rejects node creation.
    pub fn insert_leaf_with_image(
        &mut self,
        id: NodeId,
        style: ComputedStyle,
        text: Option<String>,
        image: Option<Arc<RgbaImage>>,
    ) -> Result<()> {
        let entry = make_leaf_entry(&mut self.taffy, id, style, text, image)?;
        self.entries.insert(id, entry);
        self.order.push(id);
        Ok(())
    }

    /// Inserts a container node and attaches `children` in order.
    ///
    /// # Errors
    ///
    /// Returns [`RsswindError::Layout`] if any child ID is unknown or `taffy` fails.
    pub fn insert_container(
        &mut self,
        id: NodeId,
        style: ComputedStyle,
        children: &[NodeId],
    ) -> Result<()> {
        let unique = dedup_children(children);
        if unique.contains(&id) {
            return Err(RsswindError::Layout {
                message: format!("layout node {} cannot be its own child", id.0),
            });
        }
        let zoom = sanitize_zoom(style.zoom);
        let taffy_children =
            attach_children(&mut self.taffy, &mut self.entries, id, style.display, &unique)?;
        let taffy_id = self
            .taffy
            .new_with_children(to_taffy_style(&style, zoom), &taffy_children)
            .map_err(|err| map_taffy_error(&err))?;
        self.taffy
            .set_node_context(taffy_id, Some(id))
            .map_err(|err| map_taffy_error(&err))?;
        self.entries.insert(
            id,
            TreeEntry {
                taffy_id,
                parent: None,
                children: unique,
                style,
                text: None,
                image: None,
                effective_zoom: zoom,
                dirty: true,
                last_bounds: Rect::ZERO,
            },
        );
        self.order.push(id);
        propagate_zoom(&mut self.taffy, &mut self.entries, id, 1.0);
        Ok(())
    }

    /// Selects the root node used for layout computation.
    ///
    /// # Errors
    ///
    /// Returns [`RsswindError::Layout`] if `id` does not exist in the tree.
    pub fn set_root(&mut self, id: NodeId) -> Result<()> {
        let _ = self.entry(id)?;
        self.root = Some(id);
        propagate_zoom(&mut self.taffy, &mut self.entries, id, 1.0);
        Ok(())
    }

    /// Sets a scroll container's requested `[x, y]` offset (clamped during snapshot build).
    pub fn set_scroll_offset(&mut self, id: NodeId, offset: [f32; 2]) {
        self.scroll_offsets.insert(id, offset);
    }

    /// Replaces the entire scroll-offset table so an external state store remains authoritative.
    pub fn set_scroll_offsets<S: BuildHasher>(&mut self, offsets: &HashMap<NodeId, [f32; 2], S>) {
        self.scroll_offsets.clear();
        self.scroll_offsets.extend(offsets.iter().map(|(&k, &v)| (k, v)));
    }

    /// Returns the last computed dimensions of `id` for height-aware `@container-size` queries.
    #[must_use]
    pub fn container_dimensions(&self, id: NodeId) -> Option<ContainerQuerySize> {
        self.entries.get(&id).map(|e| ContainerQuerySize {
            width: e.last_bounds.width,
            height: e.last_bounds.height,
        })
    }

    /// Returns statistics captured during the most recent [`Self::compute_layout`] pass.
    #[must_use]
    pub const fn last_stats(&self) -> RelayoutStats {
        self.last_stats
    }

    /// Computes layout incrementally for `viewport` using this tree's stored scroll offsets.
    ///
    /// # Errors
    ///
    /// Returns [`RsswindError::Layout`] if no root is set or `taffy` returns an error.
    pub fn compute_layout(&mut self, viewport: Rect) -> Result<LayoutSnapshot> {
        let offsets = self.scroll_offsets.clone();
        self.compute_layout_with_scroll(viewport, &offsets)
    }

    /// Computes layout incrementally for `viewport` using caller-supplied `scroll_offsets` as the
    /// single source of truth (no stale duplicate map divergence).
    ///
    /// # Errors
    ///
    /// Returns [`RsswindError::Layout`] if no root is set or `taffy` returns an error.
    pub fn compute_layout_with_scroll<S: BuildHasher>(
        &mut self,
        viewport: Rect,
        scroll_offsets: &HashMap<NodeId, [f32; 2], S>,
    ) -> Result<LayoutSnapshot> {
        let root_id = self.root.ok_or_else(|| RsswindError::Layout {
            message: "layout tree has no root node".to_owned(),
        })?;
        let snapshot = run_taffy_compute(
            &mut self.taffy,
            &mut self.entries,
            root_id,
            &mut self.last_viewport,
            &mut self.text_measurer,
            viewport,
            scroll_offsets,
        )?;
        self.last_stats = snapshot.stats;
        Ok(snapshot)
    }

    pub(crate) fn entry(&self, id: NodeId) -> Result<&TreeEntry> {
        self.entries.get(&id).ok_or_else(|| RsswindError::Layout {
            message: format!("unknown node id {}", id.0),
        })
    }

    pub(crate) fn entry_mut(&mut self, id: NodeId) -> Result<&mut TreeEntry> {
        self.entries.get_mut(&id).ok_or_else(|| RsswindError::Layout {
            message: format!("unknown node id {}", id.0),
        })
    }
}
