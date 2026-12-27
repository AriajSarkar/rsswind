//! Phase 5 regression tests: multiline `textarea` + coalesced undo/redo + `field-sizing`,
//! `Node::virtual_heights` integration, exact `ElementState` sibling/type/empty/placeholder/
//! indeterminate metadata, and CSS `@keyframes` auto-start from `style.animations`.

use crate::css::{Stylesheet, parse_stylesheet};
use crate::ir::{Color, NodeId};

use super::*;

#[test]
fn textarea_multiline_enter_arrows_preferred_col_field_sizing_and_coalesced_undo() {
    let sheet = match parse_stylesheet("textarea { field-sizing: content; }") {
        Ok(s) => s,
        Err(err) => unreachable!("css failed: {err}"),
    };
    let root = div()
        .node_id(NodeId(1))
        .class("flex flex-col w-[240px] h-[160px]")
        .child(textarea().node_id(NodeId(2)).class("w-[200px] text-xs"));
    let mut app = AppState::new(root, sheet);
    app.set_focus(Some(NodeId(2)), true);

    // Type contiguous chars — should coalesce into a single undo snapshot.
    for ch in ['h', 'e', 'l', 'l', 'o'] {
        let ev = KeyEvent::press(KeyCode::Char(ch)).with_text(ch.to_string());
        assert!(app.handle_key_event(&ev).needs_redraw);
    }
    assert_eq!(app.node_value(NodeId(2)), Some("hello"));
    assert!(app.key_undo().needs_redraw);
    assert_eq!(app.node_value(NodeId(2)), Some(""));
    assert!(app.key_redo().needs_redraw);
    assert_eq!(app.node_value(NodeId(2)), Some("hello"));

    // Enter inserts newline in multiline textarea (not submit/blur).
    assert!(app.handle_key_event(&KeyEvent::press(KeyCode::Enter)).needs_redraw);
    assert!(app.insert_text("ab").needs_redraw);
    assert!(app.handle_key_event(&KeyEvent::press(KeyCode::Enter)).needs_redraw);
    assert!(app.insert_text("world").needs_redraw);
    assert_eq!(app.node_value(NodeId(2)), Some("hello\nab\nworld"));

    // ArrowUp through shorter line preserves preferred column on the next ArrowUp.
    assert!(app.handle_key_event(&KeyEvent::press(KeyCode::ArrowUp)).needs_redraw);
    assert!(app.handle_key_event(&KeyEvent::press(KeyCode::ArrowUp)).needs_redraw);
    assert!(app.insert_text("!").needs_redraw);
    assert_eq!(app.node_value(NodeId(2)), Some("hello!\nab\nworld"));

    // field-sizing: content grows min_height for 3 lines.
    assert!(app.layout_frame(240.0, 160.0, 1.0).is_ok());
    let ta = app.resolved().iter().find(|n| n.id == NodeId(2));
    assert!(ta.is_some_and(|n| n.bounds.height >= 36.0));
}

#[test]
fn virtual_heights_integrates_with_runtime_layout_and_scroll_to_index() {
    let heights = VirtualHeights::new(&[20.0, 60.0, 40.0, 80.0, 50.0]).overscan(0);
    let rows: Vec<Node> = [20.0, 60.0, 40.0, 80.0, 50.0]
        .into_iter()
        .enumerate()
        .map(|(i, h)| text(format!("Row {i}")).class(&format!("h-[{h:.0}px] shrink-0")))
        .collect();
    let root = scroll_view()
        .node_id(NodeId(1))
        .class("overflow-y-scroll flex flex-col w-[200px] h-[100px]")
        .virtual_heights(heights)
        .children(rows);
    let mut app = AppState::new(root, Stylesheet::default());
    assert!(app.layout_frame(200.0, 100.0, 1.0).is_ok());
    assert_eq!(app.virtual_slice(NodeId(1)), Some(0..3));
    assert!(app.scroll_to_virtual_index(NodeId(1), 4, ScrollAlign::End).needs_redraw);
    assert!((app.scroll_offset(NodeId(1))[1] - 150.0).abs() < 0.01);
    assert!(app.layout_frame(200.0, 100.0, 1.0).is_ok());
    assert_eq!(app.virtual_slice(NodeId(1)), Some(3..5));
    let win = app.virtual_window(NodeId(1));
    assert!(win.is_some_and(|w| (w.top_spacer - 120.0).abs() < 0.01));
}

#[test]
fn exact_element_state_selectors_and_css_keyframes_animation_start_automatically() {
    let css = "
        .box:nth-child(2) { opacity: 0.4; }
        .box:empty { background-color: #11aa22; }
        .inp:placeholder-shown { background-color: #223344; }
        @keyframes fade { from { opacity: 0.0; } to { opacity: 1.0; } }
        .anim { animation: fade 200ms linear forwards; }
    ";
    let sheet = match parse_stylesheet(css) {
        Ok(s) => s,
        Err(err) => unreachable!("css failed: {err}"),
    };
    let root = div()
        .node_id(NodeId(1))
        .class("flex flex-col w-[200px] h-[120px]")
        .child(text("First").node_id(NodeId(2)))
        .child(div().node_id(NodeId(3)).class("box w-10 h-5"))
        .child(input().node_id(NodeId(4)).placeholder("Search").class("inp w-20 h-6"))
        .child(div().node_id(NodeId(5)).class("anim w-10 h-5"));
    let mut app = AppState::new(root, sheet);
    assert!(app.ensure_display_list(200, 120, 1.0, Color::BLACK).is_ok());

    let b = app.resolved().iter().find(|n| n.id == NodeId(3));
    assert!(b.is_some_and(|n| (n.style.opacity - 0.4).abs() < 0.05));
    assert!(b.is_some_and(|n| n.style.background.to_rgba8_straight() == [0x11, 0xaa, 0x22, 255]));
    let inp = app.resolved().iter().find(|n| n.id == NodeId(4));
    assert!(inp.is_some_and(|n| n.style.background.to_rgba8_straight() == [0x22, 0x33, 0x44, 255]));

    assert!(app.has_active_animations());
    assert!(app.tick_animations(100.0));
    assert!(app.layout_frame(200.0, 120.0, 1.0).is_ok());
    let anim = app.resolved().iter().find(|n| n.id == NodeId(5));
    assert!(anim.is_some_and(|n| (n.style.opacity - 0.5).abs() < 0.1));
}

#[test]
fn visual_bidi_cursor_move_steps_by_grapheme_and_word() {
    let root = div()
        .node_id(NodeId(1))
        .class("flex flex-col w-[240px] h-[60px]")
        .child(input().node_id(NodeId(2)).value("a👍b word").class("w-[200px] h-[28px]"));
    let mut app = AppState::new(root, Stylesheet::default());
    assert!(app.layout_frame(240.0, 60.0, 1.0).is_ok());
    app.set_focus(Some(NodeId(2)), true);
    assert!(app.key_move_caret(CaretMove::Home, false).needs_redraw);
    assert!(app.key_move_caret_visual(true, false, false).needs_redraw);
    assert!(app.key_move_caret_visual(true, false, true).needs_redraw);
    assert!(app.insert_text("X").needs_redraw);
    assert_eq!(app.node_value(NodeId(2)), Some("aXb word"));
}
