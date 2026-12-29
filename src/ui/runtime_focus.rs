//! Focus/blur lifecycle, pointer-leave, keyboard scroll, and virtual scroll-to-index.

use crate::ir::{NodeId, Rect};

use super::events::EventResult;
use super::node::{KeyCode, KeyEvent, NodeKind};
use super::query::{find_node, find_node_mut, find_scrollable_ancestor};
use super::runtime::AppState;
use super::runtime_style::clamp_boundary;
use super::virtual_rows::ScrollAlign;

const KEY_SCROLL_STEP: f32 = 40.0;

impl AppState {
    /// Transitions focus from `prev` to `self.focused`, firing `on_blur`, `on_change` (if an
    /// input was edited since focus), and `on_focus`.
    pub(super) fn notify_focus_transition(&mut self, prev: Option<NodeId>, next: Option<NodeId>) {
        if prev == next {
            return;
        }
        if let Some(old_id) = prev {
            let (on_blur, on_change, val) =
                find_node(&self.root, old_id).map_or((None, None, None), |n| {
                    let changed_val = (n.kind == NodeKind::Input)
                        .then(|| {
                            self.input_focus_baseline
                                .get(&old_id)
                                .is_some_and(|base| base != &n.value)
                                .then(|| n.value.clone())
                        })
                        .flatten();
                    (n.on_blur.clone(), n.on_change.clone(), changed_val)
                });
            self.input_focus_baseline.remove(&old_id);
            if let Some(h) = self.input_history.get_mut(&old_id) {
                h.break_burst();
            }
            if let (Some(cb), Some(v)) = (on_change, val) {
                cb(&v);
            }
            if let Some(cb) = on_blur {
                cb(old_id);
            }
            self.last_caret_rect = None;
        }
        if let Some(new_id) = next {
            let (on_focus, baseline) = find_node(&self.root, new_id).map_or((None, None), |n| {
                let b = (n.kind == NodeKind::Input).then(|| n.value.clone());
                (n.on_focus.clone(), b)
            });
            if let Some(b) = baseline {
                self.input_focus_baseline.insert(new_id, b);
            }
            if let Some(cb) = on_focus {
                cb(new_id);
            }
        }
    }

    /// Clears hover, active, and transient drag states when the pointer exits the window surface.
    pub fn pointer_leave(&mut self) -> EventResult {
        let had_hover = self.hovered.take().is_some();
        let had_active = self.active.take().is_some();
        let had_sb_hover = self.interaction.hovered_scrollbar.take().is_some();
        let had_sb_drag = self.interaction.active_scrollbar_drag.take().is_some();
        let had_text_drag = self.interaction.active_text_drag.take().is_some();
        let had_resize_drag = self.interaction.active_resize_drag.take().is_some();
        let had_drag = self.interaction.active_drag.take().is_some_and(|d| d.started);
        let had_tip = self.interaction.tooltip.dismiss();
        if !had_hover
            && !had_active
            && !had_sb_hover
            && !had_sb_drag
            && !had_text_drag
            && !had_resize_drag
            && !had_drag
            && !had_tip
        {
            return self.event_result(false, None, None, None);
        }
        self.hover_key_prev.clear();
        self.hover_key_next.clear();
        self.cursor = crate::ir::CursorKind::Default;
        self.refresh_pseudo_states();
        self.invalidate_styles();
        self.dirty = true;
        self.event_result(true, None, None, None)
    }

    /// Clears transient pointer states (`active`, `hovered`, drags) when the OS window loses focus.
    pub fn clear_transient_pointer_state(&mut self) -> EventResult {
        let had_active = self.active.take().is_some();
        let had_hover = self.hovered.take().is_some();
        let had_sb_hover = self.interaction.hovered_scrollbar.take().is_some();
        let had_sb_drag = self.interaction.active_scrollbar_drag.take().is_some();
        let had_text_drag = self.interaction.active_text_drag.take().is_some();
        let had_resize_drag = self.interaction.active_resize_drag.take().is_some();
        let had_drag = self.interaction.active_drag.take().is_some_and(|d| d.started);
        let had_tip = self.interaction.tooltip.dismiss();
        let changed = had_active
            || had_hover
            || had_sb_hover
            || had_sb_drag
            || had_text_drag
            || had_resize_drag
            || had_drag
            || had_tip;
        if changed {
            self.hover_key_prev.clear();
            self.hover_key_next.clear();
            self.cursor = crate::ir::CursorKind::Default;
            self.refresh_pseudo_states();
            self.invalidate_styles();
            self.dirty = true;
        }
        self.event_result(changed, None, None, None)
    }

    /// Programmatically sets a text-input node's value (e.g. from AccessKit `SetValue`).
    pub fn set_node_value(&mut self, id: NodeId, value: &str) -> EventResult {
        if !self.is_enabled_input(id) {
            return self.event_result(false, None, None, None);
        }
        let (old_val, old_caret, on_input, on_change) = {
            let Some(node) = find_node_mut(&mut self.root, id) else {
                return self.event_result(false, None, None, None);
            };
            let ov = node.value.clone();
            let oc = clamp_boundary(&ov, node.caret);
            if ov == value {
                return self.event_result(false, None, None, None);
            }
            node.preedit = None;
            node.selection = None;
            node.preferred_col = None;
            value.clone_into(&mut node.value);
            node.caret = node.value.len();
            (ov, oc, node.on_input.clone(), node.on_change.clone())
        };
        self.record_input_undo(id, old_val, old_caret);
        if let Some(cb) = on_input {
            cb(value);
        }
        if let Some(cb) = on_change {
            cb(value);
        }
        self.dirty = true;
        self.event_result(true, None, None, None)
    }

    /// Scrolls a `VirtualRows` or `VirtualHeights` container so `index` is visible per `align`.
    pub fn scroll_to_virtual_index(
        &mut self,
        id: NodeId,
        index: usize,
        align: ScrollAlign,
    ) -> EventResult {
        let Some(node) = find_node(&self.root, id) else {
            return self.event_result(false, None, None, None);
        };
        let resolved_h = self
            .resolved
            .iter()
            .find(|n| n.id == id)
            .map(|n| n.bounds.height)
            .filter(|&h| h > 0.0);
        let cur = self.scroll_offset(id);
        let next_y = if let Some(heights) = node.virtual_heights.as_ref() {
            heights.scroll_offset_for_index(index, cur[1], resolved_h.unwrap_or(0.0), align)
        } else if let Some(spec) = node.virtual_rows {
            spec.scroll_offset_for_index(
                index,
                cur[1],
                resolved_h.unwrap_or(spec.viewport_height),
                align,
            )
        } else {
            return self.event_result(false, None, None, None);
        };
        if (next_y - cur[1]).abs() <= f32::EPSILON {
            return self.event_result(false, None, None, None);
        }
        let next = [cur[0], next_y];
        self.scroll_offsets.insert(id, next);
        if let Some(cb) = find_node(&self.root, id).and_then(|n| n.on_scroll.clone()) {
            cb(next);
        }
        self.dirty = true;
        self.event_result(true, None, Some((id, next)), None)
    }

    pub(super) fn handle_scroll_key(&mut self, ev: &KeyEvent) -> Option<EventResult> {
        let focused = self.focused?;
        let (target_id, content, viewport) = find_scrollable_ancestor(&self.resolved, focused)?;
        let page = (viewport[1] - 24.0).max(KEY_SCROLL_STEP);
        let delta = match ev.key {
            KeyCode::ArrowDown => [0.0, KEY_SCROLL_STEP],
            KeyCode::ArrowUp => [0.0, -KEY_SCROLL_STEP],
            KeyCode::ArrowRight => [KEY_SCROLL_STEP, 0.0],
            KeyCode::ArrowLeft => [-KEY_SCROLL_STEP, 0.0],
            KeyCode::PageDown => [0.0, page],
            KeyCode::PageUp => [0.0, -page],
            KeyCode::Home => [0.0, -content[1]],
            KeyCode::End => [0.0, content[1]],
            _ => return None,
        };
        Some(self.scroll_target_by(target_id, content, viewport, delta[0], delta[1]))
    }

    pub(super) fn record_input_undo(&mut self, id: NodeId, old_val: String, old_caret: usize) {
        self.input_history.entry(id).or_default().push_snapshot(old_val, old_caret);
    }

    pub(super) fn record_text_insert(
        &mut self,
        id: NodeId,
        old_val: String,
        old_caret: usize,
        inserted: &str,
    ) {
        self.input_history
            .entry(id)
            .or_default()
            .push_text_insert(old_val, old_caret, inserted);
    }

    pub(super) fn record_input_delete(&mut self, id: NodeId, old_val: String, old_caret: usize) {
        self.input_history.entry(id).or_default().push_delete(old_val, old_caret);
    }

    pub(super) fn break_input_burst(&mut self, id: NodeId) {
        if let Some(h) = self.input_history.get_mut(&id) {
            h.break_burst();
        }
    }

    pub(super) fn set_last_caret_rect(&mut self, rect: Option<Rect>) {
        self.last_caret_rect = rect;
    }
}
