//! Accessibility tree model and optional `accesskit` 0.25 adapter bridge.

use std::collections::HashMap;

use crate::ir::{DisplayMode, NodeId, OverflowMode, Rect, ResolvedNode};
use crate::ui::{AppState, Node, NodeKind, Role};

/// Platform-agnostic accessibility node built from a UI [`Node`] and [`ResolvedNode`].
#[derive(Debug, Clone, PartialEq)]
#[allow(clippy::struct_excessive_bools)]
pub struct A11yNode {
    pub id: NodeId,
    pub role: Role,
    pub name: Option<String>,
    pub value: Option<String>,
    pub bounds: Rect,
    pub children: Vec<NodeId>,
    pub focusable: bool,
    pub focused: bool,
    pub disabled: bool,
    pub checked: Option<bool>,
    pub clickable: bool,
    pub scrollable: bool,
}

/// Platform-agnostic accessibility tree snapshot.
#[derive(Debug, Clone, PartialEq)]
pub struct A11yTree {
    pub root: NodeId,
    pub focus: NodeId,
    pub nodes: Vec<A11yNode>,
}

/// Normalized action outcome produced when dispatching an accessibility action request.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct A11yActionOutcome {
    pub clicked: Option<NodeId>,
    pub focused: Option<NodeId>,
    pub scroll_delta: Option<(NodeId, [f32; 2])>,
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
    by_id.get(&node_id).is_some_and(|r| r.style.display == DisplayMode::None)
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
    let scrollable = resolved.is_some_and(|r| {
        matches!(r.style.overflow_y, OverflowMode::Scroll | OverflowMode::Auto)
            || matches!(r.style.overflow_x, OverflowMode::Scroll | OverflowMode::Auto)
    });
    let focusable = !disabled && node.tab_index.is_some_and(|idx| idx >= 0);
    let clickable = !disabled && (node.on_click.is_some() || node.role == Role::Button);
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
        bounds,
        children,
        focusable,
        focused: focused == Some(node.node_id),
        disabled,
        checked: node.checked,
        clickable,
        scrollable,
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

/// Maps a semantic [`Role`] to `accesskit::Role`.
#[cfg(feature = "shell")]
#[must_use]
pub const fn to_accesskit_role(role: Role) -> accesskit::Role {
    match role {
        Role::GenericContainer => accesskit::Role::GenericContainer,
        Role::Window => accesskit::Role::Window,
        Role::Group => accesskit::Role::Group,
        Role::Label => accesskit::Role::Label,
        Role::Button => accesskit::Role::Button,
        Role::TextInput => accesskit::Role::TextInput,
        Role::ScrollView => accesskit::Role::ScrollView,
        Role::List => accesskit::Role::List,
        Role::ListItem => accesskit::Role::ListItem,
        Role::Table => accesskit::Role::Table,
        Role::Row => accesskit::Role::Row,
        Role::Cell => accesskit::Role::Cell,
        Role::TabList => accesskit::Role::TabList,
        Role::Tab => accesskit::Role::Tab,
        Role::TabPanel => accesskit::Role::TabPanel,
        Role::Dialog => accesskit::Role::Dialog,
        Role::Menu => accesskit::Role::Menu,
        Role::MenuItem => accesskit::Role::MenuItem,
        Role::CheckBox => accesskit::Role::CheckBox,
    }
}

/// Converts a pure [`A11yTree`] snapshot into an `accesskit::TreeUpdate`.
#[cfg(feature = "shell")]
#[must_use]
pub fn to_accesskit_update(tree: &A11yTree) -> accesskit::TreeUpdate {
    let nodes = tree
        .nodes
        .iter()
        .map(|item| {
            let mut ak = accesskit::Node::new(to_accesskit_role(item.role));
            if let Some(name) = &item.name {
                ak.set_label(name.clone());
            }
            if let Some(value) = &item.value
                && item.role == Role::TextInput
            {
                ak.set_value(value.clone());
            }
            ak.set_bounds(accesskit::Rect {
                x0: f64::from(item.bounds.x),
                y0: f64::from(item.bounds.y),
                x1: f64::from(item.bounds.x + item.bounds.width.max(0.0)),
                y1: f64::from(item.bounds.y + item.bounds.height.max(0.0)),
            });
            ak.set_children(
                item.children.iter().map(|id| accesskit::NodeId(id.0)).collect::<Vec<_>>(),
            );
            if item.focusable {
                ak.add_action(accesskit::Action::Focus);
            }
            if item.clickable {
                ak.add_action(accesskit::Action::Click);
            }
            if item.scrollable {
                ak.add_action(accesskit::Action::ScrollUp);
                ak.add_action(accesskit::Action::ScrollDown);
            }
            if item.disabled {
                ak.set_disabled();
            }
            if let Some(checked) = item.checked {
                ak.set_toggled(if checked {
                    accesskit::Toggled::True
                } else {
                    accesskit::Toggled::False
                });
            }
            (accesskit::NodeId(item.id.0), ak)
        })
        .collect();

    let mut info = accesskit::TreeInfo::new(accesskit::NodeId(tree.root.0));
    info.toolkit_name = Some("rsswind".to_owned());
    info.toolkit_version = Some(env!("CARGO_PKG_VERSION").to_owned());
    accesskit::TreeUpdate {
        nodes,
        tree: Some(info),
        tree_id: accesskit::TreeId::ROOT,
        focus: accesskit::NodeId(tree.focus.0),
    }
}

/// Translates an `accesskit::ActionRequest` into a normalized [`A11yActionOutcome`].
#[cfg(feature = "shell")]
#[must_use]
pub fn dispatch_accesskit_action(
    tree: &A11yTree,
    request: &accesskit::ActionRequest,
) -> A11yActionOutcome {
    let target = NodeId(request.target_node.0);
    let Some(node) = tree.nodes.iter().find(|n| n.id == target) else {
        return A11yActionOutcome::default();
    };
    if node.disabled {
        return A11yActionOutcome::default();
    }
    match request.action {
        accesskit::Action::Click => dispatch_a11y_click(tree, target),
        accesskit::Action::Focus if node.focusable => A11yActionOutcome {
            focused: Some(target),
            ..A11yActionOutcome::default()
        },
        accesskit::Action::ScrollDown if node.scrollable => A11yActionOutcome {
            scroll_delta: Some((target, [0.0, 48.0])),
            ..A11yActionOutcome::default()
        },
        accesskit::Action::ScrollUp if node.scrollable => A11yActionOutcome {
            scroll_delta: Some((target, [0.0, -48.0])),
            ..A11yActionOutcome::default()
        },
        _ => A11yActionOutcome::default(),
    }
}

/// Builds `winit` window attributes initialized with `with_visible(false)`.
///
/// AccessKit requires attaching `accesskit_winit::Adapter` before the window is first shown
/// (particularly enforced on macOS, where creating the adapter after showing panics).
/// Call `window.set_visible(true)` only after creating the adapter.
#[cfg(feature = "shell")]
#[must_use]
pub fn window_attributes_for_accesskit(
    title: &str,
    logical_width: f64,
    logical_height: f64,
) -> winit::window::WindowAttributes {
    winit::window::Window::default_attributes()
        .with_title(title)
        .with_inner_size(winit::dpi::LogicalSize::new(logical_width, logical_height))
        .with_visible(false)
}
