//! Optional `accesskit 0.25` conversion and action-request adapter bridge.

use crate::ir::NodeId;
use crate::ui::Role;

use super::a11y::{A11yActionOutcome, A11yTree, dispatch_a11y_click};

/// Maps a semantic [`Role`] to `accesskit::Role`.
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
        Role::Radio => accesskit::Role::RadioButton,
        Role::ProgressIndicator => accesskit::Role::ProgressIndicator,
        Role::Tooltip => accesskit::Role::Tooltip,
    }
}

fn build_text_run_selection(
    item: &super::a11y::A11yNode,
) -> Option<((accesskit::NodeId, accesskit::Node), accesskit::TextSelection)> {
    if item.role != Role::TextInput {
        return None;
    }
    let (anchor_ch, focus_ch) = item.text_selection?;
    let text = item.value.as_deref().unwrap_or("");
    let run_id = accesskit::NodeId(item.id.0 ^ (1_u64 << 62));
    let mut run = accesskit::Node::new(accesskit::Role::TextRun);
    run.set_value(text.to_owned());
    let lengths: Vec<u8> = text.chars().map(|c| u8::try_from(c.len_utf8()).unwrap_or(1)).collect();
    let max_idx = lengths.len();
    run.set_character_lengths(lengths);
    run.set_bounds(accesskit::Rect {
        x0: f64::from(item.bounds.x),
        y0: f64::from(item.bounds.y),
        x1: f64::from(item.bounds.x + item.bounds.width.max(0.0)),
        y1: f64::from(item.bounds.y + item.bounds.height.max(0.0)),
    });
    let selection = accesskit::TextSelection {
        anchor: accesskit::TextPosition {
            node: run_id,
            character_index: anchor_ch.min(max_idx),
        },
        focus: accesskit::TextPosition {
            node: run_id,
            character_index: focus_ch.min(max_idx),
        },
    };
    Some(((run_id, run), selection))
}

fn apply_node_flags(item: &super::a11y::A11yNode, ak: &mut accesskit::Node) {
    if item.focusable {
        ak.add_action(accesskit::Action::Focus);
    }
    if item.clickable {
        ak.add_action(accesskit::Action::Click);
    }
    if item.editable {
        ak.add_action(accesskit::Action::SetValue);
        ak.add_action(accesskit::Action::ReplaceSelectedText);
    }
    if item.scrollable {
        ak.add_action(accesskit::Action::ScrollUp);
        ak.add_action(accesskit::Action::ScrollDown);
        ak.set_scroll_y(f64::from(item.scroll_y));
        ak.set_scroll_y_max(f64::from(item.scroll_y_max));
    }
    if item.horizontal_scrollable {
        ak.add_action(accesskit::Action::ScrollLeft);
        ak.add_action(accesskit::Action::ScrollRight);
        ak.set_scroll_x(f64::from(item.scroll_x));
        ak.set_scroll_x_max(f64::from(item.scroll_x_max));
    }
    if item.disabled {
        ak.set_disabled();
    }
    if item.required {
        ak.set_required();
    }
    if item.read_only {
        ak.set_read_only();
    }
    if item.invalid {
        ak.set_invalid(accesskit::Invalid::True);
    }
    if let Some(live) = item.live {
        ak.set_live(match live {
            super::a11y::A11yLive::Polite => accesskit::Live::Polite,
            super::a11y::A11yLive::Assertive => accesskit::Live::Assertive,
        });
    }
    if let Some(expanded) = item.expanded {
        ak.set_expanded(expanded);
    }
    if let Some((val, max)) = item.numeric_value {
        ak.set_numeric_value(f64::from(val));
        ak.set_max_numeric_value(f64::from(max));
    }
    if item.indeterminate {
        ak.set_toggled(accesskit::Toggled::Mixed);
    } else if let Some(checked) = item.checked {
        ak.set_toggled(if checked {
            accesskit::Toggled::True
        } else {
            accesskit::Toggled::False
        });
    }
}

/// Converts a pure [`A11yTree`] snapshot into an `accesskit::TreeUpdate`.
#[must_use]
pub fn to_accesskit_update(tree: &A11yTree) -> accesskit::TreeUpdate {
    let mut text_runs: Vec<(accesskit::NodeId, accesskit::Node)> = Vec::new();
    let mut nodes: Vec<(accesskit::NodeId, accesskit::Node)> = tree
        .nodes
        .iter()
        .map(|item| {
            let mut ak = accesskit::Node::new(to_accesskit_role(item.role));
            if let Some(name) = &item.name {
                ak.set_label(name.clone());
            }
            if let Some(ph) = &item.placeholder {
                ak.set_placeholder(ph.clone());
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
            let mut child_ids: Vec<accesskit::NodeId> =
                item.children.iter().map(|id| accesskit::NodeId(id.0)).collect();
            if let Some(((run_id, run), selection)) = build_text_run_selection(item) {
                child_ids.push(run_id);
                text_runs.push((run_id, run));
                ak.set_text_selection(selection);
            }
            ak.set_children(child_ids);
            apply_node_flags(item, &mut ak);
            (accesskit::NodeId(item.id.0), ak)
        })
        .collect();
    nodes.extend(text_runs);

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
        accesskit::Action::SetValue if node.editable => {
            if let Some(accesskit::ActionData::Value(val)) = &request.data {
                A11yActionOutcome {
                    set_value: Some((target, val.to_string())),
                    ..A11yActionOutcome::default()
                }
            } else {
                A11yActionOutcome::default()
            }
        }
        accesskit::Action::ReplaceSelectedText if node.editable => {
            if let Some(accesskit::ActionData::Value(val)) = &request.data {
                A11yActionOutcome {
                    replace_selected_text: Some((target, val.to_string())),
                    ..A11yActionOutcome::default()
                }
            } else {
                A11yActionOutcome::default()
            }
        }
        accesskit::Action::ScrollDown if node.scrollable => A11yActionOutcome {
            scroll_delta: Some((target, [0.0, 48.0])),
            ..A11yActionOutcome::default()
        },
        accesskit::Action::ScrollUp if node.scrollable => A11yActionOutcome {
            scroll_delta: Some((target, [0.0, -48.0])),
            ..A11yActionOutcome::default()
        },
        accesskit::Action::ScrollRight if node.horizontal_scrollable => A11yActionOutcome {
            scroll_delta: Some((target, [48.0, 0.0])),
            ..A11yActionOutcome::default()
        },
        accesskit::Action::ScrollLeft if node.horizontal_scrollable => A11yActionOutcome {
            scroll_delta: Some((target, [-48.0, 0.0])),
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
