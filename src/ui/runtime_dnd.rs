//! Internal pointer drag-and-drop and external OS file-drop dispatch on [`AppState`].

use std::path::PathBuf;

use crate::ir::NodeId;

use super::events::{EventResult, hit_test};
use super::hit_targets::is_disabled_in_path;
use super::interaction_state::InternalDrag;
use super::node::Node;
use super::query::find_node_path;
use super::runtime::AppState;

const DRAG_THRESHOLD_PX: f32 = 4.0;

impl AppState {
    /// Returns the currently hovered OS file paths during an external file drag.
    #[must_use]
    pub fn hovered_files(&self) -> &[PathBuf] {
        &self.interaction.hovered_files
    }

    /// Returns `(source_id, payload)` when an internal drag gesture has crossed the drag threshold.
    #[must_use]
    pub fn active_drag(&self) -> Option<(NodeId, &str)> {
        self.interaction
            .active_drag
            .as_ref()
            .filter(|d| d.started)
            .map(|d| (d.source_id, d.payload.as_str()))
    }

    /// Returns the active internal drop target node currently under the pointer, if any.
    #[must_use]
    pub fn active_drop_target(&self) -> Option<NodeId> {
        self.interaction
            .active_drag
            .as_ref()
            .filter(|d| d.started)
            .and_then(|d| d.over_target)
    }

    /// Records a hovered external OS file path and notifies the matching `on_file_hover` handler.
    pub fn file_hovered(&mut self, path: PathBuf) -> EventResult {
        if !self.interaction.hovered_files.contains(&path) {
            self.interaction.hovered_files.push(path);
        }
        let [x, y] = self.interaction.last_pointer;
        let hit = hit_test(&self.resolved, &self.stacking, x, y);
        if let Some(cb) = find_file_handler(&self.root, hit, |n| n.on_file_hover.clone()) {
            cb(&self.interaction.hovered_files);
        }
        self.dirty = true;
        self.event_result(true, None, None, None)
    }

    /// Clears pending hovered OS files when the external drag leaves the window or cancels.
    pub fn file_hover_cancelled(&mut self) -> EventResult {
        let had = !self.interaction.hovered_files.is_empty();
        self.interaction.hovered_files.clear();
        if had {
            self.dirty = true;
        }
        self.event_result(had, None, None, None)
    }

    /// Delivers a dropped OS file path to the matching `on_file_drop` handler.
    pub fn file_dropped(&mut self, path: PathBuf) -> EventResult {
        self.interaction.hovered_files.clear();
        let [x, y] = self.interaction.last_pointer;
        let hit = hit_test(&self.resolved, &self.stacking, x, y);
        let files = [path];
        if let Some(cb) = find_file_handler(&self.root, hit, |n| n.on_file_drop.clone()) {
            cb(&files);
            self.dirty = true;
            return self.event_result(true, None, None, None);
        }
        self.event_result(false, None, None, None)
    }

    pub(super) fn begin_internal_drag(&mut self, hit: Option<NodeId>, x: f32, y: f32) {
        self.interaction.active_drag = None;
        let Some(id) = hit else {
            return;
        };
        if is_disabled_in_path(&self.root, id) {
            return;
        }
        let mut found = None;
        let _ = find_node_path(&self.root, id, &mut |n| {
            if found.is_none()
                && let Some(payload) = &n.draggable_payload
            {
                found = Some((n.node_id, payload.clone()));
            }
        });
        if let Some((source_id, payload)) = found {
            self.interaction.active_drag = Some(InternalDrag {
                source_id,
                payload,
                start_pos: [x, y],
                started: false,
                over_target: None,
            });
        }
    }

    pub(super) fn update_internal_drag(&mut self, hit: Option<NodeId>, x: f32, y: f32) -> bool {
        let Some(drag) = self.interaction.active_drag.as_mut() else {
            return false;
        };
        let dx = x - drag.start_pos[0];
        let dy = y - drag.start_pos[1];
        if !drag.started && dx.hypot(dy) >= DRAG_THRESHOLD_PX {
            drag.started = true;
        }
        if !drag.started {
            return false;
        }
        let next_target = hit.and_then(|id| {
            let mut found = None;
            let _ = find_node_path(&self.root, id, &mut |n| {
                if found.is_none() && n.on_drop.is_some() && !n.disabled {
                    found = Some(n.node_id);
                }
            });
            found
        });
        let changed = drag.over_target != next_target;
        drag.over_target = next_target;
        changed
    }

    pub(super) fn finish_internal_drag(&mut self, hit: Option<NodeId>) -> bool {
        let Some(drag) = self.interaction.active_drag.take() else {
            return false;
        };
        if !drag.started {
            return false;
        }
        let target = hit.and_then(|id| {
            let mut found = None;
            let _ = find_node_path(&self.root, id, &mut |n| {
                if found.is_none()
                    && !n.disabled
                    && let Some(cb) = &n.on_drop
                {
                    found = Some((n.node_id, cb.clone()));
                }
            });
            found
        });
        if let Some((_, cb)) = target {
            cb(drag.source_id, &drag.payload);
        }
        true
    }

    pub(super) fn trigger_click(&mut self, id: NodeId) {
        let (on_click, win_action) = super::query::find_node(&self.root, id)
            .map_or((None, None), |n| (n.on_click.clone(), n.window_action));
        if let Some(action) = win_action
            && action != super::node::WindowAction::DragWindow
        {
            self.window_actions.push(action);
        }
        if let Some(handler) = on_click {
            handler(id);
        }
    }

    pub(super) fn trigger_click_and_dblclick(&mut self, id: NodeId) {
        self.trigger_click(id);
        let is_dbl = self.interaction.click_streak.is_some_and(|(prev, when, n)| {
            prev == id && n == 2 && when.elapsed() <= super::runtime_events::DOUBLE_CLICK_WINDOW
        });
        if is_dbl
            && let Some(handler) =
                super::query::find_node(&self.root, id).and_then(|n| n.on_double_click.clone())
        {
            handler(id);
        }
    }
}

fn find_file_handler<T>(
    root: &Node,
    hit: Option<NodeId>,
    pick: impl Fn(&Node) -> Option<T>,
) -> Option<T> {
    if let Some(id) = hit {
        let mut found = None;
        let _ = find_node_path(root, id, &mut |n| {
            if found.is_none() && !n.disabled {
                found = pick(n);
            }
        });
        if found.is_some() {
            return found;
        }
    }
    (!root.disabled).then(|| pick(root)).flatten()
}
