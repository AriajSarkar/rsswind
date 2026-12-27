use crate::ir::{ComputedStyle, NodeId, Rect, ResolvedNode};
use crate::ui::{Role, button, div};

use super::*;

#[test]
fn a11y_tree_builds_roles_names_bounds_focus_and_click_dispatch() {
    let mut root = div()
        .node_id(NodeId(1))
        .role(Role::Window)
        .label("Settings")
        .child(button("Apply").node_id(NodeId(2)))
        .child(button("Blocked").node_id(NodeId(3)).disabled(true));
    let mut next = 0;
    root.assign_stable_ids(&mut next);
    let resolved = vec![ResolvedNode {
        id: NodeId(2),
        parent: Some(NodeId(1)),
        bounds: Rect {
            x: 12.0,
            y: 24.0,
            width: 90.0,
            height: 36.0,
        },
        clip_rect: None,
        scroll_offset: [0.0, 0.0],
        content_size: [90.0, 36.0],
        style: ComputedStyle::default(),
        text: None,
        image: None,
        children: Vec::new(),
    }];

    let tree = build_a11y_tree(&root, &resolved, Some(NodeId(2)));
    assert_eq!(tree.root, NodeId(1));
    assert_eq!(tree.focus, NodeId(2));
    assert_eq!(tree.nodes.len(), 3);
    assert_eq!(tree.nodes[1].role, Role::Button);
    assert_eq!(tree.nodes[1].name.as_deref(), Some("Apply"));
    assert_eq!(tree.nodes[1].bounds.width, 90.0);
    assert_eq!(dispatch_a11y_click(&tree, NodeId(2)).clicked, Some(NodeId(2)));
    assert_eq!(dispatch_a11y_click(&tree, NodeId(3)).clicked, None);

    #[cfg(feature = "shell")]
    {
        let update = to_accesskit_update(&tree);
        assert_eq!(update.focus, accesskit::NodeId(2));
        assert_eq!(update.nodes.len(), 3);
        let req = accesskit::ActionRequest {
            action: accesskit::Action::Click,
            target_tree: accesskit::TreeId::ROOT,
            target_node: accesskit::NodeId(2),
            data: None,
        };
        assert_eq!(dispatch_accesskit_action(&tree, &req).clicked, Some(NodeId(2)));
    }
}

#[test]
fn window_state_handles_fractional_dpi_ime_and_idle_dirty_gating() {
    let mut win = WindowState::from_config(&WindowConfig {
        title: "test".to_owned(),
        logical_width: 800.0,
        logical_height: 600.0,
        scale_factor: 1.5,
        decorations: true,
    });
    assert_eq!(win.physical_size, [1200, 900]);
    assert!((win.logical_size()[0] - 800.0).abs() < 0.01);
    assert!(win.should_redraw());
    win.clear_dirty();
    assert!(!win.should_redraw());

    assert!(!win.scale_factor_changed(1.5));
    assert!(!win.should_redraw());
    assert!(win.scale_factor_changed(1.25));
    assert!(win.should_redraw());
    win.clear_dirty();

    win.handle_ime_preedit("ni".to_owned(), Some((0, 2)));
    assert!(win.ime_preedit.is_some());
    assert!(win.should_redraw());
    win.handle_ime_commit("你".to_owned());
    assert!(win.ime_preedit.is_none());
    assert_eq!(win.last_committed_text.as_deref(), Some("你"));
    win.clear_dirty();

    assert!(win.set_ime_cursor_area(Some(Rect {
        x: 10.0,
        y: 20.0,
        width: 2.0,
        height: 18.0,
    })));
    assert!(!win.should_redraw());
}

#[test]
fn a11y_skips_display_none_subtree_and_applies_target_click_and_scroll() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use crate::ir::{DisplayMode, OverflowMode};
    use crate::ui::{AppState, scroll_view};

    let clicks_hidden = Arc::new(AtomicUsize::new(0));
    let clicks_visible = Arc::new(AtomicUsize::new(0));
    let cb_v = Arc::clone(&clicks_visible);
    let cb_h = Arc::clone(&clicks_hidden);

    let root =
        div()
            .node_id(NodeId(1))
            .child(div().node_id(NodeId(2)).child(
                button("HiddenChild").node_id(NodeId(3)).on_click(move |_| {
                    cb_h.fetch_add(1, Ordering::Relaxed);
                }),
            ))
            .child(button("Visible").node_id(NodeId(4)).on_click(move |_| {
                cb_v.fetch_add(1, Ordering::Relaxed);
            }))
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
                display: DisplayMode::None,
                ..ComputedStyle::default()
            },
            text: None,
            image: None,
            children: vec![NodeId(3)],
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
            content_size: [100.0, 200.0],
            style: ComputedStyle {
                overflow_y: OverflowMode::Scroll,
                ..ComputedStyle::default()
            },
            text: None,
            image: None,
            children: Vec::new(),
        },
    ];

    let tree = build_a11y_tree(&root, &resolved, Some(NodeId(3)));
    assert!(tree.nodes.iter().all(|n| n.id != NodeId(2) && n.id != NodeId(3)));
    assert_eq!(tree.nodes[0].children, vec![NodeId(4), NodeId(5)]);
    assert_eq!(tree.focus, NodeId(4));

    let mut app = AppState::new(root, crate::css::Stylesheet::default());
    app.set_resolved(resolved, Vec::new());
    let outcome = A11yActionOutcome {
        clicked: Some(NodeId(4)),
        focused: None,
        scroll_delta: Some((NodeId(5), [0.0, 48.0])),
        set_value: None,
        replace_selected_text: None,
    };
    assert!(apply_a11y_outcome(&mut app, outcome));
    assert_eq!(clicks_hidden.load(Ordering::Relaxed), 0);
    assert_eq!(clicks_visible.load(Ordering::Relaxed), 1);
    assert_eq!(app.scroll_offset(NodeId(5)), [0.0, 48.0]);
}

#[cfg(feature = "shell")]
#[test]
fn scroll_delta_conversion_matches_winit_sign_convention() {
    use winit::dpi::PhysicalPosition;
    use winit::event::MouseScrollDelta;

    assert_eq!(scroll_delta_to_offset(MouseScrollDelta::LineDelta(0.0, -1.0), 1.0), [0.0, 32.0]);
    assert_eq!(scroll_delta_to_offset(MouseScrollDelta::LineDelta(0.0, 1.0), 1.0), [0.0, -32.0]);
    assert_eq!(scroll_delta_to_offset(MouseScrollDelta::LineDelta(-1.0, 0.0), 1.0), [32.0, 0.0]);
    assert_eq!(
        scroll_delta_to_offset(
            MouseScrollDelta::PixelDelta(PhysicalPosition::new(-24.0, -48.0)),
            1.5,
        ),
        [16.0, 32.0]
    );
}

#[cfg(feature = "shell")]
#[test]
fn sync_media_viewport_updates_logical_size_and_preserves_flags() {
    let mut app =
        crate::ui::AppState::new(div().node_id(NodeId(1)), crate::css::Stylesheet::default());
    let mut env = app.media_env().clone();
    env.prefers_dark = true;
    env.prefers_reduced_motion = true;
    app.set_media_env(env);
    let mut state = WindowState::from_config(&WindowConfig {
        title: "t".to_owned(),
        logical_width: 800.0,
        logical_height: 600.0,
        scale_factor: 1.5,
        decorations: true,
    });
    assert!(state.resize(900, 750));
    input_map::sync_media_viewport(&mut app, &state);
    assert!((app.media_env().viewport_width - 600.0).abs() < 0.1);
    assert!((app.media_env().viewport_height - 500.0).abs() < 0.1);
    assert!(app.media_env().prefers_dark);
    assert!(app.media_env().prefers_reduced_motion);
}
