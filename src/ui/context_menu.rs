//! Interactive context menu overlay state with viewport clamping and keyboard navigation.

use std::fmt;
use std::sync::Arc;

use crate::ir::{NodeId, Rect};

use super::node::Node;
use super::node_builders::{button, div, text};
use super::node_types::{ClickHandler, KeyCode, KeyEvent, Role};

const DEFAULT_MENU_WIDTH: f32 = 200.0;
const DEFAULT_MENU_ITEM_HEIGHT: f32 = 28.0;
const DEFAULT_MENU_PADDING: f32 = 4.0;

/// Single item inside a declarative [`ContextMenuState`] overlay.
#[derive(Clone)]
pub struct ContextMenuItem {
    pub id: NodeId,
    pub label: String,
    pub shortcut: Option<String>,
    pub disabled: bool,
    pub separator_before: bool,
    pub on_select: Option<ClickHandler>,
}

impl fmt::Debug for ContextMenuItem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ContextMenuItem")
            .field("id", &self.id)
            .field("label", &self.label)
            .field("shortcut", &self.shortcut)
            .field("disabled", &self.disabled)
            .field("separator_before", &self.separator_before)
            .finish_non_exhaustive()
    }
}

impl ContextMenuItem {
    /// Creates an enabled context menu item.
    #[must_use]
    pub fn new(id: NodeId, label: impl Into<String>) -> Self {
        Self {
            id,
            label: label.into(),
            shortcut: None,
            disabled: false,
            separator_before: false,
            on_select: None,
        }
    }

    #[must_use]
    pub fn shortcut(mut self, shortcut: impl Into<String>) -> Self {
        self.shortcut = Some(shortcut.into());
        self
    }

    #[must_use]
    pub const fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    #[must_use]
    pub const fn separator_before(mut self, sep: bool) -> Self {
        self.separator_before = sep;
        self
    }

    #[must_use]
    pub fn on_select<F: Fn(NodeId) + Send + Sync + 'static>(mut self, f: F) -> Self {
        self.on_select = Some(Arc::new(f));
        self
    }
}

/// Interactive context menu overlay state with viewport clamping and keyboard navigation.
#[derive(Debug, Clone)]
pub struct ContextMenuState {
    pub anchor: [f32; 2],
    pub viewport: [f32; 2],
    pub items: Vec<ContextMenuItem>,
    pub active_index: Option<usize>,
    pub open: bool,
    pub width: f32,
    pub item_height: f32,
}

impl Default for ContextMenuState {
    fn default() -> Self {
        Self {
            anchor: [0.0, 0.0],
            viewport: [1280.0, 720.0],
            items: Vec::new(),
            active_index: None,
            open: false,
            width: DEFAULT_MENU_WIDTH,
            item_height: DEFAULT_MENU_ITEM_HEIGHT,
        }
    }
}

impl ContextMenuState {
    /// Opens the context menu at `anchor` clamped within `viewport`.
    pub fn open_at(&mut self, anchor: [f32; 2], viewport: [f32; 2], items: Vec<ContextMenuItem>) {
        self.anchor = anchor;
        self.viewport = [viewport[0].max(1.0), viewport[1].max(1.0)];
        self.active_index = items.iter().position(|item| !item.disabled);
        self.items = items;
        self.open = !self.items.is_empty();
    }

    /// Closes the context menu and clears its items.
    pub fn close(&mut self) -> bool {
        let was_open = self.open;
        self.open = false;
        self.active_index = None;
        self.items.clear();
        was_open
    }

    /// Computes the menu rectangle clamped/flipped so it remains inside `viewport`.
    #[must_use]
    #[allow(clippy::cast_precision_loss)]
    pub fn bounds(&self) -> Rect {
        let h = (self.items.len() as f32).mul_add(self.item_height, DEFAULT_MENU_PADDING * 2.0);
        let w = self.width.max(40.0);
        let mut x = self.anchor[0];
        let mut y = self.anchor[1];
        if x + w > self.viewport[0] {
            x = (x - w).max(0.0).min((self.viewport[0] - w).max(0.0));
        }
        if y + h > self.viewport[1] {
            y = (y - h).max(0.0).min((self.viewport[1] - h).max(0.0));
        }
        Rect {
            x: x.max(0.0),
            y: y.max(0.0),
            width: w.min(self.viewport[0]),
            height: h.min(self.viewport[1]),
        }
    }

    /// Moves the active menu selection forward or backward, skipping disabled items.
    pub fn move_selection(&mut self, delta: isize) -> bool {
        if !self.open || self.items.is_empty() || delta == 0 {
            return false;
        }
        let len = self.items.len();
        let start = self.active_index.unwrap_or(if delta > 0 {
            len - 1
        } else {
            0
        });
        for step in 1..=len {
            let idx = if delta > 0 {
                (start + step) % len
            } else {
                (start + len - (step % len)) % len
            };
            if !self.items[idx].disabled {
                let changed = self.active_index != Some(idx);
                self.active_index = Some(idx);
                return changed;
            }
        }
        false
    }

    /// Activates the currently highlighted enabled item and closes the menu.
    pub fn activate_selected(&mut self) -> bool {
        if !self.open {
            return false;
        }
        let Some(idx) = self.active_index else {
            return false;
        };
        let Some(item) = self.items.get(idx).filter(|i| !i.disabled).cloned() else {
            return false;
        };
        self.close();
        if let Some(cb) = item.on_select {
            cb(item.id);
        }
        true
    }

    /// Dispatches keyboard navigation while open; returns `true` when the key was consumed.
    pub fn handle_key(&mut self, ev: &KeyEvent) -> bool {
        if !self.open {
            return false;
        }
        match ev.key {
            KeyCode::ArrowDown => {
                let _ = self.move_selection(1);
                true
            }
            KeyCode::ArrowUp => {
                let _ = self.move_selection(-1);
                true
            }
            KeyCode::Home => {
                self.active_index = self.items.iter().position(|i| !i.disabled);
                true
            }
            KeyCode::End => {
                self.active_index = self.items.iter().rposition(|i| !i.disabled);
                true
            }
            KeyCode::Enter | KeyCode::Space => {
                let _ = self.activate_selected();
                true
            }
            KeyCode::Escape => {
                let _ = self.close();
                true
            }
            _ => false,
        }
    }

    /// Updates the hovered active item from a logical pointer coordinate.
    pub fn handle_pointer_move(&mut self, x: f32, y: f32) -> bool {
        if !self.open {
            return false;
        }
        let idx = self.item_index_at(x, y).filter(|&i| !self.items[i].disabled);
        if self.active_index == idx {
            return false;
        }
        self.active_index = idx;
        true
    }

    /// Activates a clicked menu item or dismisses the menu on outside click.
    pub fn handle_pointer_down(&mut self, x: f32, y: f32) -> bool {
        if !self.open {
            return false;
        }
        if !self.bounds().contains(x, y) {
            return self.close();
        }
        if let Some(idx) = self.item_index_at(x, y)
            && !self.items[idx].disabled
        {
            self.active_index = Some(idx);
            return self.activate_selected();
        }
        true
    }

    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    fn item_index_at(&self, x: f32, y: f32) -> Option<usize> {
        let rect = self.bounds();
        if !rect.contains(x, y) {
            return None;
        }
        let local_y = y - rect.y - DEFAULT_MENU_PADDING;
        if local_y < 0.0 || self.item_height <= 0.0 {
            return None;
        }
        let idx = (local_y / self.item_height).floor() as usize;
        (idx < self.items.len()).then_some(idx)
    }

    /// Builds a semantic `Role::Menu` / `Role::MenuItem` node tree for rendering and AccessKit.
    #[must_use]
    pub fn to_node(&self) -> Option<Node> {
        if !self.open {
            return None;
        }
        let children = self.items.iter().enumerate().map(|(idx, item)| {
            let mut row = button(&item.label)
                .node_id(item.id)
                .role(Role::MenuItem)
                .disabled(item.disabled)
                .label(item.label.clone());
            if let Some(shortcut) = &item.shortcut {
                row = row.child(text(shortcut.clone()));
            }
            if let Some(cb) = &item.on_select {
                row.on_click = Some(cb.clone());
            }
            if self.active_index == Some(idx) {
                row = row.attr("data-active", "true");
            }
            row
        });
        Some(div().role(Role::Menu).open(true).children(children))
    }
}
