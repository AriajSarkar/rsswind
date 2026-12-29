//! Phase 9 desktop primitive tests: context menus, tooltips, toasts, `DnD`, data grid, IME, textarea.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::css::Stylesheet;
use crate::ir::{Color, ComputedStyle, NodeId, Rect, ResolvedNode, TextStyle};
use crate::paint::DrawCommand;
use crate::ui::{
    AppState, ContextMenuItem, DataGridState, KeyCode, KeyEvent, Role, ToastKind, VirtualRows,
    button, div, textarea,
};

fn resolved_box(id: NodeId, x: f32, y: f32, w: f32, h: f32) -> ResolvedNode {
    ResolvedNode {
        id,
        bounds: Rect {
            x,
            y,
            width: w,
            height: h,
        },
        clip_rect: None,
        style: ComputedStyle::default(),
        text: None,
        image: None,
        scroll_offset: [0.0, 0.0],
        content_size: [w, h],
        parent: None,
        children: Vec::new(),
    }
}

#[test]
fn context_menu_keyboard_skip_disabled_viewport_clamp_and_outside_dismiss() {
    let picked = Arc::new(Mutex::new(Vec::new()));
    let picked_cb = Arc::clone(&picked);
    let mut app = AppState::new(div().node_id(NodeId(1)), Stylesheet::default());
    app.set_prefers_dark(true);
    let items = vec![
        ContextMenuItem::new(NodeId(10), "Open"),
        ContextMenuItem::new(NodeId(11), "Disabled").disabled(true),
        ContextMenuItem::new(NodeId(12), "Delete").shortcut("Del").on_select(move |id| {
            if let Ok(mut g) = picked_cb.lock() {
                g.push(id);
            }
        }),
    ];
    app.open_context_menu(1260.0, 710.0, items);
    let bounds = app.context_menu().bounds();
    assert!(bounds.x + bounds.width <= 1280.0);
    assert!(bounds.y + bounds.height <= 720.0);
    assert_eq!(app.context_menu().active_index, Some(0));

    let menu_node = app.context_menu().to_node();
    assert!(matches!(menu_node.as_ref().map(|n| n.role), Some(Role::Menu)));

    let _ = app.handle_key_event(&KeyEvent::press(KeyCode::ArrowDown));
    assert_eq!(app.context_menu().active_index, Some(2));
    let _ = app.handle_key_event(&KeyEvent::press(KeyCode::Enter));
    assert!(!app.context_menu().open);
    assert_eq!(picked.lock().ok().as_deref().map(Vec::as_slice), Some(&[NodeId(12)][..]));

    // Outside click dismisses menu; Escape closes too.
    app.open_context_menu(20.0, 20.0, vec![ContextMenuItem::new(NodeId(20), "Copy")]);
    assert!(app.pointer_down(900.0, 500.0).needs_redraw);
    assert!(!app.context_menu().open);

    app.open_context_menu(20.0, 20.0, vec![ContextMenuItem::new(NodeId(21), "Paste")]);
    assert!(app.handle_key_event(&KeyEvent::press(KeyCode::Escape)).needs_redraw);
    assert!(!app.context_menu().open);
}

#[test]
fn tooltip_delay_reveal_viewport_flip_and_dismiss() {
    let root = div()
        .node_id(NodeId(1))
        .child(button("Help").node_id(NodeId(2)).tooltip("Helpful hint"));
    let mut app = AppState::new(root, Stylesheet::default());
    app.set_resolved(
        vec![
            resolved_box(NodeId(1), 0.0, 0.0, 400.0, 300.0),
            resolved_box(NodeId(2), 10.0, 10.0, 80.0, 30.0),
        ],
        Vec::new(),
    );
    let _ = app.pointer_move(20.0, 20.0);
    assert!(!app.tooltip().visible);
    let deadline = app.next_overlay_deadline();
    assert!(deadline.is_some());
    if let Some(at) = deadline {
        if let Some(before) = at.checked_sub(Duration::from_millis(10)) {
            assert!(!app.tick_overlays(before));
        }
        assert!(app.tick_overlays(at));
    }
    assert!(app.tooltip().visible);
    let rect = app.tooltip().bounds([120.0, 30.0]);
    assert!(rect.is_some_and(|r| r.x + r.width <= 120.0 && r.y >= 0.0));
    let _ = app.pointer_leave();
    assert!(!app.tooltip().visible);
}

#[test]
fn toast_queue_caps_entries_expires_by_ttl_and_tracks_live_announcement() {
    let mut app = AppState::new(div().node_id(NodeId(1)), Stylesheet::default());
    let mut last_id = 0;
    for i in 0..7 {
        last_id = app.push_toast(
            format!("Toast {i}"),
            Some("detail".to_owned()),
            ToastKind::Info,
            Some(Duration::from_millis(50)),
        );
    }
    assert_eq!(app.toasts().len(), 5);
    assert_eq!(app.toast_live_announcement(), Some("Toast 6: detail"));
    assert!(app.dismiss_toast(last_id));
    assert_eq!(app.toasts().len(), 4);
    let exp = app.next_overlay_deadline();
    assert!(exp.is_some());
    if let Some(at) = exp {
        assert!(app.tick_overlays(at + Duration::from_millis(5)));
    }
    assert!(app.toasts().is_empty());
    assert_eq!(app.toast_live_announcement(), None);
}

#[test]
fn internal_dnd_threshold_drop_escape_cancel_and_file_drop_routing() {
    let dropped = Arc::new(Mutex::new(Vec::new()));
    let dropped_cb = Arc::clone(&dropped);
    let file_events = Arc::new(Mutex::new(Vec::new()));
    let file_cb = Arc::clone(&file_events);

    let root = div()
        .node_id(NodeId(1))
        .on_file_drop(move |paths| {
            if let Ok(mut g) = file_cb.lock() {
                g.extend(paths.iter().cloned());
            }
        })
        .child(div().node_id(NodeId(2)).draggable("row:42"))
        .child(div().node_id(NodeId(3)).on_drop(move |src, payload| {
            if let Ok(mut g) = dropped_cb.lock() {
                g.push((src, payload.to_owned()));
            }
        }));
    let mut app = AppState::new(root, Stylesheet::default());
    app.set_resolved(
        vec![
            resolved_box(NodeId(1), 0.0, 0.0, 400.0, 200.0),
            resolved_box(NodeId(2), 10.0, 10.0, 80.0, 40.0),
            resolved_box(NodeId(3), 150.0, 10.0, 120.0, 60.0),
        ],
        Vec::new(),
    );

    // Below threshold stays inactive (normal click preserved).
    let _ = app.pointer_down(20.0, 20.0);
    let _ = app.pointer_move(21.0, 21.0);
    assert!(app.active_drag().is_none());

    // Crossing threshold tracks drop target and fires on_drop on release.
    let _ = app.pointer_move(180.0, 30.0);
    assert_eq!(app.active_drag(), Some((NodeId(2), "row:42")));
    assert_eq!(app.active_drop_target(), Some(NodeId(3)));
    let _ = app.pointer_up(180.0, 30.0);
    assert!(app.active_drag().is_none());
    assert_eq!(
        dropped.lock().ok().as_deref().map(Vec::as_slice),
        Some(&[(NodeId(2), "row:42".to_owned())][..])
    );

    // Escape cancels an active drag without firing on_drop.
    let _ = app.pointer_down(20.0, 20.0);
    let _ = app.pointer_move(180.0, 30.0);
    assert!(app.active_drag().is_some());
    let _ = app.handle_key_event(&KeyEvent::press(KeyCode::Escape));
    assert!(app.active_drag().is_none());
    assert_eq!(dropped.lock().ok().map(|g| g.len()), Some(1));

    // External OS file hover/cancel/drop.
    let p = PathBuf::from("report.csv");
    assert!(app.file_hovered(p.clone()).needs_redraw);
    assert_eq!(app.hovered_files(), std::slice::from_ref(&p));
    assert!(app.file_hover_cancelled().needs_redraw);
    assert_eq!(app.hovered_files(), &[] as &[PathBuf]);
    assert!(app.file_dropped(p.clone()).needs_redraw);
    assert_eq!(file_events.lock().ok().as_deref().map(Vec::as_slice), Some(&[p][..]));
}

#[test]
fn data_grid_10k_rows_keyboard_nav_selection_and_scroll_sync() {
    let rows = VirtualRows::new(10_000, 24.0, 240.0);
    let root = div().node_id(NodeId(1)).virtual_rows(rows);
    let mut app = AppState::new(root, Stylesheet::default());
    app.set_resolved(vec![resolved_box(NodeId(1), 0.0, 0.0, 600.0, 240.0)], Vec::new());

    let mut grid = DataGridState::new(10_000, 5, 10);
    assert_eq!(grid.handle_key(&KeyEvent::press(KeyCode::ArrowDown)), Some((1, 0)));
    assert_eq!(grid.handle_key(&KeyEvent::press(KeyCode::ArrowRight)), Some((1, 1)));
    assert_eq!(
        grid.handle_key(&KeyEvent::press(KeyCode::PageDown).with_mods(false, true, false, false)),
        Some((11, 1))
    );
    assert_eq!(grid.selected_rows().len(), 11);
    let scrolled = app.sync_grid_scroll(NodeId(1), &grid);
    assert!(scrolled.is_some_and(|y| y > 0.0));

    assert_eq!(grid.handle_key(&KeyEvent::press(KeyCode::End)), Some((9_999, 1)));
    let bottom = app.sync_grid_scroll(NodeId(1), &grid);
    assert_eq!(bottom, Some(10_000.0 * 24.0 - 240.0));

    assert_eq!(
        grid.handle_key(&KeyEvent::press(KeyCode::Home).with_mods(true, false, false, false)),
        Some((0, 0))
    );
    assert_eq!(app.sync_grid_scroll(NodeId(1), &grid), Some(0.0));
}

#[test]
fn ime_preedit_draws_underline_and_wrapped_textarea_scrolls_past_line_count() {
    let long_wrapped = "supercalifragilisticexpialidocious ".repeat(18);
    let root = div().node_id(NodeId(1)).child(
        textarea()
            .node_id(NodeId(2))
            .value(long_wrapped)
            .class("w-[120px] h-[60px] p-1"),
    );
    let mut app = AppState::new(root, Stylesheet::default());
    app.set_focus(Some(NodeId(2)), true);
    assert!(app.set_preedit("かんじ".to_owned(), Some((0, "かんじ".len()))));
    let dl = app.ensure_display_list(300, 200, 1.0, Color::TRANSPARENT);
    assert!(dl.is_ok());
    if let Ok(list) = dl {
        // Preedit underline is emitted as a thin FillRect (<= 2.5px tall), not a full-line sel box.
        let has_underline = list.commands.iter().any(|cmd| {
            matches!(cmd, DrawCommand::FillRect { rect, .. } if rect.height > 0.5 && rect.height <= 2.6 && rect.width > 2.0)
        });
        assert!(has_underline);
    }
    let _ = app.set_preedit(String::new(), None);
    let res = app.wheel_scroll(30.0, 30.0, 0.0, 64.0);
    assert!(res.needs_redraw);
    assert!(app.input_scroll_offset(NodeId(2))[1] > 0.0);

    // Ensure OS pref setters trigger dirty/invalidation.
    let _ = app.take_dirty();
    app.set_prefers_dark(true);
    app.set_prefers_reduced_motion(true);
    app.set_forced_colors(true);
    assert!(app.is_dirty());
    assert!(app.media_env().prefers_dark);
    assert!(app.media_env().prefers_reduced_motion);
    assert!(app.forced_colors());
    let _ = Instant::now();
    let _ = TextStyle::default();
}
