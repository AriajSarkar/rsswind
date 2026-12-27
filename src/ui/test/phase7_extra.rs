//! Phase 7B extra runtime tests: mouse selection, `user-select`, `read_only`, `auto_focus`,
//! `focus-within`, `caret-color`, `resize` handle, `transform` keyframes, and `:has()`.

use crate::css::parse_stylesheet;
use crate::ir::{Color, NodeId, Rect, UserSelect};
use crate::paint::DrawCommand;
use crate::ui::{AppState, KeyCode, KeyEvent, button, div, input, text, textarea};

#[test]
fn mouse_caret_drag_dblclick_word_triple_line_and_user_select() {
    let root = div()
        .node_id(NodeId(1))
        .class("flex flex-col w-[260px] h-[160px]")
        .child(
            textarea()
                .node_id(NodeId(2))
                .class("w-[240px] h-[60px]")
                .value("hello world\nsecond line"),
        )
        .child(text("blocked").node_id(NodeId(3)).class("w-[120px] h-[24px]"))
        .child(text("select all").node_id(NodeId(4)).class("w-[120px] h-[24px]"));
    let mut app = AppState::new(root, crate::css::Stylesheet::default());
    let _ = app.layout_frame(260.0, 160.0, 1.0);
    let inp_rect = app.resolved().iter().find(|n| n.id == NodeId(2)).map(|n| n.bounds);
    assert!(inp_rect.is_some());
    let r = inp_rect.unwrap_or(Rect::ZERO);
    let _ = app.pointer_down(r.x + 12.0, r.y + 8.0);
    let _ = app.pointer_up(r.x + 12.0, r.y + 8.0);
    assert_eq!(app.focused(), Some(NodeId(2)));
    let _ = app.pointer_down(r.x + 12.0, r.y + 8.0);
    let _ = app.pointer_up(r.x + 12.0, r.y + 8.0);
    let dbl_sel = app
        .root()
        .children
        .iter()
        .find(|n| n.node_id == NodeId(2))
        .and_then(|n| n.selection);
    assert!(dbl_sel.is_some_and(|(a, b)| a < b), "double-click should select a word");

    let _ = app.pointer_down(r.x + 12.0, r.y + 8.0);
    let _ = app.pointer_up(r.x + 12.0, r.y + 8.0);
    let tpl_sel = app
        .root()
        .children
        .iter()
        .find(|n| n.node_id == NodeId(2))
        .and_then(|n| n.selection);
    assert_eq!(tpl_sel, Some((0, "hello world".len())));

    // `user-select: none` blocks selection, `user-select: all` selects full text.
    let mut rns = app.resolved().to_vec();
    if let Some(n3) = rns.iter_mut().find(|n| n.id == NodeId(3)) {
        n3.style.user_select = UserSelect::None;
    }
    if let Some(n4) = rns.iter_mut().find(|n| n.id == NodeId(4)) {
        n4.style.user_select = UserSelect::All;
    }
    let b3 = rns.iter().find(|n| n.id == NodeId(3)).map_or(Rect::ZERO, |n| n.bounds);
    let b4 = rns.iter().find(|n| n.id == NodeId(4)).map_or(Rect::ZERO, |n| n.bounds);
    app.set_resolved(rns, Vec::new());
    let _ = app.pointer_down(b3.x + 4.0, b3.y + 4.0);
    let _ = app.pointer_up(b3.x + 4.0, b3.y + 4.0);
    let dl_none = match app.layout_and_build_display_list(260, 160, 1.0, Color::TRANSPARENT) {
        Ok(d) => d,
        Err(err) => unreachable!("dl failed: {err}"),
    };
    let sel_bg = Color::from_srgb_u8(59, 130, 246, 96);
    assert!(
        dl_none
            .commands
            .iter()
            .all(|c| !matches!(c, DrawCommand::FillRect { color, .. } if *color == sel_bg))
    );
    let mut rns = app.resolved().to_vec();
    if let Some(n4) = rns.iter_mut().find(|n| n.id == NodeId(4)) {
        n4.style.user_select = UserSelect::All;
    }
    app.set_resolved(rns, Vec::new());
    let _ = app.pointer_down(b4.x + 4.0, b4.y + 4.0);
    let _ = app.pointer_up(b4.x + 4.0, b4.y + 4.0);
    assert!(app.focused().is_none());
    let _ = app.layout_and_build_display_list(260, 160, 1.0, Color::TRANSPARENT);
    assert!(!app.pseudo_state(NodeId(4)).focused);
}

#[test]
fn empty_copy_cut_readonly_autofocus_focus_within_and_disabled_set_root() {
    let root = div()
        .node_id(NodeId(1))
        .child(input().node_id(NodeId(2)).value("abc").auto_focus(true))
        .child(input().node_id(NodeId(3)).value("ro").read_only(true))
        .child(button("B").node_id(NodeId(4)));
    let mut app = AppState::new(root, crate::css::Stylesheet::default());
    assert_eq!(app.focused(), Some(NodeId(2)));
    assert!(app.pseudo_state(NodeId(1)).focus_within);

    assert_eq!(app.clipboard_copy().unwrap_or_default(), "");
    let cut = app.handle_key_event(
        &KeyEvent::press(KeyCode::Char('x')).with_mods(true, false, false, false),
    );
    assert!(!cut.needs_redraw);
    assert_eq!(app.node_value(NodeId(2)), Some("abc"));

    app.set_focus(Some(NodeId(3)), true);
    assert!(!app.insert_text("Z").needs_redraw);
    assert!(!app.set_node_value(NodeId(3), "nope").needs_redraw);
    assert_eq!(app.node_value(NodeId(3)), Some("ro"));
    assert!(app.select_all().needs_redraw);

    app.set_focus(Some(NodeId(4)), true);
    app.set_root(
        div()
            .node_id(NodeId(1))
            .child(input().node_id(NodeId(2)).value("abc").auto_focus(true))
            .child(button("B").node_id(NodeId(4)).disabled(true)),
    );
    assert!(app.focused().is_none());
}

#[test]
fn caret_selection_colors_resize_handle_and_transform_keyframes() {
    let css = r"
        @keyframes pop {
            0% { opacity: 0; transform: scale(0.5); }
            100% { opacity: 1; transform: scale(1); }
        }
        .pop-box {
            animation: pop 200ms cubic-bezier(0.2, 0.8, 0.2, 1) forwards;
            width: 80px;
            height: 40px;
        }
        .styled-inp {
            width: 140px;
            height: 50px;
            caret-color: rgb(255, 0, 0);
            resize: both;
        }
    ";
    let sheet = match parse_stylesheet(css) {
        Ok(s) => s,
        Err(err) => unreachable!("css failed: {err}"),
    };
    let root = div()
        .node_id(NodeId(1))
        .class("flex flex-col w-[200px] h-[160px]")
        .child(div().node_id(NodeId(2)).class("pop-box"))
        .child(textarea().node_id(NodeId(3)).class("styled-inp").value("hi"));
    let mut app = AppState::new(root, sheet);
    app.set_focus(Some(NodeId(3)), true);
    let dl = match app.layout_and_build_display_list(200, 160, 1.0, Color::TRANSPARENT) {
        Ok(d) => d,
        Err(err) => unreachable!("dl failed: {err}"),
    };
    assert!(app.has_active_animations());
    let has_red_caret = dl.commands.iter().any(|c| match c {
        DrawCommand::FillRect {
            rect,
            color,
            ..
        } => (rect.width - 1.5).abs() < 0.05 && color.r > 0.9 && color.g < 0.1,
        _ => false,
    });
    assert!(has_red_caret, "expected red caret-color FillRect in display list");
    assert!(app.tick_animations(100.0));
    let _ = app.layout_frame(200.0, 160.0, 1.0);
    let pop_sx = app
        .resolved()
        .iter()
        .find(|n| n.id == NodeId(2))
        .map_or(0.0, |n| n.style.transform.scale_x);
    assert!(pop_sx > 0.5 && pop_sx <= 1.0, "expected animated scale_x in (0.5, 1], got {pop_sx}");

    let r = app
        .resolved()
        .iter()
        .find(|n| n.id == NodeId(3))
        .map_or(Rect::ZERO, |n| n.bounds);
    let _ = app.pointer_down(r.x + r.width - 3.0, r.y + r.height - 3.0);
    let _ = app.pointer_move(r.x + r.width + 27.0, r.y + r.height + 17.0);
    let _ = app.pointer_up(r.x + r.width + 27.0, r.y + r.height + 17.0);
    let _ = app.layout_frame(200.0, 160.0, 1.0);
    let r2 = app
        .resolved()
        .iter()
        .find(|n| n.id == NodeId(3))
        .map_or(Rect::ZERO, |n| n.bounds);
    assert!(r2.width > r.width + 10.0 && r2.height > r.height + 10.0);
}

#[test]
fn builtin_animate_spin_and_has_descendant_selector_work_live() {
    let css = r"
        .spinner { width: 20px; height: 20px; animation: spin 1s linear infinite; }
        .card:has(.badge) { opacity: 0.75; }
    ";
    let sheet = match parse_stylesheet(css) {
        Ok(s) => s,
        Err(err) => unreachable!("css failed: {err}"),
    };
    let root = div()
        .node_id(NodeId(1))
        .class("flex flex-col w-[200px] h-[100px]")
        .child(div().node_id(NodeId(2)).class("spinner"))
        .child(
            div()
                .node_id(NodeId(3))
                .class("card")
                .child(div().node_id(NodeId(4)).class("badge")),
        )
        .child(div().node_id(NodeId(5)).class("card badge"));
    let mut app = AppState::new(root, sheet);
    let _ = app.layout_frame(200.0, 100.0, 1.0);
    assert!(app.has_active_animations());
    assert!(app.tick_animations(250.0));
    let _ = app.layout_frame(200.0, 100.0, 1.0);
    let deg = app
        .resolved()
        .iter()
        .find(|n| n.id == NodeId(2))
        .map_or(0.0, |n| n.style.transform.rotate_deg);
    assert!(deg > 45.0 && deg < 135.0, "expected quarter spin around 90deg, got {deg}");
    let op_with_child = app.resolved().iter().find(|n| n.id == NodeId(3)).map(|n| n.style.opacity);
    let op_self_only = app.resolved().iter().find(|n| n.id == NodeId(5)).map(|n| n.style.opacity);
    assert_eq!(op_with_child, Some(0.75));
    assert_eq!(op_self_only, Some(1.0));
}
