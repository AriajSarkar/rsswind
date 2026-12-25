//! Round 3 regression tests: hit-test order, disabled ancestors, raw :hover, containers,
//! animations, Command shortcuts, input caret/selection, incremental layout, and `ui!` DSL.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::css::parse_stylesheet;
use crate::ir::{Color, ComputedStyle, NodeId, Rect, ResolvedNode, StackingItem};

use super::*;

#[test]
fn hit_test_uses_flattened_paint_order_not_local_z_index() {
    let bounds = Rect {
        x: 0.0,
        y: 0.0,
        width: 100.0,
        height: 100.0,
    };
    let nodes = vec![
        ResolvedNode {
            id: NodeId(1),
            parent: None,
            bounds,
            clip_rect: None,
            scroll_offset: [0.0, 0.0],
            content_size: [100.0, 100.0],
            style: ComputedStyle::default(),
            text: None,
            image: None,
            children: vec![],
        },
        ResolvedNode {
            id: NodeId(2),
            parent: None,
            bounds,
            clip_rect: None,
            scroll_offset: [0.0, 0.0],
            content_size: [100.0, 100.0],
            style: ComputedStyle::default(),
            text: None,
            image: None,
            children: vec![],
        },
    ];
    let stacking = vec![
        StackingItem {
            node_id: NodeId(1),
            z_index: 999,
            creates_context: true,
            paint_order: 1,
            bounds,
            clip_rect: None,
        },
        StackingItem {
            node_id: NodeId(2),
            z_index: 2,
            creates_context: true,
            paint_order: 2,
            bounds,
            clip_rect: None,
        },
    ];
    assert_eq!(hit_test(&nodes, &stacking, 50.0, 50.0), Some(NodeId(2)));
}

#[test]
fn disabled_ancestor_blocks_pointer_right_click_activate_and_key_activate() {
    let clicks = Arc::new(AtomicUsize::new(0));
    let rclicks = Arc::new(AtomicUsize::new(0));
    let cb = Arc::clone(&clicks);
    let rcb = Arc::clone(&rclicks);
    let root = div().node_id(NodeId(1)).disabled(true).child(
        button("Inner")
            .node_id(NodeId(2))
            .on_click(move |_| {
                cb.fetch_add(1, Ordering::Relaxed);
            })
            .on_right_click(move |_| {
                rcb.fetch_add(1, Ordering::Relaxed);
            }),
    );
    let mut app = AppState::new(root, crate::css::Stylesheet::default());
    let bounds = Rect {
        x: 0.0,
        y: 0.0,
        width: 100.0,
        height: 40.0,
    };
    app.set_resolved(
        vec![
            ResolvedNode {
                id: NodeId(1),
                parent: None,
                bounds,
                clip_rect: None,
                scroll_offset: [0.0, 0.0],
                content_size: [100.0, 40.0],
                style: ComputedStyle::default(),
                text: None,
                image: None,
                children: vec![NodeId(2)],
            },
            ResolvedNode {
                id: NodeId(2),
                parent: Some(NodeId(1)),
                bounds,
                clip_rect: None,
                scroll_offset: [0.0, 0.0],
                content_size: [100.0, 40.0],
                style: ComputedStyle::default(),
                text: None,
                image: None,
                children: vec![],
            },
        ],
        Vec::new(),
    );
    app.set_focus(Some(NodeId(2)), true);
    let _ = app.pointer_down(10.0, 10.0);
    assert!(app.pointer_up(10.0, 10.0).clicked.is_none());
    assert!(!app.pointer_right_click(10.0, 10.0).needs_redraw);
    assert!(app.activate_node(NodeId(2)).clicked.is_none());
    assert!(app.key_activate().clicked.is_none());
    assert_eq!(clicks.load(Ordering::Relaxed), 0);
    assert_eq!(rclicks.load(Ordering::Relaxed), 0);
}

#[test]
fn raw_css_hover_triggers_redraw_and_cmd_shortcuts_work() {
    let sheet = match parse_stylesheet(".card:hover { background-color: #ff0000; }") {
        Ok(s) => s,
        Err(err) => unreachable!("css failed: {err}"),
    };
    let root = div()
        .node_id(NodeId(1))
        .class("flex flex-col w-[200px] h-[100px]")
        .child(div().node_id(NodeId(2)).class("card w-[100px] h-[40px]"))
        .child(input().node_id(NodeId(3)).value("abc").class("w-[100px] h-[30px]"));
    let mut app = AppState::new(root, sheet);
    assert!(app.layout_frame(200.0, 100.0, 1.0).is_ok());
    assert!(app.pointer_move(10.0, 10.0).needs_redraw);
    app.set_focus(Some(NodeId(3)), true);
    let cmd_a = KeyEvent::press(KeyCode::Char('a')).with_mods(false, false, false, true);
    assert!(app.handle_key_event(&cmd_a).needs_redraw);
    let cmd_x = KeyEvent::press(KeyCode::Char('x')).with_mods(false, false, false, true);
    let _ = app.handle_key_event(&cmd_x);
    assert_eq!(app.node_value(NodeId(3)), Some(""));
}

#[test]
fn nested_named_containers_animations_caret_and_incremental_reuse_work() {
    let css = "
        .outer { container-type: inline-size; container-name: outer; width: 300px; }
        .inner { container-type: inline-size; container-name: inner; width: 120px; }
        @container outer (min-width: 250px) { .probe { opacity: 0.5; } }
    ";
    let sheet = match parse_stylesheet(css) {
        Ok(s) => s,
        Err(err) => unreachable!("css failed: {err}"),
    };
    let root = div().node_id(NodeId(1)).class("outer flex flex-col").child(
        div()
            .node_id(NodeId(2))
            .class("inner flex flex-col")
            .child(div().node_id(NodeId(3)).class("probe w-[50px] h-[20px]"))
            .child(input().node_id(NodeId(4)).value("hi").class("w-[80px] h-[24px]")),
    );
    let mut app = AppState::new(root, sheet);
    let _ = app.layout_frame(400.0, 200.0, 1.0);
    assert!(app.layout_frame(400.0, 200.0, 1.0).is_ok());
    let probe = app.resolved().iter().find(|n| n.id == NodeId(3));
    assert!(probe.is_some_and(|p| (p.style.opacity - 0.5).abs() < 0.05));

    app.start_transition(crate::anim::ActiveTransition {
        node: NodeId(3),
        property: "opacity".to_owned(),
        from: crate::anim::AnimValue::Number(0.0),
        to: crate::anim::AnimValue::Number(1.0),
        elapsed_secs: 0.0,
        delay_secs: 0.0,
        duration_secs: 0.2,
        easing: crate::anim::EasingFunction::Linear,
    });
    assert!(app.has_active_animations());
    assert!(app.tick_animations(100.0));
    let _ = app.layout_frame(400.0, 200.0, 1.0);
    assert!(app.tick_animations(150.0));
    assert!(!app.has_active_animations());

    app.set_focus(Some(NodeId(4)), true);
    let _ = app.select_all();
    let dl = app.ensure_display_list(400, 200, 1.0, Color::BLACK);
    assert!(dl.is_ok());
    if let Ok(list) = dl {
        assert!(
            list.commands
                .iter()
                .any(|c| matches!(c, crate::paint::DrawCommand::FillRect { .. }))
        );
    }
}

#[test]
fn ui_macro_builds_nested_trees_and_dynamic_children() {
    let items: Vec<Node> =
        (0..3).map(|i| crate::ui!(span(format!("Row {i}"), "text-xs"))).collect();
    let tree = crate::ui!(
        div("flex flex-col gap-2", id = "root") {
            h1("Title", "text-sm"),
            button("Go", "px-2", id = "go", disabled = false),
            scroll_view("flex-1") {
                ..items,
            },
            (crate::ui!(span("Tail", "text-xs"))),
        }
    );
    assert_eq!(tree.element_id.as_deref(), Some("root"));
    assert_eq!(tree.children.len(), 4);
    assert_eq!(tree.children[2].children.len(), 3);
}
