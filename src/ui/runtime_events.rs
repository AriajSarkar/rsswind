//! Pointer, wheel, focus, click, double-click, right-click, and scroll dispatch for [`AppState`].

use std::time::{Duration, Instant};

use crate::ir::{CursorKind, NodeId};

use super::events::{EventResult, clamp_scroll, cycle_focus, hit_test};
use super::hit_targets::{
    dispatch_input_key_event, fill_hover_sensitive_key, find_click_target, find_focus_target,
    find_right_click_target, is_disabled_in_path, should_drag_window,
};
use super::node::{KeyCode, KeyEvent, WindowAction};
use super::query::{
    find_node, find_node_path, find_scrollable_ancestor, find_scrollable_node, tab_order,
};
use super::runtime::AppState;

const DOUBLE_CLICK_WINDOW: Duration = Duration::from_millis(500);

impl AppState {
    pub fn pointer_move(&mut self, x: f32, y: f32) -> EventResult {
        let hit = hit_test(&self.resolved, &self.stacking, x, y);
        let cursor = hit.and_then(|id| self.resolved.iter().find(|n| n.id == id)).map_or(
            CursorKind::Default,
            |n| {
                if is_disabled_in_path(&self.root, n.id) {
                    CursorKind::NotAllowed
                } else {
                    n.style.cursor
                }
            },
        );
        let hover_changed = self.hovered != hit;
        let cursor_changed = self.cursor != cursor;
        if !hover_changed && !cursor_changed {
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
        let needs_redraw =
            cursor_changed || has_raw_interactive || self.hover_key_prev != self.hover_key_next;
        self.refresh_pseudo_states();
        if needs_redraw {
            self.invalidate_styles();
            self.dirty = true;
        }
        self.event_result(needs_redraw, None, None, None)
    }

    pub fn pointer_down(&mut self, x: f32, y: f32) -> EventResult {
        let hit = hit_test(&self.resolved, &self.stacking, x, y);
        let prev = (self.active, self.focused, self.focus_visible);
        self.active = hit.filter(|id| !is_disabled_in_path(&self.root, *id)).and_then(|id| {
            find_click_target(&self.root, id, &mut self.path_id_scratch).or(Some(id))
        });
        self.focused = hit.and_then(|id| find_focus_target(&self.root, id));
        self.focus_visible = false;
        if hit.is_some_and(|id| should_drag_window(&self.root, id)) {
            self.window_actions.push(WindowAction::DragWindow);
        }
        let focus_changed = (self.focused != prev.1).then_some(self.focused).flatten();
        let changed = prev != (self.active, self.focused, self.focus_visible);
        if changed {
            self.refresh_pseudo_states();
            self.invalidate_styles();
            self.dirty = true;
        }
        self.event_result(changed, None, None, focus_changed)
    }

    pub fn pointer_up(&mut self, x: f32, y: f32) -> EventResult {
        let hit = hit_test(&self.resolved, &self.stacking, x, y);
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
        let changed = pressed.is_some();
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
        let hit = hit_test(&self.resolved, &self.stacking, x, y);
        let Some((target_id, content, viewport)) =
            hit.and_then(|id| find_scrollable_ancestor(&self.resolved, id))
        else {
            return self.event_result(false, None, None, None);
        };
        self.apply_scroll(target_id, content, viewport, dx, dy)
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
        let order = tab_order(&self.root);
        let next = cycle_focus(&order, self.focused, reverse);
        let changed = next != self.focused || (next.is_some() && !self.focus_visible);
        self.focused = next;
        self.focus_visible = next.is_some();
        if changed {
            self.refresh_pseudo_states();
            self.invalidate_styles();
            self.dirty = true;
        }
        self.event_result(changed, None, None, changed.then_some(next).flatten())
    }

    pub fn key_activate(&mut self) -> EventResult {
        let Some(id) = self.focused.filter(|id| !is_disabled_in_path(&self.root, *id)) else {
            return self.event_result(false, None, None, None);
        };
        self.activate_node(id)
    }

    pub fn set_focus(&mut self, id: Option<NodeId>, visible: bool) {
        self.focused = id.filter(|target| find_node(&self.root, *target).is_some());
        self.focus_visible = self.focused.is_some() && visible;
        self.refresh_pseudo_states();
        self.invalidate_styles();
        self.dirty = true;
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

    fn trigger_click(&mut self, id: NodeId) {
        let (on_click, win_action) = find_node(&self.root, id)
            .map_or((None, None), |n| (n.on_click.clone(), n.window_action));
        if let Some(action) = win_action
            && action != WindowAction::DragWindow
        {
            self.window_actions.push(action);
        }
        if let Some(handler) = on_click {
            handler(id);
        }
    }

    fn trigger_click_and_dblclick(&mut self, id: NodeId) {
        self.trigger_click(id);
        let now = Instant::now();
        let is_dbl = self.last_click.is_some_and(|(prev, when)| {
            prev == id && now.duration_since(when) <= DOUBLE_CLICK_WINDOW
        });
        if is_dbl {
            self.last_click = None;
            if let Some(handler) = find_node(&self.root, id).and_then(|n| n.on_double_click.clone())
            {
                handler(id);
            }
        } else {
            self.last_click = Some((id, now));
        }
    }

    /// Dispatches a key press: focused-node bubbling `on_key`, global `on_key`, then builtins.
    pub fn handle_key_event(&mut self, ev: &KeyEvent) -> EventResult {
        if let Some(focused_id) = self.focused {
            let mut handlers = Vec::new();
            let _ = find_node_path(&self.root, focused_id, &mut |n| {
                if let Some(h) = n.on_key.clone() {
                    handlers.push(h);
                }
            });
            for handler in handlers {
                if handler(ev) {
                    self.dirty = true;
                    return self.event_result(true, None, None, None);
                }
            }
        }
        if let Some(global) = self.global_on_key.clone()
            && global(ev)
        {
            self.dirty = true;
            return self.event_result(true, None, None, None);
        }
        if ev.key == KeyCode::Tab {
            return self.key_tab(ev.shift);
        }
        if ev.key == KeyCode::Escape {
            return self.key_escape();
        }
        if self.focused_is_input() {
            return dispatch_input_key_event(self, ev);
        }
        if matches!(ev.key, KeyCode::Enter | KeyCode::Space) {
            return self.key_activate();
        }
        self.event_result(false, None, None, None)
    }
}
