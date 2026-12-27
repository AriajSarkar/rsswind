//! Phase 8A runtime tests: generated pseudo-nodes (`::before`/`::after`/`::marker`),
//! `@starting-style` mount transitions, `input_scroll_x`/textarea scroll, `open:` popover
//! `Escape`/outside-click/modal focus trap, and `checkbox`/`radio`/`progress` `accent-color`.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::css::parse_stylesheet;
use crate::ir::{Color, NodeId, Rect};
use crate::paint::DrawCommand;
use crate::ui::{
    AppState, KeyCode, KeyEvent, button, checkbox, div, element, input, progress, radio, text,
    textarea,
};

#[test]
fn pseudo_before_after_marker_and_starting_style_mount_transition() {
    let css = r#"
        .tag::before { content: "["; }
        .tag::after { content: "]"; }
        li { list-style-type: decimal; }
        .fade {
            opacity: 1;
            transition: opacity 200ms linear;
        }
        @starting-style {
            .fade { opacity: 0; }
        }
    "#;
    let sheet = match parse_stylesheet(css) {
        Ok(s) => s,
        Err(err) => unreachable!("css failed: {err}"),
    };
    let root = div()
        .node_id(NodeId(1))
        .class("flex flex-col w-[240px] h-[160px]")
        .child(text("ok").node_id(NodeId(2)).class("tag"))
        .child(element("li").node_id(NodeId(3)).child(text("first")))
        .child(element("li").node_id(NodeId(4)).child(text("second")))
        .child(div().node_id(NodeId(5)).class("fade w-[40px] h-[20px]"));
    let mut app = AppState::new(root, sheet);
    let _ = app.layout_frame(240.0, 160.0, 1.0);

    let texts: Vec<&str> = app.resolved().iter().filter_map(|n| n.text.as_deref()).collect();
    assert!(texts.contains(&"["), "missing ::before text in {texts:?}");
    assert!(texts.contains(&"]"), "missing ::after text in {texts:?}");
    assert!(texts.contains(&"1. "), "missing decimal ::marker 1 in {texts:?}");
    assert!(texts.contains(&"2. "), "missing decimal ::marker 2 in {texts:?}");

    // Mount transition should start at opacity 0.0 and animate toward 1.0.
    let fade_start = app.resolved().iter().find(|n| n.id == NodeId(5)).map(|n| n.style.opacity);
    assert_eq!(fade_start, Some(0.0));
    assert!(app.has_active_animations());
    assert!(app.tick_animations(100.0));
    let _ = app.layout_frame(240.0, 160.0, 1.0);
    let fade_mid = app
        .resolved()
        .iter()
        .find(|n| n.id == NodeId(5))
        .map_or(0.0, |n| n.style.opacity);
    assert!(fade_mid > 0.2 && fade_mid < 0.85, "expected mid fade opacity, got {fade_mid}");
}

#[test]
fn open_popover_escape_outside_click_and_modal_tab_focus_trap() {
    let closed_hits = Arc::new(AtomicUsize::new(0));
    let c1 = Arc::clone(&closed_hits);
    let root = div()
        .node_id(NodeId(1))
        .class("w-[300px] h-[200px]")
        .child(button("Outside").node_id(NodeId(2)).class("w-[100px] h-[30px]"))
        .child(
            div()
                .node_id(NodeId(3))
                .class("w-[180px] h-[100px]")
                .open(true)
                .modal(true)
                .on_close(move |_| {
                    c1.fetch_add(1, Ordering::SeqCst);
                })
                .child(button("A").node_id(NodeId(4)).class("w-[60px] h-[24px]"))
                .child(button("B").node_id(NodeId(5)).class("w-[60px] h-[24px]")),
        );
    let mut app = AppState::new(root, crate::css::Stylesheet::default());
    let _ = app.layout_frame(300.0, 200.0, 1.0);

    // Tab stays trapped inside modal buttons 4 <-> 5 (never visits button 2!).
    assert_eq!(app.key_tab(false).focus_changed, Some(NodeId(4)));
    assert_eq!(app.key_tab(false).focus_changed, Some(NodeId(5)));
    assert_eq!(app.key_tab(false).focus_changed, Some(NodeId(4)));

    // Escape invokes popover on_close.
    assert!(app.handle_key_event(&KeyEvent::press(KeyCode::Escape)).needs_redraw);
    assert_eq!(closed_hits.load(Ordering::SeqCst), 1);

    // Clicking outside button triggers outside-click dismissal; clicking inside does not.
    let inside = app
        .resolved()
        .iter()
        .find(|n| n.id == NodeId(4))
        .map_or(Rect::ZERO, |n| n.bounds);
    let _ = app.pointer_down(inside.x + 4.0, inside.y + 4.0);
    let _ = app.pointer_up(inside.x + 4.0, inside.y + 4.0);
    assert_eq!(closed_hits.load(Ordering::SeqCst), 1);

    let out = app
        .resolved()
        .iter()
        .find(|n| n.id == NodeId(2))
        .map_or(Rect::ZERO, |n| n.bounds);
    let _ = app.pointer_down(out.x + 4.0, out.y + 4.0);
    let _ = app.pointer_up(out.x + 4.0, out.y + 4.0);
    assert_eq!(closed_hits.load(Ordering::SeqCst), 2);
}

#[test]
fn input_horizontal_scroll_and_textarea_vertical_wheel_scroll() {
    let root = div()
        .node_id(NodeId(1))
        .class("flex flex-col w-[160px] h-[160px]")
        .child(
            input()
                .node_id(NodeId(2))
                .class("w-[80px] h-[28px]")
                .value("abcdefghijklmnopqrstuvwxyz0123456789"),
        )
        .child(
            textarea()
                .node_id(NodeId(3))
                .class("w-[120px] h-[40px]")
                .value("1\n2\n3\n4\n5\n6\n7\n8\n9\n10"),
        );
    let mut app = AppState::new(root, crate::css::Stylesheet::default());
    app.set_focus(Some(NodeId(2)), true);
    let _ = app.layout_and_build_display_list(160, 160, 1.0, Color::TRANSPARENT);
    assert!(app.input_scroll_offset(NodeId(2))[0] > 0.0, "expected input_scroll_x > 0");

    let ta = app
        .resolved()
        .iter()
        .find(|n| n.id == NodeId(3))
        .map_or(Rect::ZERO, |n| n.bounds);
    let res = app.wheel_scroll(ta.x + 10.0, ta.y + 10.0, 0.0, 48.0);
    assert!(res.needs_redraw);
    assert!(app.input_scroll_offset(NodeId(3))[1] > 0.0, "expected textarea scroll_y > 0");
}

#[test]
fn checkbox_radio_and_progress_paint_accent_color_and_respect_appearance_none() {
    let css = r"
        .ctl { accent-color: rgb(255, 0, 128); }
        .bare { appearance: none; accent-color: rgb(255, 0, 128); }
    ";
    let sheet = match parse_stylesheet(css) {
        Ok(s) => s,
        Err(err) => unreachable!("css failed: {err}"),
    };
    let root = div()
        .node_id(NodeId(1))
        .class("flex flex-col w-[200px] h-[160px]")
        .child(checkbox(true).node_id(NodeId(2)).class("ctl w-[20px] h-[20px]"))
        .child(radio(true).node_id(NodeId(3)).class("ctl w-[20px] h-[20px]"))
        .child(progress(0.5, 1.0).node_id(NodeId(4)).class("ctl w-[120px] h-[10px]"))
        .child(checkbox(true).node_id(NodeId(5)).class("bare w-[20px] h-[20px]"));
    let mut app = AppState::new(root, sheet);
    let dl = match app.layout_and_build_display_list(200, 160, 1.0, Color::TRANSPARENT) {
        Ok(d) => d,
        Err(err) => unreachable!("dl failed: {err}"),
    };
    let accent_fills = dl
        .commands
        .iter()
        .filter(|c| matches!(c, DrawCommand::FillRect { color, .. } if color.r > 0.9 && color.b > 0.15 && color.g < 0.05))
        .count();
    // Checkbox fill + Radio inner dot + Progress bar (bare checkbox skipped!).
    assert_eq!(accent_fills, 3);
}
