//! Pointer, click, double-click, right-click, and hover-target hit resolution helpers.

use crate::ir::NodeId;

use super::node::{Node, NodeKind, WindowAction};
use super::query::find_node_path;

pub(super) fn is_interactive_node(n: &Node) -> bool {
    n.on_click.is_some()
        || n.on_double_click.is_some()
        || matches!(
            n.kind,
            NodeKind::Button | NodeKind::Input | NodeKind::Checkbox | NodeKind::Radio
        )
        || n.window_action.is_some_and(|a| a != WindowAction::DragWindow)
}

pub(super) fn find_click_target(root: &Node, hit: NodeId, buf: &mut Vec<NodeId>) -> Option<NodeId> {
    let mut found = None;
    let mut disabled = false;
    buf.clear();
    let _ = find_node_path(root, hit, &mut |n| {
        if n.disabled {
            disabled = true;
        }
        if found.is_none() && is_interactive_node(n) {
            found = Some(n.node_id);
        }
    });
    if disabled {
        None
    } else {
        found
    }
}

pub(super) fn find_focus_target(root: &Node, hit: NodeId) -> Option<NodeId> {
    let mut found = None;
    let mut stopped = false;
    let _ = find_node_path(root, hit, &mut |n| {
        if stopped {
            return;
        }
        if n.disabled {
            found = None;
            stopped = true;
        } else if found.is_none() && n.tab_index.is_some_and(|i| i >= 0) {
            found = Some(n.node_id);
        }
    });
    found
}

pub(super) fn find_right_click_target(root: &Node, hit: NodeId) -> Option<NodeId> {
    let mut found = None;
    let mut stopped = false;
    let _ = find_node_path(root, hit, &mut |n| {
        if stopped {
            return;
        }
        if n.disabled {
            found = None;
            stopped = true;
        } else if found.is_none() && n.on_right_click.is_some() {
            found = Some(n.node_id);
        }
    });
    found
}

pub(super) fn should_drag_window(root: &Node, hit: NodeId) -> bool {
    let mut drag = false;
    let mut decided = false;
    let _ = find_node_path(root, hit, &mut |n| {
        if decided {
            return;
        }
        if n.disabled || is_interactive_node(n) {
            drag = false;
            decided = true;
        } else if n.window_action == Some(WindowAction::DragWindow) {
            drag = true;
            decided = true;
        }
    });
    drag
}

pub(super) fn is_disabled_in_path(root: &Node, hit: NodeId) -> bool {
    let mut disabled = false;
    let _ = find_node_path(root, hit, &mut |n| {
        if n.disabled {
            disabled = true;
        }
    });
    disabled
}

pub(super) fn fill_hover_sensitive_key(root: &Node, hit: NodeId, out: &mut Vec<NodeId>) {
    out.clear();
    let _ = find_node_path(root, hit, &mut |n| {
        if n.is_group
            || n.is_peer
            || n.classes.iter().any(|c| {
                c.contains("hover:")
                    || c.contains("group-hover:")
                    || c.contains("peer-hover:")
                    || c.contains("focus-within:")
            })
        {
            out.push(n.node_id);
        }
    });
}

pub(super) fn dispatch_input_key_event(
    app: &mut super::runtime::AppState,
    ev: &super::node::KeyEvent,
) -> super::events::EventResult {
    use super::node::{CaretMove, KeyCode};
    use super::query::find_node;
    if (ev.ctrl || ev.meta)
        && !ev.alt
        && let KeyCode::Char(ch) = ev.key
    {
        match ch.to_ascii_lowercase() {
            'a' => return app.select_all(),
            'c' => {
                let _ = app.clipboard_copy();
                return app.event_result(false, None, None, None);
            }
            'x' => {
                if !app.focused_has_selection() {
                    return app.event_result(false, None, None, None);
                }
                let _ = app.clipboard_copy();
                return app.key_delete();
            }
            'v' => {
                return app
                    .clipboard_paste()
                    .unwrap_or_else(|_| app.event_result(false, None, None, None));
            }
            'z' if ev.shift => return app.key_redo(),
            'z' => return app.key_undo(),
            'y' => return app.key_redo(),
            _ => {}
        }
    }
    if (ev.ctrl || ev.meta) && !ev.alt {
        match ev.key {
            KeyCode::ArrowLeft => return app.key_move_caret(CaretMove::WordLeft, ev.shift),
            KeyCode::ArrowRight => return app.key_move_caret(CaretMove::WordRight, ev.shift),
            KeyCode::Backspace => return app.key_backspace_word(),
            KeyCode::Delete => return app.key_delete_word(),
            _ => {}
        }
    }
    match ev.key {
        KeyCode::Backspace => app.key_backspace(),
        KeyCode::Delete => app.key_delete(),
        KeyCode::ArrowLeft => app.key_move_caret(CaretMove::Left, ev.shift),
        KeyCode::ArrowRight => app.key_move_caret(CaretMove::Right, ev.shift),
        KeyCode::ArrowUp => app.key_move_caret(CaretMove::Up, ev.shift),
        KeyCode::ArrowDown => app.key_move_caret(CaretMove::Down, ev.shift),
        KeyCode::Home => app.key_move_caret(CaretMove::Home, ev.shift),
        KeyCode::End => app.key_move_caret(CaretMove::End, ev.shift),
        KeyCode::Enter => {
            if let Some(id) = app.focused
                && find_node(&app.root, id).is_some_and(|n| n.multiline)
            {
                return app.insert_text("\n");
            }
            if let Some(id) = app.focused
                && let Some(node) = find_node(&app.root, id)
                && let Some(cb) = node.on_change.clone()
            {
                cb(&node.value.clone());
            }
            app.dirty = true;
            app.event_result(true, app.focused, None, None)
        }
        _ if !ev.ctrl && !ev.meta && !ev.alt => {
            if let Some(txt) = ev.text.as_deref()
                && !txt.is_empty()
                && txt.chars().all(|c| !c.is_control())
            {
                return app.insert_text(txt);
            }
            app.event_result(false, None, None, None)
        }
        _ => app.event_result(false, None, None, None),
    }
}
