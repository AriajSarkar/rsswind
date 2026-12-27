//! Phase 2 shell tests: IME preedit redraw, focus-lost cleanup, and extended AccessKit state.

use crate::ir::{ComputedStyle, NodeId, OverflowMode, Rect, ResolvedNode, Visibility};
#[cfg(feature = "shell")]
use crate::ui::AppState;
use crate::ui::{button, div, input, scroll_view};

use super::*;

#[cfg(feature = "shell")]
#[test]
fn ime_preedit_requests_redraw_and_focus_lost_clears_transient_state() {
    use winit::event::Ime;
    use winit::keyboard::ModifiersState;

    let root = div().node_id(NodeId(1)).child(input().node_id(NodeId(2)).placeholder("Type"));
    let mut app = AppState::new(root, crate::css::Stylesheet::default());
    let mut state = WindowState::from_config(&WindowConfig::default());
    app.set_focus(Some(NodeId(2)), true);
    assert!(input_map::handle_ime_event(
        Ime::Preedit("ka".to_owned(), Some((0, 2))),
        &mut app,
        &mut state,
    ));
    assert!(!input_map::handle_ime_event(
        Ime::Preedit("ka".to_owned(), Some((0, 2))),
        &mut app,
        &mut state,
    ));
    assert!(input_map::handle_ime_event(Ime::Commit("か".to_owned()), &mut app, &mut state));
    assert_eq!(app.node_value(NodeId(2)), Some("か"));

    app.set_resolved(
        vec![ResolvedNode {
            id: NodeId(2),
            parent: Some(NodeId(1)),
            bounds: Rect {
                x: 0.0,
                y: 0.0,
                width: 100.0,
                height: 30.0,
            },
            clip_rect: None,
            scroll_offset: [0.0, 0.0],
            content_size: [100.0, 30.0],
            style: ComputedStyle::default(),
            text: None,
            image: None,
            children: Vec::new(),
        }],
        Vec::new(),
    );
    let _ = app.pointer_move(10.0, 10.0);
    let _ = app.pointer_down(10.0, 10.0);
    state.clear_dirty();
    let mut mods = ModifiersState::CONTROL;
    input_map::handle_focus_lost(&mut app, &mut state, &mut mods);
    assert!(mods.is_empty());
    assert!(app.active().is_none());
    assert!(app.hovered().is_none());
    assert!(state.should_redraw());
}

#[test]
fn a11y_handles_visibility_hidden_expanded_set_value_and_horizontal_scroll() {
    let root = div()
        .node_id(NodeId(1))
        .child(button("Hidden").node_id(NodeId(2)))
        .child(button("Row").node_id(NodeId(3)).expanded(true))
        .child(input().node_id(NodeId(4)).placeholder("Search"))
        .child(scroll_view().node_id(NodeId(5)));
    let resolved = vec![
        ResolvedNode {
            id: NodeId(2),
            parent: Some(NodeId(1)),
            bounds: Rect::ZERO,
            clip_rect: None,
            scroll_offset: [0.0, 0.0],
            content_size: [0.0, 0.0],
            style: ComputedStyle {
                visibility: Visibility::Hidden,
                ..ComputedStyle::default()
            },
            text: None,
            image: None,
            children: Vec::new(),
        },
        ResolvedNode {
            id: NodeId(5),
            parent: Some(NodeId(1)),
            bounds: Rect {
                x: 0.0,
                y: 0.0,
                width: 100.0,
                height: 60.0,
            },
            clip_rect: None,
            scroll_offset: [0.0, 0.0],
            content_size: [300.0, 200.0],
            style: ComputedStyle {
                overflow_x: OverflowMode::Scroll,
                overflow_y: OverflowMode::Scroll,
                ..ComputedStyle::default()
            },
            text: None,
            image: None,
            children: Vec::new(),
        },
    ];
    let tree = build_a11y_tree(&root, &resolved, Some(NodeId(4)));
    assert!(tree.nodes.iter().all(|n| n.id != NodeId(2)));
    assert_eq!(tree.nodes.iter().find(|n| n.id == NodeId(3)).and_then(|n| n.expanded), Some(true));
    assert_eq!(
        tree.nodes
            .iter()
            .find(|n| n.id == NodeId(4))
            .and_then(|n| n.placeholder.as_deref()),
        Some("Search")
    );
    #[cfg(feature = "shell")]
    assert_accesskit_input_and_scroll(&root, resolved, &tree);
}

#[cfg(feature = "shell")]
fn assert_accesskit_input_and_scroll(
    root: &crate::ui::Node,
    resolved: Vec<ResolvedNode>,
    tree: &A11yTree,
) {
    let sv = dispatch_accesskit_action(
        tree,
        &accesskit::ActionRequest {
            action: accesskit::Action::SetValue,
            target_tree: accesskit::TreeId::ROOT,
            target_node: accesskit::NodeId(4),
            data: Some(accesskit::ActionData::Value("cpu".into())),
        },
    );
    let sr = dispatch_accesskit_action(
        tree,
        &accesskit::ActionRequest {
            action: accesskit::Action::ScrollRight,
            target_tree: accesskit::TreeId::ROOT,
            target_node: accesskit::NodeId(5),
            data: None,
        },
    );
    let mut app = AppState::new(root.clone(), crate::css::Stylesheet::default());
    app.set_resolved(resolved, Vec::new());
    assert!(apply_a11y_outcome(&mut app, sv));
    assert!(apply_a11y_outcome(&mut app, sr));
    assert_eq!(app.node_value(NodeId(4)), Some("cpu"));
    assert_eq!(app.scroll_offset(NodeId(5)), [48.0, 0.0]);

    app.set_focus(Some(NodeId(4)), true);
    let _ = app.select_all();
    let rst = dispatch_accesskit_action(
        tree,
        &accesskit::ActionRequest {
            action: accesskit::Action::ReplaceSelectedText,
            target_tree: accesskit::TreeId::ROOT,
            target_node: accesskit::NodeId(4),
            data: Some(accesskit::ActionData::Value("gpu".into())),
        },
    );
    assert!(apply_a11y_outcome(&mut app, rst));
    assert_eq!(app.node_value(NodeId(4)), Some("gpu"));

    let update = to_accesskit_update(tree);
    let input_node =
        update.nodes.iter().find(|(id, _)| *id == accesskit::NodeId(4)).map(|(_, n)| n);
    assert!(input_node.is_some_and(|n| {
        n.supports_action(accesskit::Action::SetValue)
            && n.supports_action(accesskit::Action::ReplaceSelectedText)
    }));
}

#[cfg(feature = "shell")]
#[test]
fn a11y_replace_selected_text_blocked_by_disabled_ancestor() {
    let root = div()
        .node_id(NodeId(1))
        .disabled(true)
        .child(input().node_id(NodeId(2)).value("locked"));
    let tree = build_a11y_tree(&root, &[], None);
    let blocked = dispatch_accesskit_action(
        &tree,
        &accesskit::ActionRequest {
            action: accesskit::Action::ReplaceSelectedText,
            target_tree: accesskit::TreeId::ROOT,
            target_node: accesskit::NodeId(2),
            data: Some(accesskit::ActionData::Value("hack".into())),
        },
    );
    assert_eq!(blocked, A11yActionOutcome::default());
    let mut app = AppState::new(root, crate::css::Stylesheet::default());
    assert!(!apply_a11y_outcome(
        &mut app,
        A11yActionOutcome {
            replace_selected_text: Some((NodeId(2), "hack".to_owned())),
            ..A11yActionOutcome::default()
        },
    ));
    assert_eq!(app.node_value(NodeId(2)), Some("locked"));
}
