//! Pure hit-testing, pseudo-state propagation, focus cycling, and scroll clamping.

use std::collections::HashMap;
use std::hash::BuildHasher;

use crate::ir::{CursorKind, NodeId, ResolvedNode, StackingItem};

use super::node::Node;

/// Interactive pseudo-class state tracked per node.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub struct PseudoState {
    pub hovered: bool,
    pub active: bool,
    pub focused: bool,
    pub focus_visible: bool,
    pub focus_within: bool,
    pub disabled: bool,
    pub checked: bool,
    pub group_hovered: bool,
    pub group_focused: bool,
    pub peer_hovered: bool,
    pub peer_focused: bool,
    pub peer_checked: bool,
}

/// Summary returned after processing one pointer, wheel, or keyboard event.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct EventResult {
    pub needs_redraw: bool,
    pub clicked: Option<NodeId>,
    pub scrolled: Option<(NodeId, [f32; 2])>,
    pub focus_changed: Option<NodeId>,
    pub cursor: CursorKind,
}

/// Hit-tests `(x, y)` in logical pixels, returning the topmost node in stacking order.
#[must_use]
pub fn hit_test(
    nodes: &[ResolvedNode],
    stacking: &[StackingItem],
    x: f32,
    y: f32,
) -> Option<NodeId> {
    if !stacking.is_empty() {
        let mut best: Option<&StackingItem> = None;
        for item in stacking {
            if !point_in_item(item.bounds, item.clip_rect, x, y) {
                continue;
            }
            if nodes
                .iter()
                .find(|node| node.id == item.node_id)
                .is_some_and(|node| node.style.pointer_events_none)
            {
                continue;
            }
            let replaces = best.is_none_or(|prev| item.paint_order >= prev.paint_order);
            if replaces {
                best = Some(item);
            }
        }
        return best.map(|item| item.node_id);
    }

    nodes
        .iter()
        .rev()
        .find(|node| {
            !node.style.pointer_events_none && point_in_item(node.bounds, node.clip_rect, x, y)
        })
        .map(|node| node.id)
}

fn point_in_item(bounds: crate::ir::Rect, clip: Option<crate::ir::Rect>, x: f32, y: f32) -> bool {
    bounds.contains(x, y) && clip.is_none_or(|c| c.contains(x, y))
}

/// Clamps scroll offsets into `0..=max(0, content - viewport)` per axis.
#[must_use]
pub fn clamp_scroll(offset: [f32; 2], content_size: [f32; 2], viewport: [f32; 2]) -> [f32; 2] {
    let max_x = (content_size[0] - viewport[0]).max(0.0);
    let max_y = (content_size[1] - viewport[1]).max(0.0);
    [
        if offset[0].is_finite() {
            offset[0].clamp(0.0, max_x)
        } else {
            0.0
        },
        if offset[1].is_finite() {
            offset[1].clamp(0.0, max_y)
        } else {
            0.0
        },
    ]
}

/// Cycles focus forward (`Tab`) or backward (`Shift+Tab`) with wrap-around.
#[must_use]
pub fn cycle_focus(tab_order: &[NodeId], current: Option<NodeId>, reverse: bool) -> Option<NodeId> {
    if tab_order.is_empty() {
        return None;
    }
    let Some(curr) = current else {
        return if reverse {
            tab_order.last().copied()
        } else {
            tab_order.first().copied()
        };
    };
    let Some(pos) = tab_order.iter().position(|id| *id == curr) else {
        return if reverse {
            tab_order.last().copied()
        } else {
            tab_order.first().copied()
        };
    };
    let next = if reverse {
        if pos == 0 {
            tab_order.len() - 1
        } else {
            pos - 1
        }
    } else {
        (pos + 1) % tab_order.len()
    };
    Some(tab_order[next])
}

/// Propagates `group-*` from hovered/focused ancestors and `peer-*` from earlier siblings.
pub fn compute_group_peer_states<S: BuildHasher>(
    root: &Node,
    states: &mut HashMap<NodeId, PseudoState, S>,
) {
    propagate_node(root, false, false, states);
}

fn propagate_node<S: BuildHasher>(
    node: &Node,
    ancestor_group_hovered: bool,
    ancestor_group_focused: bool,
    states: &mut HashMap<NodeId, PseudoState, S>,
) {
    let entry = states.entry(node.node_id).or_default();
    entry.disabled = node.disabled;
    entry.checked = node.checked.unwrap_or(false);
    entry.group_hovered = ancestor_group_hovered;
    entry.group_focused = ancestor_group_focused;

    let self_hovered = entry.hovered;
    let self_focused = entry.focused;
    let next_group_hovered = ancestor_group_hovered || (node.is_group && self_hovered);
    let next_group_focused = ancestor_group_focused || (node.is_group && self_focused);

    let mut peer_hovered = false;
    let mut peer_focused = false;
    let mut peer_checked = false;

    for child in &node.children {
        {
            let child_state = states.entry(child.node_id).or_default();
            child_state.peer_hovered = peer_hovered;
            child_state.peer_focused = peer_focused;
            child_state.peer_checked = peer_checked;
        }
        propagate_node(child, next_group_hovered, next_group_focused, states);

        if child.is_peer {
            let child_state = states.get(&child.node_id).copied().unwrap_or_default();
            peer_hovered |= child_state.hovered;
            peer_focused |= child_state.focused;
            peer_checked |= child_state.checked;
        }
    }
}

/// CSS cursor keyword matching a [`CursorKind`].
#[must_use]
pub const fn cursor_css_name(kind: CursorKind) -> &'static str {
    match kind {
        CursorKind::Default => "default",
        CursorKind::Pointer => "pointer",
        CursorKind::Text => "text",
        CursorKind::NotAllowed => "not-allowed",
        CursorKind::Grab => "grab",
        CursorKind::Grabbing => "grabbing",
        CursorKind::EwResize => "ew-resize",
        CursorKind::NsResize => "ns-resize",
    }
}

/// Maps a [`CursorKind`] to the cross-platform `cursor_icon::CursorIcon` enum.
#[cfg(feature = "shell")]
#[must_use]
pub const fn to_cursor_icon(kind: CursorKind) -> cursor_icon::CursorIcon {
    match kind {
        CursorKind::Default => cursor_icon::CursorIcon::Default,
        CursorKind::Pointer => cursor_icon::CursorIcon::Pointer,
        CursorKind::Text => cursor_icon::CursorIcon::Text,
        CursorKind::NotAllowed => cursor_icon::CursorIcon::NotAllowed,
        CursorKind::Grab => cursor_icon::CursorIcon::Grab,
        CursorKind::Grabbing => cursor_icon::CursorIcon::Grabbing,
        CursorKind::EwResize => cursor_icon::CursorIcon::EwResize,
        CursorKind::NsResize => cursor_icon::CursorIcon::NsResize,
    }
}
