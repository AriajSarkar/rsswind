//! Pure platform-agnostic accessibility tree model and action dispatcher.

use std::collections::HashMap;

use crate::ir::{DisplayMode, NodeId, OverflowMode, Rect, ResolvedNode, Visibility};
use crate::ui::{AppState, Node, NodeKind, Role};

/// Screen-reader live-region politeness hint for dynamic notifications (toasts, status).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum A11yLive {
    Polite,
    Assertive,
}

/// Platform-agnostic accessibility node built from a UI [`Node`] and [`ResolvedNode`].
#[derive(Debug, Clone, PartialEq)]
#[allow(clippy::struct_excessive_bools)]
pub struct A11yNode {
    pub id: NodeId,
    pub role: Role,
    pub name: Option<String>,
    pub value: Option<String>,
    pub placeholder: Option<String>,
    pub live: Option<A11yLive>,
    pub bounds: Rect,
    pub children: Vec<NodeId>,
    pub focusable: bool,
    pub focused: bool,
    pub disabled: bool,
    pub checked: Option<bool>,
    pub indeterminate: bool,
    pub expanded: Option<bool>,
    pub required: bool,
    pub read_only: bool,
    pub invalid: bool,
    pub numeric_value: Option<(f32, f32)>,
    pub text_selection: Option<(usize, usize)>,
    pub clickable: bool,
    pub editable: bool,
    pub scrollable: bool,
    pub horizontal_scrollable: bool,
    pub scroll_x: f32,
    pub scroll_x_max: f32,
    pub scroll_y: f32,
    pub scroll_y_max: f32,
}

/// Platform-agnostic accessibility tree snapshot.
#[derive(Debug, Clone, PartialEq)]
pub struct A11yTree {
    pub root: NodeId,
    pub focus: NodeId,
    pub nodes: Vec<A11yNode>,
}

/// Normalized action outcome produced when dispatching an accessibility action request.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct A11yActionOutcome {
    pub clicked: Option<NodeId>,
    pub focused: Option<NodeId>,
    pub scroll_delta: Option<(NodeId, [f32; 2])>,
    pub set_value: Option<(NodeId, String)>,
    pub replace_selected_text: Option<(NodeId, String)>,
}

/// Builds a pure platform-agnostic accessibility tree from `root` and resolved layout output.
#[must_use]
pub fn build_a11y_tree(
    root: &Node,
    resolved: &[ResolvedNode],
    focused: Option<NodeId>,
) -> A11yTree {
    let by_id: HashMap<NodeId, &ResolvedNode> = resolved.iter().map(|n| (n.id, n)).collect();
    let mut nodes = Vec::new();
    collect_a11y(root, &by_id, focused, false, &mut nodes);
    let focus = focused
        .filter(|id| nodes.iter().any(|n| n.id == *id && !n.disabled))
        .or_else(|| nodes.iter().find(|n| !n.disabled && n.focusable).map(|n| n.id))
        .or_else(|| nodes.first().map(|n| n.id))
        .unwrap_or(root.node_id);
    A11yTree {
        root: root.node_id,
        focus,
        nodes,
    }
}

fn is_hidden(node_id: NodeId, by_id: &HashMap<NodeId, &ResolvedNode>) -> bool {
    by_id.get(&node_id).is_some_and(|r| {
        r.style.display == DisplayMode::None || r.style.visibility == Visibility::Hidden
    })
}

fn collect_a11y(
    node: &Node,
    by_id: &HashMap<NodeId, &ResolvedNode>,
    focused: Option<NodeId>,
    parent_disabled: bool,
    out: &mut Vec<A11yNode>,
) {
    if is_hidden(node.node_id, by_id) {
        return;
    }
    let disabled = parent_disabled || node.disabled;
    let resolved = by_id.get(&node.node_id).copied();
    let bounds = resolved.map_or(Rect::ZERO, |r| r.bounds);
    let scrollable = resolved
        .is_some_and(|r| matches!(r.style.overflow_y, OverflowMode::Scroll | OverflowMode::Auto));
    let horizontal_scrollable = resolved
        .is_some_and(|r| matches!(r.style.overflow_x, OverflowMode::Scroll | OverflowMode::Auto));
    let (scroll_x, scroll_y, max_scroll_x, max_scroll_y) =
        resolved.map_or((0.0, 0.0, 0.0, 0.0), |r| {
            (
                r.scroll_offset[0],
                r.scroll_offset[1],
                (r.content_size[0] - r.bounds.width).max(0.0),
                (r.content_size[1] - r.bounds.height).max(0.0),
            )
        });
    let focusable = !disabled && node.tab_index.is_some_and(|idx| idx >= 0);
    let clickable = !disabled
        && (node.on_click.is_some()
            || matches!(node.role, Role::Button | Role::CheckBox | Role::Radio));
    let editable = !disabled && !node.read_only && node.kind == NodeKind::Input;
    let text_selection = (node.kind == NodeKind::Input).then(|| {
        let clamp_chars = |byte: usize| {
            let mut idx = byte.min(node.value.len());
            while idx > 0 && !node.value.is_char_boundary(idx) {
                idx -= 1;
            }
            node.value[..idx].chars().count()
        };
        let focus = clamp_chars(node.caret);
        let anchor = node.selection.map_or(focus, |(a, b)| {
            if clamp_chars(b) == focus {
                clamp_chars(a)
            } else {
                clamp_chars(b)
            }
        });
        (anchor, focus)
    });
    let name = node
        .label
        .clone()
        .or_else(|| node.placeholder.clone())
        .or_else(|| node.text.clone());
    let value = if node.kind == NodeKind::Input && (!node.value.is_empty() || node.text.is_none()) {
        Some(node.value.clone())
    } else {
        node.text.clone()
    };
    let children = node
        .children
        .iter()
        .filter(|c| !is_hidden(c.node_id, by_id))
        .map(|c| c.node_id)
        .collect();
    out.push(A11yNode {
        id: node.node_id,
        role: node.role,
        name,
        value,
        placeholder: node.placeholder.clone(),
        live: None,
        bounds,
        children,
        focusable,
        focused: focused == Some(node.node_id),
        disabled,
        checked: node.checked,
        indeterminate: node.indeterminate,
        expanded: node.expanded,
        required: node.required,
        read_only: node.read_only,
        invalid: node.invalid,
        numeric_value: node.progress_value.map(|v| (v, node.progress_max)),
        text_selection,
        clickable,
        editable,
        scrollable: scrollable || horizontal_scrollable,
        horizontal_scrollable,
        scroll_x,
        scroll_x_max: max_scroll_x,
        scroll_y,
        scroll_y_max: max_scroll_y,
    });
    for child in &node.children {
        collect_a11y(child, by_id, focused, disabled, out);
    }
}

/// Applies a normalized [`A11yActionOutcome`] to `app`, targeting the exact requested node IDs.
///
/// Returns `true` if any state changed and a redraw should be scheduled.
pub fn apply_a11y_outcome(app: &mut AppState, outcome: A11yActionOutcome) -> bool {
    let mut changed = false;
    if let Some(id) = outcome.focused {
        app.set_focus(Some(id), true);
        changed = true;
    }
    if let Some((id, val)) = outcome.set_value {
        changed |= app.set_node_value(id, &val).needs_redraw;
    }
    if let Some((id, text)) = outcome.replace_selected_text {
        if app.focused() != Some(id) {
            app.set_focus(Some(id), true);
        }
        changed |= app.insert_text(&text).needs_redraw;
    }
    if let Some(id) = outcome.clicked {
        changed |= app.activate_node(id).needs_redraw;
    }
    if let Some((id, [dx, dy])) = outcome.scroll_delta {
        changed |= app.scroll_node_by(id, dx, dy).needs_redraw;
    }
    changed
}

/// Dispatches a click action against the pure [`A11yTree`], ignoring missing or disabled nodes.
#[must_use]
pub fn dispatch_a11y_click(tree: &A11yTree, target: NodeId) -> A11yActionOutcome {
    let Some(node) = tree.nodes.iter().find(|n| n.id == target) else {
        return A11yActionOutcome::default();
    };
    if node.disabled || !node.clickable {
        return A11yActionOutcome::default();
    }
    A11yActionOutcome {
        clicked: Some(target),
        ..A11yActionOutcome::default()
    }
}

/// Synthetic `NodeId` bit reserved for polite toast live-region announcements.
const LIVE_ANNOUNCEMENT_NODE_ID: u64 = 1_u64 << 61;

/// Appends a synthetic polite live-region node carrying an active toast announcement.
pub fn attach_live_announcement(tree: &mut A11yTree, announcement: Option<&str>) {
    let Some(msg) = announcement.filter(|s| !s.is_empty()) else {
        return;
    };
    let live_id = NodeId(LIVE_ANNOUNCEMENT_NODE_ID);
    if let Some(root_node) = tree.nodes.iter_mut().find(|n| n.id == tree.root)
        && !root_node.children.contains(&live_id)
    {
        root_node.children.push(live_id);
    }
    tree.nodes.push(A11yNode {
        id: live_id,
        role: Role::Label,
        name: Some(msg.to_owned()),
        value: Some(msg.to_owned()),
        placeholder: None,
        live: Some(A11yLive::Polite),
        bounds: Rect::ZERO,
        children: Vec::new(),
        focusable: false,
        focused: false,
        disabled: false,
        checked: None,
        indeterminate: false,
        expanded: None,
        required: false,
        read_only: false,
        invalid: false,
        numeric_value: None,
        text_selection: None,
        clickable: false,
        editable: false,
        scrollable: false,
        horizontal_scrollable: false,
        scroll_x: 0.0,
        scroll_x_max: 0.0,
        scroll_y: 0.0,
        scroll_y_max: 0.0,
    });
}
