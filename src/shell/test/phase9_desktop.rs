//! Phase 9 shell desktop primitive tests: live regions, tooltip role, IME gate, clipboard, multi-window.

use crate::css::Stylesheet;
use crate::ir::{NodeId, Rect};
use crate::shell::{
    A11yLive, ClipboardHandle, WindowConfig, WindowState, attach_live_announcement,
    build_a11y_tree, to_accesskit_role, to_accesskit_update, window_attributes_for_accesskit,
};
use crate::ui::{AppState, Role, ToastKind, div};

#[test]
fn tooltip_role_and_polite_live_announcement_map_to_accesskit() {
    assert_eq!(to_accesskit_role(Role::Tooltip), accesskit::Role::Tooltip);

    let root = div().node_id(NodeId(1)).role(Role::Window);
    let mut app = AppState::new(root, Stylesheet::default());
    let _ = app.push_toast("Saved", Some("config.toml".to_owned()), ToastKind::Success, None);
    let mut tree = build_a11y_tree(app.root(), app.resolved(), app.focused());
    attach_live_announcement(&mut tree, app.toast_live_announcement());
    let live_node = tree.nodes.iter().find(|n| n.live == Some(A11yLive::Polite));
    assert!(live_node.is_some());
    assert_eq!(live_node.and_then(|n| n.name.as_deref()), Some("Saved: config.toml"));

    let update = to_accesskit_update(&tree);
    let has_ak_live = update
        .nodes
        .iter()
        .any(|(_, node)| node.live() == Some(accesskit::Live::Polite));
    assert!(has_ak_live);
}

#[test]
fn ime_allowed_tracks_focus_and_clears_preedit_when_disallowed() {
    let mut state = WindowState::from_config(&WindowConfig::default());
    assert!(!state.ime_allowed);
    assert!(!state.set_ime_allowed(false));
    assert!(state.set_ime_allowed(true));
    assert!(!state.set_ime_allowed(true));
    state.set_ime_enabled(true);
    state.handle_ime_preedit("かな".to_owned(), Some((0, 6)));
    assert!(state.ime_preedit.is_some());

    assert!(state.set_ime_allowed(false));
    assert!(!state.ime_enabled);
    assert!(state.ime_preedit.is_none());
    let _ = state.set_ime_cursor_area(Some(Rect {
        x: 10.0,
        y: 20.0,
        width: 2.0,
        height: 18.0,
    }));
}

#[test]
fn clipboard_handle_and_hidden_accesskit_window_attrs_are_safe() {
    let handle = ClipboardHandle::new();
    let dbg = format!("{handle:?}");
    assert!(dbg.contains("ClipboardHandle"));

    let attrs = window_attributes_for_accesskit("rsswind", 800.0, 600.0);
    assert!(!attrs.visible);
    assert_eq!(attrs.title, "rsswind");
}
