//! Text-input editing, IME preedit/commit, caret navigation, clipboard, and key dispatch.

use crate::error::Result;
use crate::shell::clipboard::{read_clipboard_text, write_clipboard_text};

use super::events::EventResult;
use super::node::{CaretMove, NodeKind};
use super::query::{find_node, find_node_mut};
use super::runtime::AppState;
use super::runtime_style::{
    clamp_boundary, delete_selection, next_char_boundary, prev_char_boundary,
};

impl AppState {
    /// Inserts committed UTF-8 text (from keyboard or `Ime::Commit`) into the focused input.
    pub fn insert_text(&mut self, text: &str) -> EventResult {
        let Some(id) = self.focused.filter(|id| self.is_enabled_input(*id)) else {
            return self.event_result(false, None, None, None);
        };
        let (callback, next_val) = {
            let Some(node) = find_node_mut(&mut self.root, id) else {
                return self.event_result(false, None, None, None);
            };
            node.preedit = None;
            delete_selection(node);
            let at = clamp_boundary(&node.value, node.caret);
            node.value.insert_str(at, text);
            node.caret = at + text.len();
            (node.on_input.clone(), node.value.clone())
        };
        if let Some(cb) = callback {
            cb(&next_val);
        }
        self.dirty = true;
        self.event_result(true, None, None, None)
    }

    /// Updates or clears the active IME composition preedit string on the focused input.
    pub fn set_preedit(&mut self, text: String, cursor: Option<(usize, usize)>) -> bool {
        let Some(id) = self.focused.filter(|id| self.is_enabled_input(*id)) else {
            return false;
        };
        let Some(node) = find_node_mut(&mut self.root, id) else {
            return false;
        };
        let next = (!text.is_empty()).then_some((text, cursor));
        if node.preedit == next {
            return false;
        }
        node.preedit = next;
        self.dirty = true;
        true
    }

    /// Deletes the active selection or the previous Unicode scalar before the caret.
    pub fn key_backspace(&mut self) -> EventResult {
        let Some(id) = self.focused.filter(|id| self.is_enabled_input(*id)) else {
            return self.event_result(false, None, None, None);
        };
        let (changed, callback, next_val) = {
            let Some(node) = find_node_mut(&mut self.root, id) else {
                return self.event_result(false, None, None, None);
            };
            let deleted = if delete_selection(node) {
                true
            } else {
                let end = clamp_boundary(&node.value, node.caret);
                let start = prev_char_boundary(&node.value, end);
                if start < end {
                    node.value.drain(start..end);
                    node.caret = start;
                    true
                } else {
                    false
                }
            };
            (deleted, node.on_input.clone(), node.value.clone())
        };
        if changed {
            if let Some(cb) = callback {
                cb(&next_val);
            }
            self.dirty = true;
        }
        self.event_result(changed, None, None, None)
    }

    /// Deletes the active selection or the next Unicode scalar after the caret.
    pub fn key_delete(&mut self) -> EventResult {
        let Some(id) = self.focused.filter(|id| self.is_enabled_input(*id)) else {
            return self.event_result(false, None, None, None);
        };
        let (changed, callback, next_val) = {
            let Some(node) = find_node_mut(&mut self.root, id) else {
                return self.event_result(false, None, None, None);
            };
            let deleted = if delete_selection(node) {
                true
            } else {
                let start = clamp_boundary(&node.value, node.caret);
                let end = next_char_boundary(&node.value, start);
                if end > start {
                    node.value.drain(start..end);
                    node.caret = start;
                    true
                } else {
                    false
                }
            };
            (deleted, node.on_input.clone(), node.value.clone())
        };
        if changed {
            if let Some(cb) = callback {
                cb(&next_val);
            }
            self.dirty = true;
        }
        self.event_result(changed, None, None, None)
    }

    /// Moves the focused input caret, optionally extending the active selection.
    pub fn key_move_caret(&mut self, dir: CaretMove, extend_selection: bool) -> EventResult {
        let Some(id) = self.focused.filter(|id| self.is_enabled_input(*id)) else {
            return self.event_result(false, None, None, None);
        };
        let changed = {
            let Some(node) = find_node_mut(&mut self.root, id) else {
                return self.event_result(false, None, None, None);
            };
            let old_caret = clamp_boundary(&node.value, node.caret);
            let old_sel = node.selection;
            let anchor = match old_sel {
                Some((a, b)) if extend_selection => {
                    if old_caret == a {
                        b
                    } else {
                        a
                    }
                }
                _ => old_caret,
            };
            let next_caret = match dir {
                CaretMove::Left => prev_char_boundary(&node.value, old_caret),
                CaretMove::Right => next_char_boundary(&node.value, old_caret),
                CaretMove::Home => 0,
                CaretMove::End => node.value.len(),
            };
            node.caret = next_caret;
            node.selection = if extend_selection && anchor != next_caret {
                Some((anchor.min(next_caret), anchor.max(next_caret)))
            } else {
                None
            };
            old_caret != node.caret || old_sel != node.selection
        };
        if changed {
            self.dirty = true;
        }
        self.event_result(changed, None, None, None)
    }

    /// Selects the entire value of the focused input.
    pub fn select_all(&mut self) -> EventResult {
        let Some(id) = self.focused.filter(|id| self.is_enabled_input(*id)) else {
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

    /// Copies the selected text (or entire value when nothing is selected) to the clipboard.
    ///
    /// # Errors
    ///
    /// Returns [`crate::RsswindError::Shell`] if clipboard access fails.
    pub fn clipboard_copy(&self) -> Result<String> {
        let Some(id) = self.focused.filter(|id| self.is_enabled_input(*id)) else {
            return Ok(String::new());
        };
        let Some(node) = find_node(&self.root, id) else {
            return Ok(String::new());
        };
        let text = match node.selection {
            Some((a, b)) => {
                let s = clamp_boundary(&node.value, a.min(b));
                let e = clamp_boundary(&node.value, a.max(b));
                node.value[s..e].to_owned()
            }
            None => node.value.clone(),
        };
        if !text.is_empty() {
            write_clipboard_text(&text)?;
        }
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

    pub(super) fn is_enabled_input(&self, id: crate::ir::NodeId) -> bool {
        find_node(&self.root, id).is_some_and(|n| n.kind == NodeKind::Input && !n.disabled)
    }
}
