use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::css::parse_stylesheet;
use crate::ir::{Color, ComputedStyle, NodeId, OverflowMode, Rect, ResolvedNode};
use crate::layout::LayoutTree;

use super::*;

#[test]
fn assign_stable_ids_never_collides_with_explicit_ids() {
    let mut tree = div()
        .child(div().node_id(NodeId(1)))
        .child(div())
        .child(div().node_id(NodeId(3)))
        .child(div());
    let mut next = 0u64;
    tree.assign_stable_ids(&mut next);
    let ids = [
        tree.node_id,
        tree.children[0].node_id,
        tree.children[1].node_id,
        tree.children[2].node_id,
        tree.children[3].node_id,
    ];
    let unique: std::collections::HashSet<_> = ids.iter().copied().collect();
    assert_eq!(unique.len(), ids.len(), "expected unique IDs, got {ids:?}");
    assert_eq!(tree.children[0].node_id, NodeId(1));
    assert_eq!(tree.children[2].node_id, NodeId(3));
}

#[test]
fn text_input_editing_preedit_selection_and_shortcuts() {
    let last = Arc::new(std::sync::Mutex::new(String::new()));
    let last_cb = Arc::clone(&last);
    let global_hits = Arc::new(AtomicUsize::new(0));
    let global_cb = Arc::clone(&global_hits);
    let root =
        div()
            .node_id(NodeId(1))
            .child(input().node_id(NodeId(2)).placeholder("Search").on_input(move |val| {
                if let Ok(mut guard) = last_cb.lock() {
                    val.clone_into(&mut guard);
                }
            }));
    let mut app = AppState::new(root, crate::css::Stylesheet::default());
    app.set_on_key(move |ev| {
        if ev.ctrl && ev.key == KeyCode::Char('f') {
            global_cb.fetch_add(1, Ordering::Relaxed);
            return true;
        }
        false
    });
    app.set_focus(Some(NodeId(2)), true);

    assert!(app.set_preedit("ni".to_owned(), Some((0, 2))));
    assert!(app.insert_text("hello world").needs_redraw);
    assert_eq!(app.node_value(NodeId(2)), Some("hello world"));
    assert!(app.key_backspace().needs_redraw);
    assert_eq!(app.node_value(NodeId(2)), Some("hello worl"));
    let _ = app.key_move_caret(CaretMove::Home, false);
    assert!(app.key_delete().needs_redraw);
    assert_eq!(app.node_value(NodeId(2)), Some("ello worl"));
    let _ = app.select_all();
    assert!(app.insert_text("CPU").needs_redraw);
    assert_eq!(app.node_value(NodeId(2)), Some("CPU"));
    assert_eq!(last.lock().ok().as_deref().map(String::as_str), Some("CPU"));

    assert!(
        app.handle_key_event(
            &KeyEvent::press(KeyCode::Char('f')).with_mods(true, false, false, false)
        )
        .needs_redraw
    );
    assert_eq!(global_hits.load(Ordering::Relaxed), 1);

    let typed = KeyEvent::press(KeyCode::Char('!')).with_text("!");
    assert!(app.handle_key_event(&typed).needs_redraw);
    assert_eq!(app.node_value(NodeId(2)), Some("CPU!"));
}

#[test]
fn activate_node_scroll_node_and_window_actions_target_requested_nodes() {
    let clicked_a = Arc::new(AtomicUsize::new(0));
    let clicked_b = Arc::new(AtomicUsize::new(0));
    let cb_a = Arc::clone(&clicked_a);
    let cb_b = Arc::clone(&clicked_b);
    let root = div()
        .node_id(NodeId(1))
        .child(button("A").node_id(NodeId(2)).on_click(move |_| {
            cb_a.fetch_add(1, Ordering::Relaxed);
        }))
        .child(button("B").node_id(NodeId(3)).window_action(WindowAction::Close).on_click(
            move |_| {
                cb_b.fetch_add(1, Ordering::Relaxed);
            },
        ))
        .child(scroll_view().node_id(NodeId(4)));
    let mut app = AppState::new(root, crate::css::Stylesheet::default());
    app.set_focus(Some(NodeId(2)), true);
    app.set_resolved(
        vec![ResolvedNode {
            id: NodeId(4),
            parent: Some(NodeId(1)),
            bounds: Rect {
                x: 0.0,
                y: 0.0,
                width: 100.0,
                height: 80.0,
            },
            clip_rect: None,
            scroll_offset: [0.0, 0.0],
            content_size: [100.0, 320.0],
            style: ComputedStyle {
                overflow_y: OverflowMode::Scroll,
                ..ComputedStyle::default()
            },
            text: None,
            image: None,
            children: Vec::new(),
        }],
        Vec::new(),
    );

    assert_eq!(app.activate_node(NodeId(3)).clicked, Some(NodeId(3)));
    assert_eq!(clicked_a.load(Ordering::Relaxed), 0);
    assert_eq!(clicked_b.load(Ordering::Relaxed), 1);
    assert_eq!(app.take_window_actions(), vec![WindowAction::Close]);

    let sc = app.scroll_node_by(NodeId(4), 0.0, 64.0);
    assert_eq!(sc.scrolled, Some((NodeId(4), [0.0, 64.0])));
    assert_eq!(app.scroll_offset(NodeId(4)), [0.0, 64.0]);
}

#[test]
fn virtual_rows_integrate_with_runtime_scroll_and_layout() {
    let spec = VirtualRows::new(100, 20.0, 100.0).overscan(1);
    let rows: Vec<Node> = (0..100).map(|i| text(format!("Row {i}")).class("h-5")).collect();
    let root = scroll_view()
        .node_id(NodeId(1))
        .class("overflow-y-scroll h-[100px] w-[200px] flex flex-col")
        .virtual_rows(spec)
        .children(rows);
    let mut app = AppState::new(root, crate::css::Stylesheet::default());
    let dl = app.layout_and_build_display_list(200, 100, 1.0, Color::BLACK);
    assert!(dl.is_ok());
    assert_eq!(app.virtual_slice(NodeId(1)), Some(0..6));

    let res = app.scroll_node_by(NodeId(1), 0.0, 400.0);
    assert_eq!(res.scrolled, Some((NodeId(1), [0.0, 400.0])));
    assert_eq!(app.virtual_slice(NodeId(1)), Some(19..26));

    let win = app.virtual_window(NodeId(1));
    assert!(win.is_some());
    if let Some(w) = win {
        assert!((w.top_spacer - 380.0).abs() < 0.01);
        assert!((w.total_height - 2000.0).abs() < 0.01);
    }
}

#[test]
fn scroll_offsets_stay_unified_and_custom_properties_inherit() {
    let css = r#"
        [data-theme="dark"] { --panel-bg: #112233; }
        .panel { background-color: var(--panel-bg); }
    "#;
    let sheet = match parse_stylesheet(css) {
        Ok(s) => s,
        Err(err) => unreachable!("css failed: {err}"),
    };
    let root = div()
        .node_id(NodeId(1))
        .attr("data-theme", "dark")
        .class("flex flex-col w-[200px] h-[120px]")
        .child(div().node_id(NodeId(2)).class("panel h-[40px] w-[100px]"));
    let mut app = AppState::new(root, sheet);
    let frame = app.render_cpu(200, 120, 1.0, Color::BLACK);
    assert!(frame.is_ok());
    let panel = app.resolved().iter().find(|n| n.id == NodeId(2));
    assert!(panel.is_some());
    if let Some(p) = panel {
        assert_eq!(p.style.background.to_rgba8_straight(), [0x11, 0x22, 0x33, 255]);
    }

    let mut tree = LayoutTree::new();
    let sc_style = ComputedStyle {
        overflow_y: OverflowMode::Scroll,
        height: Some(50.0),
        width: Some(100.0),
        ..ComputedStyle::default()
    };
    let child_style = ComputedStyle {
        height: Some(200.0),
        width: Some(100.0),
        flex_shrink: 0.0,
        ..ComputedStyle::default()
    };
    assert!(tree.insert_leaf(NodeId(11), child_style, None).is_ok());
    assert!(tree.insert_container(NodeId(10), sc_style, &[NodeId(11)]).is_ok());
    assert!(tree.set_root(NodeId(10)).is_ok());
    let mut root2 = scroll_view().node_id(NodeId(10));
    root2.children.push(div().node_id(NodeId(11)));
    let mut app2 = AppState::new(root2, crate::css::Stylesheet::default());
    app2.scroll_offsets.insert(NodeId(10), [0.0, 999.0]);
    let snap = app2.sync_layout_scroll(
        &mut tree,
        Rect {
            x: 0.0,
            y: 0.0,
            width: 100.0,
            height: 50.0,
        },
    );
    assert!(snap.is_ok());
    assert_eq!(app2.scroll_offset(NodeId(10)), [0.0, 150.0]);
}

#[test]
fn layout_scales_without_blowup_for_250_sibling_rows() {
    let rows: Vec<Node> = (0..250)
        .map(|i| {
            div()
                .class("flex flex-row h-6 items-center")
                .child(text(format!("Process {i}")).class("text-xs"))
        })
        .collect();
    let root = scroll_view()
        .class("flex flex-col w-[400px] h-[600px] overflow-y-scroll")
        .children(rows);
    let mut app = AppState::new(root, crate::css::Stylesheet::default());
    let snap = app.layout_frame(400.0, 600.0, 1.0);
    assert!(snap.is_ok());
    assert_eq!(app.resolved().len(), 501);
}

#[test]
fn ensure_display_list_caches_and_invalidates_on_dirty_or_scale_change() {
    let root = div().class("flex flex-col w-[200px] h-[100px]").child(text("Hi"));
    let mut app = AppState::new(root, crate::css::Stylesheet::default());
    assert!(app.ensure_display_list(200, 100, 1.25, Color::BLACK).is_ok());
    let _ = app.take_dirty();
    assert!(app.last_display_list_for(200, 100, 1.25).is_some());
    assert!(app.last_display_list_for(200, 100, 1.5).is_none());
    assert!(app.last_display_list_for(400, 200, 1.25).is_none());
    app.mark_dirty();
    assert!(app.last_display_list_for(200, 100, 1.25).is_none());
}

#[test]
fn pointer_clicks_bubble_to_button_and_respect_pointer_events_and_drag() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    let clicked = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&clicked);
    let btn = div()
        .class("flex w-[120px] h-[40px] items-center justify-center hover:bg-rose-600")
        .on_click(move |_| flag.store(true, Ordering::SeqCst))
        .child(text("Close").class("text-sm pointer-events-none"));
    let root = div()
        .class("flex w-[200px] h-[40px]")
        .window_action(WindowAction::DragWindow)
        .child(btn);
    let mut app = AppState::new(root, crate::css::Stylesheet::default());
    assert!(app.layout_frame(200.0, 40.0, 1.0).is_ok());
    assert!(app.pointer_move(60.0, 20.0).needs_redraw);
    let down = app.pointer_down(60.0, 20.0);
    assert!(down.needs_redraw);
    assert_eq!(app.take_window_actions(), Vec::new());
    let _ = app.pointer_up(60.0, 20.0);
    assert!(clicked.load(Ordering::SeqCst));
    let _ = app.pointer_down(180.0, 20.0);
    assert_eq!(app.take_window_actions(), vec![WindowAction::DragWindow]);
}
