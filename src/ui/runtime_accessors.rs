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
    /// Returns the expanded cached stylesheet (base + Tailwind rules) if built, else base.
    #[must_use]
    pub fn effective_stylesheet(&self) -> &Stylesheet {
        self.cached_sheet.as_ref().unwrap_or(&self.stylesheet)
    }
    /// Returns the most recently computed logical caret rectangle for the focused text input.
    #[must_use]
    pub const fn focused_input_caret_rect(&self) -> Option<crate::ir::Rect> {
        self.last_caret_rect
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
    /// Returns `(unique_entries, approx_bytes)` retained in the deduplicated `StyleCache`.
    #[must_use]
    pub fn style_cache_stats(&self) -> (usize, usize) {
        self.style_cache.stats()
    }
    /// Returns the number of entries retained in the bounded inline declaration cache.
    #[must_use]
    pub fn inline_cache_len(&self) -> usize {
        self.inline_decl_cache.len()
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
        self.focused.is_some_and(|id| self.is_selectable_input(id))
    }
    #[must_use]
    pub fn focused_has_selection(&self) -> bool {
        self.focused.is_some_and(|id| {
            find_node(&self.root, id).is_some_and(|n| {
                n.kind == super::node::NodeKind::Input && n.selection.is_some_and(|(a, b)| a != b)
            })
        })
    }
    /// Builds a full live [`crate::css::ElementState`] for `target` (for DevTools/inspector).
    #[must_use]
    pub fn element_state_for_node(&self, target: NodeId) -> Option<crate::css::ElementState> {
        let mut ancestors = Vec::new();
        let prev_siblings = Vec::new();
        find_elem_state_rec(
            &self.root,
            target,
            &self.pseudo_states,
            &mut ancestors,
            &prev_siblings,
            (0, 1, 0, 1),
            true,
        )
    }

    pub(super) const fn event_result(
        &self,
        needs_redraw: bool,
        clicked: Option<NodeId>,
        scrolled: Option<(NodeId, [f32; 2])>,
        focus_changed: Option<NodeId>,
    ) -> super::events::EventResult {
        super::events::EventResult {
            needs_redraw,
            clicked,
            scrolled,
            focus_changed,
            cursor: self.cursor,
        }
    }

    pub(super) fn refresh_pseudo_states(&mut self) {
        self.pseudo_states.clear();
        if let Some(id) = self.hovered
            && super::query::collect_node_path_ids(&self.root, id, &mut self.path_id_scratch)
        {
            for &nid in &self.path_id_scratch {
                self.pseudo_states.entry(nid).or_default().hovered = true;
            }
        }
        if let Some(id) = self.active
            && super::query::collect_node_path_ids(&self.root, id, &mut self.path_id_scratch)
        {
            for &nid in &self.path_id_scratch {
                self.pseudo_states.entry(nid).or_default().active = true;
            }
        }
        if let Some(id) = self.focused {
            {
                let entry = self.pseudo_states.entry(id).or_default();
                entry.focused = true;
                entry.focus_visible = self.focus_visible;
            }
            if super::query::collect_node_path_ids(&self.root, id, &mut self.path_id_scratch) {
                for &nid in &self.path_id_scratch {
                    self.pseudo_states.entry(nid).or_default().focus_within = true;
                }
            }
        }
        super::events::compute_group_peer_states(&self.root, &mut self.pseudo_states);
    }
}

fn find_elem_state_rec(
    node: &Node,
    target: NodeId,
    pseudos: &HashMap<NodeId, PseudoState>,
    ancestors: &mut Vec<crate::css::ElementState>,
    prev_siblings: &[crate::css::ElementState],
    pos: (usize, usize, usize, usize),
    is_root: bool,
) -> Option<crate::css::ElementState> {
    let pseudo = pseudos.get(&node.node_id).copied().unwrap_or_default();
    let mut summary = super::runtime_virtual::build_element_summary(node, pseudo, pos, is_root);
    if node.node_id == target {
        summary.ancestors.clone_from(ancestors);
        summary.prev_siblings = prev_siblings.to_vec();
        summary.descendants = super::runtime_virtual::build_descendants(node, pseudos);
        return Some(summary);
    }
    ancestors.push(summary);
    let len = node.children.len();
    let mut type_counts: HashMap<&str, usize> = HashMap::new();
    for c in &node.children {
        *type_counts.entry(super::query::effective_tag(c)).or_insert(0) += 1;
    }
    let mut type_seen: HashMap<&str, usize> = HashMap::new();
    let mut child_prev = Vec::new();
    let mut found = None;
    for (i, child) in node.children.iter().enumerate() {
        let tag = super::query::effective_tag(child);
        let t_idx = *type_seen.get(tag).unwrap_or(&0);
        let t_cnt = *type_counts.get(tag).unwrap_or(&1);
        type_seen.insert(tag, t_idx + 1);
        if let Some(res) = find_elem_state_rec(
            child,
            target,
            pseudos,
            ancestors,
            &child_prev,
            (i, len, t_idx, t_cnt),
            false,
        ) {
            found = Some(res);
            break;
        }
        let cp = pseudos.get(&child.node_id).copied().unwrap_or_default();
        child_prev.push(super::runtime_virtual::build_element_summary(
            child,
            cp,
            (i, len, t_idx, t_cnt),
            false,
        ));
    }
    ancestors.pop();
    found
}
