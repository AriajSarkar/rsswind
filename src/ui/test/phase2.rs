//! Phase 2 regression tests: focus/blur, `on_change`, word-jump, undo/redo, disabled input
//! ancestors, preedit caret rect, `pointer_leave`, key scrolling, virtual scroll-to-index,
//! dynamic `VirtualHeights`, and extended `ui!` DSL tags/attrs.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::css::Stylesheet;
use crate::ir::{Color, ComputedStyle, NodeId, OverflowMode, Rect, ResolvedNode};

use super::*;

#[test]
fn focus_blur_and_on_change_fire_and_disabled_ancestor_blocks_input_edits() {
    let focused = Arc::new(AtomicUsize::new(0));
    let blurred = Arc::new(AtomicUsize::new(0));
    let changed = Arc::new(std::sync::Mutex::new(String::new()));
    let (f_cb, b_cb, c_cb) = (Arc::clone(&focused), Arc::clone(&blurred), Arc::clone(&changed));
    let root = div()
        .node_id(NodeId(1))
        .child(
            input()
                .node_id(NodeId(2))
                .on_focus(move |_| {
                    f_cb.fetch_add(1, Ordering::Relaxed);
                })
                .on_blur(move |_| {
                    b_cb.fetch_add(1, Ordering::Relaxed);
                })
                .on_change(move |v| {
                    if let Ok(mut g) = c_cb.lock() {
                        v.clone_into(&mut g);
                    }
                }),
        )
        .child(div().node_id(NodeId(3)).disabled(true).child(input().node_id(NodeId(4))));
    let mut app = AppState::new(root, Stylesheet::default());
    app.set_focus(Some(NodeId(2)), true);
    assert_eq!(focused.load(Ordering::Relaxed), 1);
    assert!(app.insert_text("hello").needs_redraw);
    app.set_focus(None, false);
    assert_eq!(blurred.load(Ordering::Relaxed), 1);
    assert_eq!(changed.lock().ok().as_deref().map(String::as_str), Some("hello"));

    // Disabled ancestor blocks set_focus and direct edit APIs.
    app.set_focus(Some(NodeId(4)), true);
    assert_eq!(app.focused(), None);
    assert!(!app.insert_text("nope").needs_redraw);
    assert!(!app.set_preedit("nope".to_owned(), None));
}

#[test]
fn input_word_navigation_word_delete_undo_redo_and_preedit_caret_rect() {
    let root = div()
        .node_id(NodeId(1))
        .class("flex flex-col w-[240px] h-[80px]")
        .child(input().node_id(NodeId(2)).value("alpha beta gamma").class("w-[200px] h-[28px]"));
    let mut app = AppState::new(root, Stylesheet::default());
    app.set_focus(Some(NodeId(2)), true);

    assert!(app.key_move_caret(CaretMove::WordLeft, false).needs_redraw);
    assert!(app.key_backspace_word().needs_redraw);
    assert_eq!(app.node_value(NodeId(2)), Some("alpha gamma"));

    assert!(app.key_undo().needs_redraw);
    assert_eq!(app.node_value(NodeId(2)), Some("alpha beta gamma"));
    assert!(app.key_redo().needs_redraw);
    assert_eq!(app.node_value(NodeId(2)), Some("alpha gamma"));

    let _ = app.key_move_caret(CaretMove::Home, false);
    assert!(app.key_delete_word().needs_redraw);
    assert_eq!(app.node_value(NodeId(2)), Some(" gamma"));

    let ctrl_z = KeyEvent::press(KeyCode::Char('z')).with_mods(true, false, false, false);
    assert!(app.handle_key_event(&ctrl_z).needs_redraw);
    assert_eq!(app.node_value(NodeId(2)), Some("alpha gamma"));
    let ctrl_y = KeyEvent::press(KeyCode::Char('y')).with_mods(true, false, false, false);
    assert!(app.handle_key_event(&ctrl_y).needs_redraw);
    assert_eq!(app.node_value(NodeId(2)), Some(" gamma"));

    assert!(app.set_preedit("日本語".to_owned(), Some((0, 6))));
    assert!(app.ensure_display_list(240, 80, 1.0, Color::BLACK).is_ok());
    assert!(app.focused_input_caret_rect().is_some());
}

#[test]
fn pointer_leave_key_scroll_virtual_scroll_to_index_and_heights_work() {
    let spec = VirtualRows::new(100, 20.0, 100.0).overscan(1);
    let root = scroll_view()
        .node_id(NodeId(1))
        .tab_index(0)
        .virtual_rows(spec)
        .child(div().node_id(NodeId(2)).class("hover:bg-blue-500"));
    let mut app = AppState::new(root, Stylesheet::default());
    app.set_resolved(
        vec![
            ResolvedNode {
                id: NodeId(1),
                parent: None,
                bounds: Rect {
                    x: 0.0,
                    y: 0.0,
                    width: 200.0,
                    height: 100.0,
                },
                clip_rect: None,
                scroll_offset: [0.0, 0.0],
                content_size: [200.0, 2000.0],
                style: ComputedStyle {
                    overflow_y: OverflowMode::Scroll,
                    ..ComputedStyle::default()
                },
                text: None,
                image: None,
                children: vec![NodeId(2)],
            },
            ResolvedNode {
                id: NodeId(2),
                parent: Some(NodeId(1)),
                bounds: Rect {
                    x: 0.0,
                    y: 0.0,
                    width: 200.0,
                    height: 20.0,
                },
                clip_rect: None,
                scroll_offset: [0.0, 0.0],
                content_size: [200.0, 20.0],
                style: ComputedStyle::default(),
                text: None,
                image: None,
                children: Vec::new(),
            },
        ],
        Vec::new(),
    );
    let _ = app.pointer_move(10.0, 10.0);
    assert_eq!(app.hovered(), Some(NodeId(2)));
    assert!(app.pointer_leave().needs_redraw);
    assert_eq!(app.hovered(), None);

    app.set_focus(Some(NodeId(1)), true);
    let _ = app.handle_key_event(&KeyEvent::press(KeyCode::ArrowDown));
    assert_eq!(app.scroll_offset(NodeId(1)), [0.0, 40.0]);
    let _ = app.handle_key_event(&KeyEvent::press(KeyCode::PageDown));
    assert_eq!(app.scroll_offset(NodeId(1)), [0.0, 116.0]);
    let _ = app.handle_key_event(&KeyEvent::press(KeyCode::End));
    assert_eq!(app.scroll_offset(NodeId(1)), [0.0, 1900.0]);
    let _ = app.handle_key_event(&KeyEvent::press(KeyCode::Home));
    assert_eq!(app.scroll_offset(NodeId(1)), [0.0, 0.0]);

    assert!(app.scroll_to_virtual_index(NodeId(1), 50, ScrollAlign::Center).needs_redraw);
    assert!((app.scroll_offset(NodeId(1))[1] - 960.0).abs() < 0.01);

    let vh = VirtualHeights::new(&[10.0, 30.0, 20.0, 40.0, 50.0]).overscan(0);
    assert!((vh.total_height() - 150.0).abs() < 0.01);
    let (range, top, bottom) = vh.window_at(35.0, 40.0);
    assert_eq!(range, 1..4);
    assert!((top - 10.0).abs() < 0.01);
    assert!((bottom - 50.0).abs() < 0.01);
}

#[test]
fn ui_macro_supports_semantic_tables_sections_headings_and_focus_attrs() {
    let node = crate::ui!(
        section("flex flex-col", attr = ("data-kind", "grid"), expanded = true) {
            h2("Heading", "text-sm"),
            h3("Sub", "text-xs"),
            code("x = 1", "text-xs"),
            table("w-full") {
                tbody("") {
                    tr("") {
                        td("") {
                            span("cell", "text-xs"),
                        },
                    },
                },
            },
            article("") {
                ul("") {
                    li("", on_focus = |_| {}, on_blur = |_| {}) {
                        span("item", "text-xs"),
                    },
                },
            },
        }
    );
    assert_eq!(node.tag.as_deref(), Some("section"));
    assert_eq!(node.attrs.get("data-kind").map(String::as_str), Some("grid"));
    assert_eq!(node.expanded, Some(true));
    assert_eq!(node.children[0].tag.as_deref(), Some("h2"));
    assert_eq!(node.children[1].tag.as_deref(), Some("h3"));
    assert_eq!(node.children[2].tag.as_deref(), Some("code"));
    assert_eq!(node.children[3].tag.as_deref(), Some("table"));
    assert_eq!(node.children[4].children[0].children[0].tag.as_deref(), Some("li"));
}
