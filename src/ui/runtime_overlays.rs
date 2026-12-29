//! `AppState` integration for context menus, tooltips, toasts, OS prefs, and virtual data grids.

use std::time::{Duration, Instant};

use crate::ir::NodeId;

use super::context_menu::{ContextMenuItem, ContextMenuState};
use super::data_grid::DataGridState;
use super::overlays::{ToastKind, ToastQueue, TooltipState};
use super::query::{find_node, find_node_path};
use super::runtime::AppState;

impl AppState {
    /// Opens a context menu overlay anchored at `(x, y)` inside the current viewport.
    pub fn open_context_menu(&mut self, x: f32, y: f32, items: Vec<ContextMenuItem>) {
        let viewport = [self.media_env.viewport_width, self.media_env.viewport_height];
        self.interaction.context_menu.open_at([x, y], viewport, items);
        let _ = self.interaction.tooltip.dismiss();
        self.dirty = true;
    }

    /// Closes any open context menu overlay.
    pub fn close_context_menu(&mut self) -> bool {
        let closed = self.interaction.context_menu.close();
        if closed {
            self.dirty = true;
        }
        closed
    }

    #[must_use]
    pub const fn context_menu(&self) -> &ContextMenuState {
        &self.interaction.context_menu
    }

    pub const fn context_menu_mut(&mut self) -> &mut ContextMenuState {
        &mut self.interaction.context_menu
    }

    #[must_use]
    pub const fn tooltip(&self) -> &TooltipState {
        &self.interaction.tooltip
    }

    /// Advances delayed tooltip reveal and toast TTL expiry at `now`.
    pub fn tick_overlays(&mut self, now: Instant) -> bool {
        let changed = self.interaction.tooltip.tick(now) | self.interaction.toasts.tick(now);
        if changed {
            self.dirty = true;
        }
        changed
    }

    /// Returns the earliest pending overlay timer deadline (`WaitUntil` wakeup for 0% idle CPU).
    #[must_use]
    pub fn next_overlay_deadline(&self) -> Option<Instant> {
        match (self.interaction.tooltip.next_deadline(), self.interaction.toasts.next_deadline()) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (Some(a), None) | (None, Some(a)) => Some(a),
            (None, None) => None,
        }
    }

    /// Pushes a toast notification with optional auto-dismiss TTL.
    pub fn push_toast(
        &mut self,
        title: impl Into<String>,
        message: Option<String>,
        kind: ToastKind,
        ttl: Option<Duration>,
    ) -> u64 {
        let id = self.interaction.toasts.push(title, message, kind, ttl, Instant::now());
        self.dirty = true;
        id
    }

    /// Manually dismisses a toast by ID.
    pub fn dismiss_toast(&mut self, id: u64) -> bool {
        let removed = self.interaction.toasts.dismiss(id);
        if removed {
            self.dirty = true;
        }
        removed
    }

    #[must_use]
    pub const fn toasts(&self) -> &ToastQueue {
        &self.interaction.toasts
    }

    /// Returns the active polite live-region announcement text for AccessKit.
    #[must_use]
    pub fn toast_live_announcement(&self) -> Option<&str> {
        self.interaction.toasts.latest_announcement()
    }

    /// Updates `prefers-color-scheme: dark` and invalidates styles when changed.
    pub fn set_prefers_dark(&mut self, dark: bool) {
        if self.media_env.prefers_dark != dark {
            self.media_env.prefers_dark = dark;
            self.invalidate_styles();
            self.dirty = true;
        }
    }

    /// Updates `prefers-reduced-motion` and invalidates styles when changed.
    pub fn set_prefers_reduced_motion(&mut self, reduced: bool) {
        if self.media_env.prefers_reduced_motion != reduced {
            self.media_env.prefers_reduced_motion = reduced;
            self.invalidate_styles();
            self.dirty = true;
        }
    }

    /// Records OS high-contrast (`forced-colors`) preference state.
    pub fn set_forced_colors(&mut self, forced: bool) {
        if self.interaction.forced_colors != forced {
            self.interaction.forced_colors = forced;
            self.invalidate_styles();
            self.dirty = true;
        }
    }

    #[must_use]
    pub const fn forced_colors(&self) -> bool {
        self.interaction.forced_colors
    }

    /// Scrolls `container_id` to keep `grid`'s active row visible in the virtualized viewport.
    pub fn sync_grid_scroll(&mut self, container_id: NodeId, grid: &DataGridState) -> Option<f32> {
        let node = find_node(&self.root, container_id)?;
        let current = self.scroll_offset(container_id)[1];
        let vh = self
            .resolved
            .iter()
            .find(|r| r.id == container_id)
            .map(|r| r.bounds.height)
            .filter(|&h| h > 0.0)
            .or_else(|| node.virtual_rows.map(|v| v.viewport_height))
            .unwrap_or(self.media_env.viewport_height);
        let next = if let Some(heights) = node.virtual_heights.as_ref() {
            grid.scroll_offset_for_active_heights(heights, current, vh)
        } else {
            let rows = node.virtual_rows?;
            grid.scroll_offset_for_active(rows, current, vh)
        };
        if (next - current).abs() > f32::EPSILON {
            let sx = self.scroll_offset(container_id)[0];
            self.scroll_offsets.insert(container_id, [sx, next]);
            self.dirty = true;
        }
        Some(next)
    }

    pub(super) fn update_tooltip_hover(&mut self, hit: Option<NodeId>, x: f32, y: f32) -> bool {
        let tip = hit.and_then(|id| {
            let mut found = None;
            let _ = find_node_path(&self.root, id, &mut |n| {
                if found.is_none()
                    && let Some(t) = n.tooltip.as_deref()
                {
                    found = Some((n.node_id, t.to_owned()));
                }
            });
            found
        });
        let (target, text) = match tip {
            Some((id, t)) => (Some(id), Some(t)),
            None => (None, None),
        };
        self.interaction
            .tooltip
            .on_hover(target, text.as_deref(), [x, y], Instant::now())
    }

    pub(super) fn cancel_overlays_on_escape(&mut self) -> bool {
        let c1 = self.interaction.active_drag.take().is_some_and(|d| d.started);
        let c2 = self.interaction.tooltip.dismiss();
        c1 || c2
    }
}
