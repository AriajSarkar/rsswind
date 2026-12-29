//! Text-input editing, IME preedit/commit, word delete, and undo/redo for [`AppState`].

use super::events::EventResult;
use super::input_history::{next_word_boundary, prev_word_boundary};
use super::node::NodeKind;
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
        let (old_val, old_caret, callback, next_val) = {
            let Some(node) = find_node_mut(&mut self.root, id) else {
                return self.event_result(false, None, None, None);
            };
            let ov = node.value.clone();
            let oc = clamp_boundary(&ov, node.caret);
            node.preedit = None;
            delete_selection(node);
            let at = clamp_boundary(&node.value, node.caret);
            node.value.insert_str(at, text);
            node.caret = at + text.len();
            node.preferred_col = None;
            (ov, oc, node.on_input.clone(), node.value.clone())
        };
        self.record_text_insert(id, old_val, old_caret, text);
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
        self.delete_with(|val, caret| (prev_char_boundary(val, caret), caret))
    }

    /// Deletes the active selection or the word before the caret (`Ctrl+Backspace`).
    pub fn key_backspace_word(&mut self) -> EventResult {
        self.delete_with(|val, caret| (prev_word_boundary(val, caret), caret))
    }

    /// Deletes the active selection or the next Unicode scalar after the caret.
    pub fn key_delete(&mut self) -> EventResult {
        self.delete_with(|val, caret| (caret, next_char_boundary(val, caret)))
    }

    /// Deletes the active selection or the word after the caret (`Ctrl+Delete`).
    pub fn key_delete_word(&mut self) -> EventResult {
        self.delete_with(|val, caret| (caret, next_word_boundary(val, caret)))
    }

    fn delete_with(&mut self, range_fn: impl FnOnce(&str, usize) -> (usize, usize)) -> EventResult {
        let Some(id) = self.focused.filter(|id| self.is_enabled_input(*id)) else {
            return self.event_result(false, None, None, None);
        };
        let (changed, old_val, old_caret, callback, next_val) = {
            let Some(node) = find_node_mut(&mut self.root, id) else {
                return self.event_result(false, None, None, None);
            };
            let ov = node.value.clone();
            let oc = clamp_boundary(&ov, node.caret);
            let deleted = if delete_selection(node) {
                true
            } else {
                let (s, e) = range_fn(&node.value, oc);
                if s < e {
                    node.value.drain(s..e);
                    node.caret = s;
                    true
                } else {
                    false
                }
            };
            (deleted, ov, oc, node.on_input.clone(), node.value.clone())
        };
        if changed {
            self.record_input_delete(id, old_val, old_caret);
            if let Some(cb) = callback {
                cb(&next_val);
            }
            self.dirty = true;
        }
        self.event_result(changed, None, None, None)
    }

    /// Undoes the last edit on the focused text input (`Ctrl/Cmd+Z`).
    pub fn key_undo(&mut self) -> EventResult {
        self.apply_history(false)
    }

    /// Redoes the last undone edit on the focused text input (`Ctrl/Cmd+Shift+Z` / `Ctrl+Y`).
    pub fn key_redo(&mut self) -> EventResult {
        self.apply_history(true)
    }

    fn apply_history(&mut self, redo: bool) -> EventResult {
        let Some(id) = self.focused.filter(|id| self.is_enabled_input(*id)) else {
            return self.event_result(false, None, None, None);
        };
        let (cur_val, cur_caret) = match find_node(&self.root, id) {
            Some(n) => (n.value.clone(), clamp_boundary(&n.value, n.caret)),
            None => return self.event_result(false, None, None, None),
        };
        let target = self.input_history.get_mut(&id).and_then(|h| {
            if redo {
                h.redo(cur_val, cur_caret)
            } else {
                h.undo(cur_val, cur_caret)
            }
        });
        let Some((next_val, next_caret)) = target else {
            return self.event_result(false, None, None, None);
        };
        let callback = {
            let Some(node) = find_node_mut(&mut self.root, id) else {
                return self.event_result(false, None, None, None);
            };
            node.preedit = None;
            node.selection = None;
            node.value.clone_from(&next_val);
            node.caret = clamp_boundary(&node.value, next_caret);
            node.on_input.clone()
        };
        if let Some(cb) = callback {
            cb(&next_val);
        }
        self.dirty = true;
        self.event_result(true, None, None, None)
    }

    pub(super) fn is_enabled_input(&self, id: crate::ir::NodeId) -> bool {
        !super::hit_targets::is_disabled_in_path(&self.root, id)
            && find_node(&self.root, id).is_some_and(|n| n.kind == NodeKind::Input && !n.read_only)
    }

    pub(super) fn is_selectable_input(&self, id: crate::ir::NodeId) -> bool {
        !super::hit_targets::is_disabled_in_path(&self.root, id)
            && find_node(&self.root, id).is_some_and(|n| n.kind == NodeKind::Input)
    }

    /// Dispatches a key press: focused-node bubbling `on_key`, global `on_key`, then builtins.
    pub fn handle_key_event(&mut self, ev: &super::node::KeyEvent) -> EventResult {
        use super::node::KeyCode;
        if let Some(focused_id) = self.focused {
            let mut handlers = Vec::new();
            let _ = super::query::find_node_path(&self.root, focused_id, &mut |n| {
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
        if self.interaction.context_menu.handle_key(ev) {
            self.dirty = true;
            return self.event_result(true, None, None, None);
        }
        if ev.key == KeyCode::Tab {
            return self.key_tab(ev.shift);
        }
        if ev.key == KeyCode::Escape {
            if self.cancel_overlays_on_escape() {
                self.dirty = true;
                return self.event_result(true, None, None, None);
            }
            let esc = self.key_escape();
            if esc.needs_redraw {
                return esc;
            }
            if let Some(dismissed) = self.try_dismiss_popover_escape() {
                return dismissed;
            }
            return esc;
        }
        if self.focused_is_input() {
            return super::hit_targets::dispatch_input_key_event(self, ev);
        }
        if (ev.ctrl || ev.meta)
            && !ev.alt
            && matches!(ev.key, KeyCode::Char('c' | 'C'))
            && self.copy_text_node_selection()
        {
            return self.event_result(false, None, None, None);
        }
        if matches!(ev.key, KeyCode::Enter | KeyCode::Space) {
            return self.key_activate();
        }
        if let Some(res) = self.handle_scroll_key(ev) {
            return res;
        }
        self.event_result(false, None, None, None)
    }
}
