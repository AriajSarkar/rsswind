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
        let changed = upsert_leaf_entry(
            &mut self.taffy,
            &mut self.entries,
            &mut self.order,
            id,
            style,
            text,
            image,
        )?;
        if changed {
            self.structure_dirty = true;
            self.feature_counts_dirty = true;
        }
        Ok(changed)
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
        let changed = upsert_container_entry(
            &mut self.taffy,
            &mut self.entries,
            &mut self.order,
            id,
            style,
            children,
        )?;
        if changed {
            self.structure_dirty = true;
            self.feature_counts_dirty = true;
        }
        Ok(changed)
    }

    /// Removes all nodes not present in `keep`, preserving cached `taffy` layouts for survivors.
    pub fn retain_nodes(&mut self, keep: &HashSet<NodeId>) {
        let prev_len = self.entries.len();
        retain_live_nodes(
            &mut self.taffy,
            &mut self.entries,
            &mut self.order,
            &mut self.root,
            &mut self.scroll_offsets,
            keep,
        );
        if self.entries.len() != prev_len {
            self.structure_dirty = true;
            self.last_intrinsic_vals.retain(|id, _| keep.contains(id));
            self.feature_counts_dirty = true;
        }
    }

    /// Updates a node's style and dirties only its ancestor chain.
    ///
    /// # Errors
    ///
    /// Returns [`crate::RsswindError::Layout`] if `id` is unknown or `taffy` fails.
    pub fn set_style(&mut self, id: NodeId, style: ComputedStyle) -> Result<()> {
        let parent_zoom = parent_zoom_of(&self.entries, id);
        let (taffy_id, new_zoom, old_zoom, old_order, old_display, new_order, new_display) = {
            let entry = self.entry_mut(id)?;
            let oz = entry.effective_zoom;
            let oo = entry.style.order;
            let od = entry.style.display;
            entry.style = style;
            entry.effective_zoom = parent_zoom * sanitize_zoom(entry.style.zoom);
            entry.dirty = true;
            (
                entry.taffy_id,
                entry.effective_zoom,
                oz,
                oo,
                od,
                entry.style.order,
                entry.style.display,
            )
        };
        let taffy_style = to_taffy_style(&self.entry(id)?.style, new_zoom);
        self.taffy
            .set_style(taffy_id, taffy_style)
            .map_err(|err| map_taffy_error(&err))?;
        if old_order != new_order || old_display != new_display {
            crate::layout::tree_edges::sync_parent_child_order(&mut self.taffy, &self.entries, id)?;
        }
        if (old_zoom - new_zoom).abs() > f32::EPSILON {
            propagate_zoom(&mut self.taffy, &mut self.entries, id, parent_zoom);
        }
        mark_ancestors_dirty(&mut self.entries, id);
        self.structure_dirty = true;
        self.feature_counts_dirty = true;
        Ok(())
    }

    /// Updates a leaf node's text and dirties only that leaf and its ancestors.
    ///
    /// # Errors
    ///
    /// Returns [`crate::RsswindError::Layout`] if `id` is unknown or `taffy` fails.
    pub fn set_text(&mut self, id: NodeId, text: Option<String>) -> Result<()> {
        let changed = {
            let entry = self.entry_mut(id)?;
            let differs = entry.text != text;
            if differs {
                entry.text = text;
            }
            differs
        };
        if changed {
            self.mark_dirty(id)?;
        }
        Ok(())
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
        self.structure_dirty = true;
        Ok(())
    }

    /// Moves a UTF-8 byte cursor one visual grapheme cluster or word using `parley`.
    #[allow(clippy::too_many_arguments)]
    pub fn move_cursor_visual(
        &mut self,
        text: &str,
        style: &crate::ir::TextStyle,
        max_width: Option<f32>,
        byte_index: usize,
        forward: bool,
        by_word: bool,
    ) -> usize {
        self.text_measurer.move_cursor_visual(
            text,
            style,
            max_width,
            crate::layout::TextDirection::Auto,
            byte_index,
            forward,
            by_word,
        )
    }

    /// Maps a local logical point `(x, y)` inside `max_width` text to the nearest UTF-8 byte
    /// offset for click-to-place caret and drag selection.
    pub fn pixel_to_byte_offset(
        &mut self,
        text: &str,
        style: &crate::ir::TextStyle,
        max_width: Option<f32>,
        x: f32,
        y: f32,
    ) -> usize {
        self.text_measurer.pixel_to_byte_offset(text, style, max_width, x, y)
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

    /// Measures exact soft-wrapped logical height for `textarea` / `field-sizing: content`.
    pub fn measure_wrapped_height(
        &mut self,
        text: &str,
        style: &crate::ir::TextStyle,
        max_width: f32,
    ) -> f32 {
        self.text_measurer.measure_wrapped_height(text, style, max_width)
    }

    /// Replaces a leaf node's RGBA8 image reference and dirties layout only when changed.
    ///
    /// # Errors
    ///
    /// Returns [`crate::RsswindError::Layout`] if `id` is unknown.
    pub fn set_image(&mut self, id: NodeId, image: Option<Arc<RgbaImage>>) -> Result<()> {
        let changed = {
            let entry = self.entry_mut(id)?;
            let differs = match (&entry.image, &image) {
                (Some(a), Some(b)) => !Arc::ptr_eq(a, b),
                (None, None) => false,
                _ => true,
            };
            if differs {
                entry.image = image;
            }
            differs
        };
        if changed {
            self.mark_dirty(id)?;
        }
        Ok(())
    }
}
