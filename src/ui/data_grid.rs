//! Keyboard-navigable controller for virtualized data grids (`VirtualRows` / `VirtualHeights`).

use std::collections::BTreeSet;

use super::node_types::{KeyCode, KeyEvent};
use super::virtual_heights::VirtualHeights;
use super::virtual_rows::{ScrollAlign, VirtualRows};

/// Roving cell focus and row selection controller layered over virtualized row lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataGridState {
    row_count: usize,
    col_count: usize,
    active_row: usize,
    active_col: usize,
    page_size: usize,
    anchor_row: Option<usize>,
    selected_rows: BTreeSet<usize>,
}

impl DataGridState {
    /// Creates a new grid controller for `row_count × col_count` cells.
    #[must_use]
    pub const fn new(row_count: usize, col_count: usize, page_size: usize) -> Self {
        Self {
            row_count,
            col_count,
            active_row: 0,
            active_col: 0,
            page_size: if page_size == 0 {
                10
            } else {
                page_size
            },
            anchor_row: None,
            selected_rows: BTreeSet::new(),
        }
    }

    #[must_use]
    pub const fn row_count(&self) -> usize {
        self.row_count
    }

    #[must_use]
    pub const fn col_count(&self) -> usize {
        self.col_count
    }

    #[must_use]
    pub const fn active_cell(&self) -> (usize, usize) {
        (self.active_row, self.active_col)
    }

    #[must_use]
    pub const fn page_size(&self) -> usize {
        self.page_size
    }

    #[must_use]
    pub const fn selected_rows(&self) -> &BTreeSet<usize> {
        &self.selected_rows
    }

    /// Updates total row count, clamping active cell indices and pruning stale selections.
    pub fn set_row_count(&mut self, row_count: usize) {
        self.row_count = row_count;
        if row_count == 0 {
            self.active_row = 0;
            self.anchor_row = None;
            self.selected_rows.clear();
        } else {
            self.active_row = self.active_row.min(row_count - 1);
            self.anchor_row = self.anchor_row.map(|r| r.min(row_count - 1));
            self.selected_rows.retain(|&r| r < row_count);
        }
    }

    /// Moves the active cell to `(row, col)` (clamped) and updates selection state.
    pub fn set_active(&mut self, row: usize, col: usize, extend_range: bool, toggle: bool) {
        if self.row_count == 0 || self.col_count == 0 {
            return;
        }
        let next_row = row.min(self.row_count - 1);
        let next_col = col.min(self.col_count - 1);
        self.active_row = next_row;
        self.active_col = next_col;
        if extend_range {
            let anchor = self.anchor_row.unwrap_or(next_row);
            self.anchor_row = Some(anchor);
            self.selected_rows.clear();
            let lo = anchor.min(next_row);
            let hi = anchor.max(next_row);
            for r in lo..=hi {
                self.selected_rows.insert(r);
            }
        } else if toggle {
            self.anchor_row = Some(next_row);
            if !self.selected_rows.remove(&next_row) {
                self.selected_rows.insert(next_row);
            }
        } else {
            self.anchor_row = Some(next_row);
            self.selected_rows.clear();
            self.selected_rows.insert(next_row);
        }
    }

    /// Handles grid navigation keys (`Arrow*`, `Home`, `End`, `PageUp`, `PageDown`, `Enter`, `Space`).
    ///
    /// Returns `Some((row, col))` when the key moved focus, toggled selection, or activated a row.
    pub fn handle_key(&mut self, ev: &KeyEvent) -> Option<(usize, usize)> {
        if self.row_count == 0 || self.col_count == 0 {
            return None;
        }
        let max_row = self.row_count - 1;
        let max_col = self.col_count - 1;
        let multi = ev.shift;
        match ev.key {
            KeyCode::ArrowDown => {
                self.set_active(
                    self.active_row.saturating_add(1).min(max_row),
                    self.active_col,
                    multi,
                    false,
                );
                Some(self.active_cell())
            }
            KeyCode::ArrowUp => {
                self.set_active(self.active_row.saturating_sub(1), self.active_col, multi, false);
                Some(self.active_cell())
            }
            KeyCode::ArrowRight => {
                self.set_active(
                    self.active_row,
                    self.active_col.saturating_add(1).min(max_col),
                    false,
                    false,
                );
                Some(self.active_cell())
            }
            KeyCode::ArrowLeft => {
                self.set_active(self.active_row, self.active_col.saturating_sub(1), false, false);
                Some(self.active_cell())
            }
            KeyCode::Home if ev.ctrl || ev.meta => {
                self.set_active(0, 0, multi, false);
                Some(self.active_cell())
            }
            KeyCode::Home => {
                self.set_active(0, self.active_col, multi, false);
                Some(self.active_cell())
            }
            KeyCode::End if ev.ctrl || ev.meta => {
                self.set_active(max_row, max_col, multi, false);
                Some(self.active_cell())
            }
            KeyCode::End => {
                self.set_active(max_row, self.active_col, multi, false);
                Some(self.active_cell())
            }
            KeyCode::PageDown => {
                let next = self.active_row.saturating_add(self.page_size).min(max_row);
                self.set_active(next, self.active_col, multi, false);
                Some(self.active_cell())
            }
            KeyCode::PageUp => {
                let next = self.active_row.saturating_sub(self.page_size);
                self.set_active(next, self.active_col, multi, false);
                Some(self.active_cell())
            }
            KeyCode::Space => {
                self.set_active(self.active_row, self.active_col, false, ev.ctrl || ev.meta);
                Some(self.active_cell())
            }
            KeyCode::Enter => Some(self.active_cell()),
            _ => None,
        }
    }

    /// Computes a clamped scroll offset keeping `active_row` visible inside `rows`.
    #[must_use]
    pub fn scroll_offset_for_active(
        &self,
        rows: VirtualRows,
        current_scroll: f32,
        viewport_height: f32,
    ) -> f32 {
        rows.scroll_offset_for_index(
            self.active_row,
            current_scroll,
            viewport_height,
            ScrollAlign::Nearest,
        )
    }

    /// Computes a clamped scroll offset keeping `active_row` visible inside `heights`.
    #[must_use]
    pub fn scroll_offset_for_active_heights(
        &self,
        heights: &VirtualHeights,
        current_scroll: f32,
        viewport_height: f32,
    ) -> f32 {
        heights.scroll_offset_for_index(
            self.active_row,
            current_scroll,
            viewport_height,
            ScrollAlign::Nearest,
        )
    }
}
