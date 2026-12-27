//! Caret visual/line movement, selection, clipboard, and escape helpers for [`AppState`].

use crate::error::Result;
use crate::shell::clipboard::{read_clipboard_text, write_clipboard_text};

use super::events::EventResult;
use super::input_history::{
    line_col_chars, line_end, line_start, move_caret_line, next_word_boundary, prev_word_boundary,
};
use super::node::CaretMove;
use super::query::{find_node, find_node_mut};
use super::runtime::AppState;
use super::runtime_style::{clamp_boundary, next_char_boundary, prev_char_boundary};

impl AppState {
    /// Moves the focused input caret, optionally extending the active selection.
    pub fn key_move_caret(&mut self, dir: CaretMove, extend_selection: bool) -> EventResult {
        let Some(id) = self.focused.filter(|id| self.is_selectable_input(*id)) else {
            return self.event_result(false, None, None, None);
        };
        let changed = {
            let Some(node) = find_node_mut(&mut self.root, id) else {
                return self.event_result(false, None, None, None);
            };
            let old_caret = clamp_boundary(&node.value, node.caret);
            let old_sel = node.selection;
            let anchor = selection_anchor(old_sel, old_caret, extend_selection);
            let (next_caret, keep_col) = match dir {
                CaretMove::Left => (prev_char_boundary(&node.value, old_caret), false),
                CaretMove::Right => (next_char_boundary(&node.value, old_caret), false),
                CaretMove::WordLeft => (prev_word_boundary(&node.value, old_caret), false),
                CaretMove::WordRight => (next_word_boundary(&node.value, old_caret), false),
                CaretMove::Up => move_caret_line(&node.value, old_caret, node.preferred_col, -1),
                CaretMove::Down => move_caret_line(&node.value, old_caret, node.preferred_col, 1),
                CaretMove::Home => (line_start(&node.value, old_caret, node.multiline), false),
                CaretMove::End => (line_end(&node.value, old_caret, node.multiline), false),
            };
            node.preferred_col = if keep_col {
                node.preferred_col.or_else(|| Some(line_col_chars(&node.value, old_caret)))
            } else {
                None
            };
            node.caret = next_caret;
            node.selection = make_selection(anchor, next_caret, extend_selection);
            old_caret != node.caret || old_sel != node.selection
        };
        if changed {
            self.break_input_burst(id);
            self.dirty = true;
        }
        self.event_result(changed, None, None, None)
    }

    /// Moves the focused input caret using `parley`'s visual bidi/grapheme cursor API.
    pub fn key_move_caret_visual(
        &mut self,
        forward: bool,
        by_word: bool,
        extend_selection: bool,
    ) -> EventResult {
        let Some(id) = self.focused.filter(|id| self.is_selectable_input(*id)) else {
            return self.event_result(false, None, None, None);
        };
        let (text, style, max_w, old_caret) = {
            let Some(n) = find_node(&self.root, id) else {
                return self.event_result(false, None, None, None);
            };
            let rn = self.resolved.iter().find(|r| r.id == id);
            let s = rn.map_or_else(crate::ir::TextStyle::default, |r| r.style.text.clone());
            let mw = rn.map(|r| r.bounds.width).filter(|&w| w > 0.0);
            (n.value.clone(), s, mw, clamp_boundary(&n.value, n.caret))
        };
        let next = self
            .layout_tree
            .move_cursor_visual(&text, &style, max_w, old_caret, forward, by_word);
        let changed = {
            let Some(node) = find_node_mut(&mut self.root, id) else {
                return self.event_result(false, None, None, None);
            };
            let old_sel = node.selection;
            let anchor = selection_anchor(old_sel, old_caret, extend_selection);
            node.preferred_col = None;
            node.caret = clamp_boundary(&node.value, next);
            node.selection = make_selection(anchor, node.caret, extend_selection);
            old_caret != node.caret || old_sel != node.selection
        };
        if changed {
            self.break_input_burst(id);
            self.dirty = true;
        }
        self.event_result(changed, None, None, None)
    }

    /// Selects the entire value of the focused input.
    pub fn select_all(&mut self) -> EventResult {
        let Some(id) = self.focused.filter(|id| self.is_selectable_input(*id)) else {
            return self.event_result(false, None, None, None);
        };
        let changed = {
            let Some(node) = find_node_mut(&mut self.root, id) else {
                return self.event_result(false, None, None, None);
            };
            let next = (!node.value.is_empty()).then_some((0, node.value.len()));
            let changed = node.selection != next || node.caret != node.value.len();
            node.selection = next;
            node.caret = node.value.len();
            changed
        };
        if changed {
            self.dirty = true;
        }
        self.event_result(changed, None, None, None)
    }

    /// Clears active preedit composition if present.
    pub fn key_escape(&mut self) -> EventResult {
        if self.set_preedit(String::new(), None) {
            return self.event_result(true, None, None, None);
        }
        self.event_result(false, None, None, None)
    }

    /// Copies the selected text to the clipboard (no-op when nothing is selected).
    ///
    /// # Errors
    ///
    /// Returns [`crate::RsswindError::Shell`] if clipboard access fails.
    pub fn clipboard_copy(&self) -> Result<String> {
        let Some(id) = self.focused.filter(|id| self.is_selectable_input(*id)) else {
            return Ok(String::new());
        };
        let Some(node) = find_node(&self.root, id) else {
            return Ok(String::new());
        };
        let Some((a, b)) = node.selection else {
            return Ok(String::new());
        };
        let s = clamp_boundary(&node.value, a.min(b));
        let e = clamp_boundary(&node.value, a.max(b));
        if s >= e {
            return Ok(String::new());
        }
        let text = node.value[s..e].to_owned();
        write_clipboard_text(&text)?;
        Ok(text)
    }

    /// Pastes UTF-8 text from the platform clipboard into the focused input.
    ///
    /// # Errors
    ///
    /// Returns [`crate::RsswindError::Shell`] if clipboard access fails.
    pub fn clipboard_paste(&mut self) -> Result<EventResult> {
        let text = read_clipboard_text()?;
        Ok(self.insert_text(&text))
    }
}

const fn selection_anchor(sel: Option<(usize, usize)>, caret: usize, extend: bool) -> usize {
    match sel {
        Some((a, b)) if extend => {
            if caret == a {
                b
            } else {
                a
            }
        }
        _ => caret,
    }
}

fn make_selection(anchor: usize, caret: usize, extend: bool) -> Option<(usize, usize)> {
    (extend && anchor != caret).then_some((anchor.min(caret), anchor.max(caret)))
}
