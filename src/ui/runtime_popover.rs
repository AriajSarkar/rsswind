//! Built-in `open:` popover/dialog `Escape` dismissal, outside-click dismissal, and modal focus trap.

use crate::ir::NodeId;

use super::events::EventResult;
use super::node::Node;
use super::query::{find_node, find_node_path, tab_order};
use super::runtime::AppState;

/// Returns the deepest open modal subtree root (`open && modal`).
pub(super) fn find_open_modal_root(node: &Node) -> Option<NodeId> {
    if node.disabled {
        return None;
    }
    for child in node.children.iter().rev() {
        if let Some(found) = find_open_modal_root(child) {
            return Some(found);
        }
    }
    (node.open && node.modal).then_some(node.node_id)
}

/// Computes `Tab` focus order, trapping focus inside the active open modal subtree if present.
pub(super) fn tab_order_with_modal(root: &Node) -> Vec<NodeId> {
    if let Some(modal_id) = find_open_modal_root(root)
        && let Some(modal_node) = find_node(root, modal_id)
    {
        let trapped = tab_order(modal_node);
        if !trapped.is_empty() {
            return trapped;
        }
    }
    tab_order(root)
}

fn find_deepest_dismissible(node: &Node) -> Option<NodeId> {
    if node.disabled {
        return None;
    }
    for child in node.children.iter().rev() {
        if let Some(id) = find_deepest_dismissible(child) {
            return Some(id);
        }
    }
    (node.open && node.on_close.is_some()).then_some(node.node_id)
}

fn collect_open_dismissibles(node: &Node, out: &mut Vec<NodeId>) {
    if node.disabled {
        return;
    }
    if node.open && node.on_close.is_some() {
        out.push(node.node_id);
    }
    for child in &node.children {
        collect_open_dismissibles(child, out);
    }
}

fn node_contains(root: &Node, target: NodeId) -> bool {
    if root.node_id == target {
        return true;
    }
    root.children.iter().any(|c| node_contains(c, target))
}

impl AppState {
    /// Dismisses the topmost open popover/dialog with an `on_close` handler when `Escape` is pressed.
    pub(super) fn try_dismiss_popover_escape(&mut self) -> Option<EventResult> {
        let mut target = None;
        if let Some(fid) = self.focused {
            let _ = find_node_path(&self.root, fid, &mut |n| {
                if target.is_none() && n.open && n.on_close.is_some() && !n.disabled {
                    target = Some(n.node_id);
                }
            });
        }
        let target = target.or_else(|| find_deepest_dismissible(&self.root))?;
        let cb = find_node(&self.root, target).and_then(|n| n.on_close.clone())?;
        cb(target);
        self.dirty = true;
        Some(self.event_result(true, None, None, None))
    }

    /// Invokes `on_close` on any open popover/dialog whose subtree does not contain `hit`.
    pub(super) fn dismiss_popovers_outside(&mut self, hit: Option<NodeId>) -> bool {
        let mut open_ids = Vec::new();
        collect_open_dismissibles(&self.root, &mut open_ids);
        if open_ids.is_empty() {
            return false;
        }
        let mut dismissed = false;
        for id in open_ids {
            let inside =
                hit.is_some_and(|h| find_node(&self.root, id).is_some_and(|n| node_contains(n, h)));
            if !inside && let Some(cb) = find_node(&self.root, id).and_then(|n| n.on_close.clone())
            {
                cb(id);
                dismissed = true;
            }
        }
        if dismissed {
            self.dirty = true;
        }
        dismissed
    }
}
