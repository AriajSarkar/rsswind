//! Pointer, wheel, focus, click, double-click, right-click, and scroll dispatch for [`AppState`].

use crate::ir::{CursorKind, NodeId};

use super::events::{EventResult, clamp_scroll, cycle_focus, hit_test};
use super::hit_targets::{
    fill_hover_sensitive_key, find_click_target, find_focus_target, find_right_click_target,
    is_disabled_in_path, should_drag_window,
};
use super::node::WindowAction;
use super::query::{find_node, find_scrollable_node};
use super::runtime::AppState;

pub(super) const DOUBLE_CLICK_WINDOW: std::time::Duration = std::time::Duration::from_millis(500);

impl AppState {
    pub fn pointer_move(&mut self, x: f32, y: f32) -> EventResult {
        self.interaction.last_pointer = [x, y];
        if self.interaction.context_menu.handle_pointer_move(x, y) {
            self.dirty = true;
            return self.event_result(true, None, None, None);
        }
        if let Some(res) = self.try_resize_drag_move(x, y) {
            return res;
        }
        if let Some(res) = self.try_scrollbar_drag_move(x, y) {
            return res;
        }
        if let Some(res) = self.try_text_drag_move(x, y) {
            return res;
        }
        let sb_changed = self.update_scrollbar_hover(x, y);
        let hit = hit_test(&self.resolved, &self.stacking, x, y);
        let tip_changed = self.update_tooltip_hover(hit, x, y);
        let drag_changed = self.update_internal_drag(hit, x, y);
        let cursor = if self.interaction.hovered_scrollbar.is_some() {
            CursorKind::Default
        } else if let Some(rc) = self.resize_handle_cursor_at(x, y) {
            rc
        } else {
            hit.and_then(|id| self.resolved.iter().find(|n| n.id == id)).map_or(
                CursorKind::Default,
                |n| {
                    if is_disabled_in_path(&self.root, n.id) {
                        CursorKind::NotAllowed
                    } else {
                        n.style.cursor
                    }
                },
            )
        };
        let hover_changed = self.hovered != hit;
        let cursor_changed = self.cursor != cursor;
        if !hover_changed && !cursor_changed && !sb_changed && !tip_changed && !drag_changed {
            return self.event_result(false, None, None, None);
        }
        if let Some(prev_id) = self.hovered {
            fill_hover_sensitive_key(&self.root, prev_id, &mut self.hover_key_prev);
        } else {
            self.hover_key_prev.clear();
        }
        self.hovered = hit;
        self.cursor = cursor;
        if let Some(next_id) = self.hovered {
            fill_hover_sensitive_key(&self.root, next_id, &mut self.hover_key_next);
        } else {
            self.hover_key_next.clear();
        }
        let has_raw_interactive = self
            .cached_rule_index
            .as_ref()
            .is_some_and(crate::css::RuleIndex::has_interactive_rules);
        let needs_redraw = sb_changed
            || tip_changed
            || drag_changed
            || cursor_changed
            || has_raw_interactive
            || self.hover_key_prev != self.hover_key_next;
        self.refresh_pseudo_states();
        if needs_redraw {
            self.invalidate_styles();
            self.dirty = true;
        }
        self.event_result(needs_redraw, None, None, None)
    }

    pub fn pointer_down(&mut self, x: f32, y: f32) -> EventResult {
        self.pointer_down_with_mods(x, y, false)
    }

    pub fn pointer_down_with_mods(&mut self, x: f32, y: f32, shift: bool) -> EventResult {
        self.interaction.last_pointer = [x, y];
        let _ = self.interaction.tooltip.dismiss();
        if self.interaction.context_menu.handle_pointer_down(x, y) {
            self.dirty = true;
            return self.event_result(true, None, None, None);
        }
        if let Some(res) = self.try_resize_pointer_down(x, y) {
            return res;
        }
        if let Some(res) = self.try_scrollbar_pointer_down(x, y) {
            return res;
        }
        let hit = hit_test(&self.resolved, &self.stacking, x, y);
        self.begin_internal_drag(hit, x, y);
        let dismissed = self.dismiss_popovers_outside(hit);
        if let Some(id) = hit {
            self.record_click_streak(id);
        } else {
            self.interaction.click_streak = None;
        }
        let prev = (self.active, self.focused, self.focus_visible);
        self.active = hit.filter(|id| !is_disabled_in_path(&self.root, *id)).and_then(|id| {
            find_click_target(&self.root, id, &mut self.path_id_scratch).or(Some(id))
        });
        self.focused = hit.and_then(|id| find_focus_target(&self.root, id));
        self.focus_visible = false;
        if hit.is_some_and(|id| should_drag_window(&self.root, id)) {
            self.window_actions.push(WindowAction::DragWindow);
        }
        let text_changed = self.handle_text_pointer_down(hit, x, y, shift);
        let focus_changed = (self.focused != prev.1).then_some(self.focused).flatten();
        let changed =
            dismissed || text_changed || prev != (self.active, self.focused, self.focus_visible);
        if changed {
            self.refresh_pseudo_states();
            self.invalidate_styles();
            self.dirty = true;
        }
        self.notify_focus_transition(prev.1, self.focused);
        self.event_result(changed, None, None, focus_changed)
    }

    pub fn pointer_up(&mut self, x: f32, y: f32) -> EventResult {
        let ended_capture = self.release_resize_drag() | self.release_scrollbar_drag();
        let ended_text = self.release_text_drag();
        if ended_capture {
            self.active = None;
            self.refresh_pseudo_states();
            self.invalidate_styles();
            self.dirty = true;
            return self.event_result(true, None, None, None);
        }
        let hit = hit_test(&self.resolved, &self.stacking, x, y);
        if self.finish_internal_drag(hit) {
            self.active = None;
            self.refresh_pseudo_states();
            self.invalidate_styles();
            self.dirty = true;
            return self.event_result(true, None, None, None);
        }
        let pressed = self.active.take();
        let release_target =
            hit.and_then(|id| find_click_target(&self.root, id, &mut self.path_id_scratch));
        let pressed_target =
            pressed.and_then(|id| find_click_target(&self.root, id, &mut self.path_id_scratch));
        let clicked = match (pressed_target, release_target, pressed, hit) {
            (Some(a), Some(b), _, _) if a == b && !is_disabled_in_path(&self.root, a) => Some(a),
            (None, None, Some(a), Some(h)) if a == h && !is_disabled_in_path(&self.root, h) => {
                Some(h)
            }
            _ => None,
        };
        if let Some(id) = clicked {
            self.trigger_click_and_dblclick(id);
        }
        let changed = pressed.is_some() || ended_text;
        if changed {
            self.refresh_pseudo_states();
            self.invalidate_styles();
            self.dirty = true;
        }
        self.event_result(changed, clicked, None, None)
    }

    pub fn pointer_right_click(&mut self, x: f32, y: f32) -> EventResult {
        let Some(hit) = hit_test(&self.resolved, &self.stacking, x, y) else {
            return self.event_result(false, None, None, None);
        };
        if is_disabled_in_path(&self.root, hit) {
            return self.event_result(false, None, None, None);
        }
        let Some(id) = find_right_click_target(&self.root, hit) else {
            return self.event_result(false, None, None, None);
        };
        if let Some(handler) = find_node(&self.root, id).and_then(|n| n.on_right_click.clone()) {
            handler(id);
            self.dirty = true;
            return self.event_result(true, None, None, None);
        }
        self.event_result(false, None, None, None)
    }

    pub fn wheel_scroll(&mut self, x: f32, y: f32, dx: f32, dy: f32) -> EventResult {
        self.wheel_scroll_with_chaining(x, y, dx, dy)
    }

    /// Scrolls the specified node (or its nearest scrollable ancestor) by `(dx, dy)`.
    pub fn scroll_node_by(&mut self, id: NodeId, dx: f32, dy: f32) -> EventResult {
        let Some((target_id, content, viewport)) = find_scrollable_node(&self.resolved, id) else {
            return self.event_result(false, None, None, None);
        };
        self.apply_scroll(target_id, content, viewport, dx, dy)
    }

    /// Activates a specific enabled node directly (e.g. from an AccessKit `Click` action).
    pub fn activate_node(&mut self, id: NodeId) -> EventResult {
        if find_node(&self.root, id).is_none() || is_disabled_in_path(&self.root, id) {
            return self.event_result(false, None, None, None);
        }
        self.trigger_click(id);
        self.dirty = true;
        self.event_result(true, Some(id), None, None)
    }

    pub fn key_tab(&mut self, reverse: bool) -> EventResult {
        let order = super::runtime_popover::tab_order_with_modal(&self.root);
        let prev = self.focused;
        let next = cycle_focus(&order, prev, reverse);
        let changed = next != prev || (next.is_some() && !self.focus_visible);
        self.focused = next;
        self.focus_visible = next.is_some();
        if changed {
            self.refresh_pseudo_states();
            self.invalidate_styles();
            self.dirty = true;
        }
        self.notify_focus_transition(prev, next);
        self.event_result(changed, None, None, changed.then_some(next).flatten())
    }

    pub fn key_activate(&mut self) -> EventResult {
        let Some(id) = self.focused.filter(|id| !is_disabled_in_path(&self.root, *id)) else {
            return self.event_result(false, None, None, None);
        };
        self.activate_node(id)
    }

    pub fn set_focus(&mut self, id: Option<NodeId>, visible: bool) {
        let prev = self.focused;
        self.focused = id.filter(|target| {
            find_node(&self.root, *target).is_some() && !is_disabled_in_path(&self.root, *target)
        });
        self.focus_visible = self.focused.is_some() && visible;
        self.refresh_pseudo_states();
        self.invalidate_styles();
        self.dirty = true;
        self.notify_focus_transition(prev, self.focused);
    }

    pub(super) fn scroll_target_by(
        &mut self,
        target_id: NodeId,
        content: [f32; 2],
        viewport: [f32; 2],
        dx: f32,
        dy: f32,
    ) -> EventResult {
        self.apply_scroll(target_id, content, viewport, dx, dy)
    }

    fn apply_scroll(
        &mut self,
        target_id: NodeId,
        content: [f32; 2],
        viewport: [f32; 2],
        dx: f32,
        dy: f32,
    ) -> EventResult {
        let prev = self.scroll_offset(target_id);
        let clamped = clamp_scroll([prev[0] + dx, prev[1] + dy], content, viewport);
        let changed = (clamped[0] - prev[0]).abs() > f32::EPSILON
            || (clamped[1] - prev[1]).abs() > f32::EPSILON;
        if changed {
            self.scroll_offsets.insert(target_id, clamped);
            if let Some(cb) = find_node(&self.root, target_id).and_then(|n| n.on_scroll.clone()) {
                cb(clamped);
            }
            self.dirty = true;
        }
        self.event_result(changed, None, changed.then_some((target_id, clamped)), None)
    }
}
