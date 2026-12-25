//! Incremental `LayoutTree` reconciliation and node-mutation methods.

use std::collections::HashSet;
use std::sync::Arc;

use crate::error::Result;
use crate::ir::{ComputedStyle, NodeId, Rect, RgbaImage};
use crate::layout::style_convert::{sanitize_zoom, to_taffy_style};
use crate::layout::tree::LayoutTree;
use crate::layout::tree_edges::{mark_ancestors_dirty, parent_zoom_of, propagate_zoom};
use crate::layout::tree_reconcile::{retain_live_nodes, upsert_container_entry, upsert_leaf_entry};
use crate::layout::tree_types::map_taffy_error;

impl LayoutTree {
    /// Returns `true` if `id` already exists in the layout tree.
    #[must_use]
    pub fn has_node(&self, id: NodeId) -> bool {
        self.entries.contains_key(&id)
    }

    /// Inserts or incrementally updates a leaf node, dirtying `taffy` only when style, text, or
    /// image pointer actually changed.
    ///
    /// # Errors
    ///
    /// Returns [`crate::RsswindError::Layout`] if `taffy` rejects the update.
    pub fn upsert_leaf(
        &mut self,
        id: NodeId,
        style: ComputedStyle,
        text: Option<String>,
        image: Option<Arc<RgbaImage>>,
    ) -> Result<bool> {
        upsert_leaf_entry(
            &mut self.taffy,
            &mut self.entries,
            &mut self.order,
            id,
            style,
            text,
            image,
        )
    }

    /// Inserts or incrementally updates a container node, dirtying `taffy` only when style or
    /// child ordering changed.
    ///
    /// # Errors
    ///
    /// Returns [`crate::RsswindError::Layout`] if any child ID is unknown or `taffy` fails.
    pub fn upsert_container(
        &mut self,
        id: NodeId,
        style: ComputedStyle,
        children: &[NodeId],
    ) -> Result<bool> {
        upsert_container_entry(
            &mut self.taffy,
            &mut self.entries,
            &mut self.order,
            id,
            style,
            children,
        )
    }

    /// Removes all nodes not present in `keep`, preserving cached `taffy` layouts for survivors.
    pub fn retain_nodes(&mut self, keep: &HashSet<NodeId>) {
        retain_live_nodes(
            &mut self.taffy,
            &mut self.entries,
            &mut self.order,
            &mut self.root,
            &mut self.scroll_offsets,
            keep,
        );
    }

    /// Updates a node's style and dirties only its ancestor chain.
    ///
    /// # Errors
    ///
    /// Returns [`crate::RsswindError::Layout`] if `id` is unknown or `taffy` fails.
    pub fn set_style(&mut self, id: NodeId, style: ComputedStyle) -> Result<()> {
        let parent_zoom = parent_zoom_of(&self.entries, id);
        let (taffy_id, new_zoom) = {
            let entry = self.entry_mut(id)?;
            entry.style = style;
            entry.effective_zoom = parent_zoom * sanitize_zoom(entry.style.zoom);
            entry.dirty = true;
            (entry.taffy_id, entry.effective_zoom)
        };
        let taffy_style = to_taffy_style(&self.entry(id)?.style, new_zoom);
        self.taffy
            .set_style(taffy_id, taffy_style)
            .map_err(|err| map_taffy_error(&err))?;
        propagate_zoom(&mut self.taffy, &mut self.entries, id, parent_zoom);
        mark_ancestors_dirty(&mut self.entries, id);
        Ok(())
    }

    /// Updates a leaf node's text and dirties only that leaf and its ancestors.
    ///
    /// # Errors
    ///
    /// Returns [`crate::RsswindError::Layout`] if `id` is unknown or `taffy` fails.
    pub fn set_text(&mut self, id: NodeId, text: Option<String>) -> Result<()> {
        self.entry_mut(id)?.text = text;
        self.mark_dirty(id)
    }

    /// Marks `id` and its ancestors dirty for the next incremental layout pass.
    ///
    /// # Errors
    ///
    /// Returns [`crate::RsswindError::Layout`] if `id` is unknown or `taffy` fails.
    pub fn mark_dirty(&mut self, id: NodeId) -> Result<()> {
        let taffy_id = {
            let entry = self.entry_mut(id)?;
            entry.dirty = true;
            entry.taffy_id
        };
        self.taffy.mark_dirty(taffy_id).map_err(|err| map_taffy_error(&err))?;
        mark_ancestors_dirty(&mut self.entries, id);
        Ok(())
    }

    /// Computes logical input caret and selection rectangles using the underlying [`crate::layout::text::TextMeasurer`].
    pub fn measure_input_caret_and_selection(
        &mut self,
        text: &str,
        style: &crate::ir::TextStyle,
        content_bounds: Rect,
        caret_byte: usize,
        selection: Option<(usize, usize)>,
    ) -> (Option<Rect>, Vec<Rect>) {
        self.text_measurer.measure_input_caret_and_selection(
            text,
            style,
            content_bounds,
            caret_byte,
            selection,
        )
    }

    /// Replaces a leaf node's RGBA8 image reference.
    ///
    /// # Errors
    ///
    /// Returns [`crate::RsswindError::Layout`] if `id` is unknown.
    pub fn set_image(&mut self, id: NodeId, image: Option<Arc<RgbaImage>>) -> Result<()> {
        self.entry_mut(id)?.image = image;
        Ok(())
    }
}
