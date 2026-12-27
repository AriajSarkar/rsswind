//! Interactive overlay scrollbars, overscroll chaining, smooth scrolling, and scroll snap.

use super::scrollbar_snap::{
    corner_reserves, is_node_scrollable, snap_scroll_target, thumb_grab_offset,
};

use crate::ir::{NodeId, OverscrollBehavior, ResolvedNode, ScrollBehavior, ScrollSnapType};
use crate::paint::{ScrollbarAxis, ScrollbarHit, hit_test_scrollbar, scroll_for_thumb_drag};

use super::events::{EventResult, clamp_scroll, hit_test};
use super::interaction_state::ScrollbarDrag;
use super::query::find_node;
use super::runtime::AppState;

impl AppState {
    /// Returns the currently hovered overlay scrollbar `(node_id, axis)`, if any.
    #[must_use]
    pub const fn hovered_scrollbar(&self) -> Option<(NodeId, ScrollbarAxis)> {
        self.interaction.hovered_scrollbar
    }

    /// Returns the active scrollbar thumb drag capture state, if any.
    #[must_use]
    pub const fn active_scrollbar_drag(&self) -> Option<ScrollbarDrag> {
        self.interaction.active_scrollbar_drag
    }

    /// Returns the actively dragged overlay scrollbar `(node_id, axis)`, if any.
    #[must_use]
    pub fn active_scrollbar(&self) -> Option<(NodeId, ScrollbarAxis)> {
        self.interaction.active_scrollbar_drag.map(|d| (d.node_id, d.axis))
    }

    pub(super) fn scrollbar_hit_at(
        &self,
        x: f32,
        y: f32,
    ) -> Option<(NodeId, ScrollbarAxis, ScrollbarHit)> {
        let mut cursor = hit_test(&self.resolved, &self.stacking, x, y);
        let mut steps = 0usize;
        while let Some(id) = cursor {
            if steps >= self.resolved.len() {
                break;
            }
            steps += 1;
            let rn = self.resolved.iter().find(|n| n.id == id)?;
            let is_scrollable = is_node_scrollable(rn);
            if is_scrollable
                && rn.bounds.contains(x, y)
                && rn.clip_rect.is_none_or(|c| c.contains(x, y))
            {
                let hovered_axis = self
                    .interaction
                    .hovered_scrollbar
                    .filter(|(nid, _)| *nid == id)
                    .map(|(_, a)| a);
                let active_axis = self
                    .interaction
                    .active_scrollbar_drag
                    .filter(|d| d.node_id == id)
                    .map(|d| d.axis);
                if let Some((axis, hit)) = hit_test_scrollbar(
                    rn.bounds,
                    rn.content_size,
                    self.scroll_offset(id),
                    rn.style.scrollbar,
                    [x, y],
                    hovered_axis,
                    active_axis,
                ) {
                    return Some((id, axis, hit));
                }
            }
            cursor = rn.parent;
        }
        None
    }

    pub(super) fn update_scrollbar_hover(&mut self, x: f32, y: f32) -> bool {
        let next = self.scrollbar_hit_at(x, y).map(|(id, axis, _)| (id, axis));
        if self.interaction.hovered_scrollbar == next {
            return false;
        }
        self.interaction.hovered_scrollbar = next;
        true
    }

    pub(super) fn try_scrollbar_pointer_down(&mut self, x: f32, y: f32) -> Option<EventResult> {
        let (node_id, axis, hit) = self.scrollbar_hit_at(x, y)?;
        let rn = self.resolved.iter().find(|n| n.id == node_id)?.clone();
        let cur = self.scroll_offset(node_id);
        let (reserve_v, reserve_h) = corner_reserves(&rn, axis, true);
        self.interaction.hovered_scrollbar = Some((node_id, axis));
        match hit {
            ScrollbarHit::Thumb => {
                let grab_offset_px = thumb_grab_offset(&rn, cur, axis, x, y, reserve_v, reserve_h)?;
                self.interaction.smooth_scroll_targets.remove(&node_id);
                self.interaction.active_scrollbar_drag = Some(ScrollbarDrag {
                    node_id,
                    axis,
                    grab_offset_px,
                });
                self.dirty = true;
                Some(self.event_result(true, None, None, None))
            }
            ScrollbarHit::TrackBefore | ScrollbarHit::TrackAfter => {
                let sign = if hit == ScrollbarHit::TrackBefore {
                    -1.0
                } else {
                    1.0
                };
                let (dx, dy) = match axis {
                    ScrollbarAxis::Vertical => (0.0, sign * (rn.bounds.height * 0.9).max(32.0)),
                    ScrollbarAxis::Horizontal => (sign * (rn.bounds.width * 0.9).max(32.0), 0.0),
                };
                Some(self.scroll_node_with_behavior(&rn, dx, dy, true))
            }
        }
    }

    pub(super) fn try_scrollbar_drag_move(&mut self, x: f32, y: f32) -> Option<EventResult> {
        let drag = self.interaction.active_scrollbar_drag?;
        let Some(rn) = self.resolved.iter().find(|n| n.id == drag.node_id).cloned() else {
            self.interaction.active_scrollbar_drag = None;
            return Some(self.event_result(true, None, None, None));
        };
        let (reserve_v, reserve_h) = corner_reserves(&rn, drag.axis, true);
        let (content_len, pointer_pos, reserve) = match drag.axis {
            ScrollbarAxis::Vertical => (rn.content_size[1], y, reserve_v),
            ScrollbarAxis::Horizontal => (rn.content_size[0], x, reserve_h),
        };
        let next_axis = scroll_for_thumb_drag(
            rn.bounds,
            content_len,
            rn.style.scrollbar,
            drag.axis,
            pointer_pos,
            drag.grab_offset_px,
            true,
            reserve,
        );
        let prev = self.scroll_offset(drag.node_id);
        let next = match drag.axis {
            ScrollbarAxis::Vertical => [prev[0], next_axis],
            ScrollbarAxis::Horizontal => [next_axis, prev[1]],
        };
        let clamped = clamp_scroll(next, rn.content_size, [rn.bounds.width, rn.bounds.height]);
        let changed = (clamped[0] - prev[0]).abs() > f32::EPSILON
            || (clamped[1] - prev[1]).abs() > f32::EPSILON;
        if changed {
            self.commit_scroll_offset(drag.node_id, clamped);
        }
        Some(self.event_result(changed, None, changed.then_some((drag.node_id, clamped)), None))
    }

    pub(super) fn release_scrollbar_drag(&mut self) -> bool {
        let Some(drag) = self.interaction.active_scrollbar_drag.take() else {
            return false;
        };
        if let Some(rn) = self.resolved.iter().find(|n| n.id == drag.node_id).cloned()
            && rn.style.scroll_snap_type != ScrollSnapType::None
        {
            let cur = self.scroll_offset(drag.node_id);
            let snapped = snap_scroll_target(&self.resolved, &rn, cur);
            if (snapped[0] - cur[0]).abs() > 0.25 || (snapped[1] - cur[1]).abs() > 0.25 {
                self.interaction.smooth_scroll_targets.insert(drag.node_id, snapped);
            }
        }
        self.dirty = true;
        true
    }

    pub(super) fn wheel_scroll_with_chaining(
        &mut self,
        x: f32,
        y: f32,
        dx: f32,
        dy: f32,
    ) -> EventResult {
        let mut cursor = hit_test(&self.resolved, &self.stacking, x, y);
        let (mut rem_x, mut rem_y) = (dx, dy);
        let mut any_changed = false;
        let mut last_scrolled = None;
        let mut steps = 0usize;
        while let Some(id) = cursor {
            if steps >= self.resolved.len() || (rem_x.abs() <= 0.01 && rem_y.abs() <= 0.01) {
                break;
            }
            steps += 1;
            let Some(rn) = self.resolved.iter().find(|n| n.id == id).cloned() else {
                break;
            };
            if let Some(scrolled) = self.try_wheel_scroll_textarea(&rn, &mut rem_y) {
                any_changed = true;
                last_scrolled = Some(scrolled);
            }
            if is_node_scrollable(&rn) {
                let base = self
                    .interaction
                    .smooth_scroll_targets
                    .get(&id)
                    .copied()
                    .unwrap_or_else(|| self.scroll_offset(id));
                let vp = [rn.bounds.width, rn.bounds.height];
                let clamped = clamp_scroll([base[0] + rem_x, base[1] + rem_y], rn.content_size, vp);
                let used = [clamped[0] - base[0], clamped[1] - base[1]];
                let res = self.scroll_node_with_behavior(&rn, used[0], used[1], false);
                if res.needs_redraw {
                    any_changed = true;
                    last_scrolled = res.scrolled;
                }
                rem_x -= used[0];
                rem_y -= used[1];
                if rn.style.overscroll_x != OverscrollBehavior::Auto {
                    rem_x = 0.0;
                }
                if rn.style.overscroll_y != OverscrollBehavior::Auto {
                    rem_y = 0.0;
                }
            }
            cursor = rn.parent;
        }
        self.event_result(any_changed, None, last_scrolled, None)
    }

    pub(super) fn scroll_node_with_behavior(
        &mut self,
        rn: &ResolvedNode,
        dx: f32,
        dy: f32,
        allow_smooth: bool,
    ) -> EventResult {
        let cur = self.scroll_offset(rn.id);
        let base = if allow_smooth || rn.style.scroll_behavior == ScrollBehavior::Smooth {
            self.interaction.smooth_scroll_targets.get(&rn.id).copied().unwrap_or(cur)
        } else {
            cur
        };
        let mut target = clamp_scroll(
            [base[0] + dx, base[1] + dy],
            rn.content_size,
            [rn.bounds.width, rn.bounds.height],
        );
        if rn.style.scroll_snap_type != ScrollSnapType::None {
            target = snap_scroll_target(&self.resolved, rn, target);
        }
        let delta_changed =
            (target[0] - cur[0]).abs() > f32::EPSILON || (target[1] - cur[1]).abs() > f32::EPSILON;
        if !delta_changed {
            return self.event_result(false, None, None, None);
        }
        if rn.style.scroll_behavior == ScrollBehavior::Smooth {
            self.interaction.smooth_scroll_targets.insert(rn.id, target);
            self.dirty = true;
            return self.event_result(true, None, Some((rn.id, cur)), None);
        }
        self.interaction.smooth_scroll_targets.remove(&rn.id);
        self.commit_scroll_offset(rn.id, target);
        self.event_result(true, None, Some((rn.id, target)), None)
    }

    pub(super) fn commit_scroll_offset(&mut self, id: NodeId, clamped: [f32; 2]) {
        self.scroll_offsets.insert(id, clamped);
        if let Some(cb) = find_node(&self.root, id).and_then(|n| n.on_scroll.clone()) {
            cb(clamped);
        }
        self.dirty = true;
    }

    pub(super) fn tick_smooth_scroll(&mut self, dt_ms: f32) -> bool {
        if self.interaction.smooth_scroll_targets.is_empty() {
            return false;
        }
        let elapsed_secs = (dt_ms / 1000.0).clamp(0.0, 0.25);
        let reduced = self.media_env.prefers_reduced_motion;
        let keys: Vec<NodeId> = self.interaction.smooth_scroll_targets.keys().copied().collect();
        let mut changed = false;
        for id in keys {
            let Some(&target) = self.interaction.smooth_scroll_targets.get(&id) else {
                continue;
            };
            let cur = self.scroll_offset(id);
            let (nx, done_x) =
                crate::anim::step_smooth_scroll(cur[0], target[0], elapsed_secs, reduced);
            let (ny, done_y) =
                crate::anim::step_smooth_scroll(cur[1], target[1], elapsed_secs, reduced);
            if done_x && done_y {
                self.interaction.smooth_scroll_targets.remove(&id);
                self.commit_scroll_offset(id, target);
            } else {
                self.commit_scroll_offset(id, [nx, ny]);
            }
            changed = true;
        }
        changed
    }
}
