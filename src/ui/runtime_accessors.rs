//! Read-only getter methods on [`AppState`].

use std::collections::HashMap;

use crate::css::{MediaEnv, Stylesheet};
use crate::ir::{CursorKind, Diagnostic, NodeId, ResolvedNode, StackingItem};
use crate::paint::DisplayList;

use super::events::PseudoState;
use super::node::Node;
use super::query::find_node;
use super::runtime::{AppState, FrameStats};

impl AppState {
    #[must_use]
    pub const fn root(&self) -> &Node {
        &self.root
    }
    #[must_use]
    pub const fn stylesheet(&self) -> &Stylesheet {
        &self.stylesheet
    }
    #[must_use]
    pub const fn media_env(&self) -> &MediaEnv {
        &self.media_env
    }
    #[must_use]
    pub fn resolved(&self) -> &[ResolvedNode] {
        &self.resolved
    }
    #[must_use]
    pub fn stacking(&self) -> &[StackingItem] {
        &self.stacking
    }
    #[must_use]
    pub const fn focused(&self) -> Option<NodeId> {
        self.focused
    }
    #[must_use]
    pub const fn hovered(&self) -> Option<NodeId> {
        self.hovered
    }
    #[must_use]
    pub const fn active(&self) -> Option<NodeId> {
        self.active
    }
    #[must_use]
    pub const fn cursor(&self) -> CursorKind {
        self.cursor
    }
    #[must_use]
    pub const fn is_dirty(&self) -> bool {
        self.dirty
    }
    pub const fn mark_dirty(&mut self) {
        self.dirty = true;
    }
    #[must_use]
    pub fn registered_fonts(&self) -> &[Vec<u8>] {
        &self.fonts
    }
    #[must_use]
    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }
    #[must_use]
    pub fn unexpanded_classes(&self) -> &[String] {
        &self.unexpanded_classes
    }
    #[must_use]
    pub const fn last_frame_stats(&self) -> FrameStats {
        self.last_frame_stats
    }
    #[must_use]
    pub const fn last_display_list(&self) -> Option<&DisplayList> {
        self.last_display_list.as_ref()
    }
    /// Returns the cached [`DisplayList`] if built for the exact `(width, height, dpi_scale)`
    /// and the runtime state has not been marked dirty since.
    #[must_use]
    pub fn last_display_list_for(
        &self,
        width: u32,
        height: u32,
        dpi_scale: f32,
    ) -> Option<&DisplayList> {
        if self.dirty {
            return None;
        }
        let scale = crate::layout::text::sanitize_dpi_scale(dpi_scale);
        let (lw, lh, ls) = self.last_render_size?;
        if lw == width && lh == height && (ls - scale).abs() <= 1e-4 {
            self.last_display_list.as_ref()
        } else {
            None
        }
    }
    #[must_use]
    pub const fn last_render_size(&self) -> Option<(u32, u32, f32)> {
        self.last_render_size
    }
    #[must_use]
    pub fn scroll_offsets(&self) -> &HashMap<NodeId, [f32; 2]> {
        &self.scroll_offsets
    }
    #[must_use]
    pub fn pseudo_state(&self, id: NodeId) -> PseudoState {
        self.pseudo_states.get(&id).copied().unwrap_or_default()
    }
    #[must_use]
    pub fn scroll_offset(&self, id: NodeId) -> [f32; 2] {
        self.scroll_offsets.get(&id).copied().unwrap_or([0.0, 0.0])
    }
    #[must_use]
    pub fn node_value(&self, id: NodeId) -> Option<&str> {
        find_node(&self.root, id).map(|n| n.value.as_str())
    }
    #[must_use]
    pub fn focused_is_input(&self) -> bool {
        self.focused_is_enabled_input()
    }
}
