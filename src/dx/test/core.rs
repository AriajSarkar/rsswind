use std::time::{Duration, Instant};

use crate::css::{Stylesheet, parse_stylesheet};
use crate::ir::{
    BorderSide, Borders, ComputedStyle, Diagnostic, DiagnosticSeverity, EdgeSizes, LineStyle,
    NodeId, Rect, ResolvedNode, StackingItem,
};
use crate::ui::{AppState, button, scroll_view};

use super::*;

#[test]
fn hot_reload_debounces_updates_tokens_and_preserves_focus_and_scroll() {
    let initial = "@theme { --color-brand: oklch(0.6 0.2 250); } .btn { padding: 8px; }";
    let updated =
        "@theme { --color-brand: oklch(0.7 0.2 200); --radius-sm: 4px; } .btn { padding: 8px; }";
    let sheet = match parse_stylesheet(initial) {
        Ok(s) => s,
        Err(err) => unreachable!("initial css failed: {err}"),
    };
    let root = scroll_view().node_id(NodeId(1)).child(button("Run").node_id(NodeId(2)));
    let mut app = AppState::new(root, sheet);
    app.set_focus(Some(NodeId(2)), true);
    let sc_style = ComputedStyle {
        overflow_y: crate::ir::OverflowMode::Scroll,
        ..ComputedStyle::default()
    };
    app.set_resolved(
        vec![ResolvedNode {
            id: NodeId(1),
            parent: None,
            bounds: Rect {
                x: 0.0,
                y: 0.0,
                width: 100.0,
                height: 100.0,
            },
            clip_rect: None,
            scroll_offset: [0.0, 0.0],
            content_size: [100.0, 400.0],
            style: sc_style,
            text: None,
            image: None,
            children: vec![NodeId(2)],
        }],
        Vec::new(),
    );
    app.wheel_scroll(10.0, 10.0, 0.0, 120.0);

    let mut reloader = match CssReloader::new(initial, Duration::from_millis(50)) {
        Ok(r) => r,
        Err(err) => unreachable!("reloader init failed: {err}"),
    };
    let t0 = Instant::now();
    reloader.queue_change(t0);
    let early = match reloader.apply_if_ready(t0 + Duration::from_millis(10), updated, &mut app) {
        Ok(v) => v,
        Err(err) => unreachable!("early reload failed: {err}"),
    };
    assert!(early.is_none());

    let diff = match reloader.apply_if_ready(t0 + Duration::from_millis(60), updated, &mut app) {
        Ok(Some(d)) => d,
        other => unreachable!("expected reload diff, got {other:?}"),
    };
    assert_eq!(diff.changed_tokens, vec!["--color-brand"]);
    assert_eq!(diff.added_tokens, vec!["--radius-sm"]);
    assert_eq!(app.focused(), Some(NodeId(2)));
    assert!(app.pseudo_state(NodeId(2)).focus_visible);
    assert_eq!(app.scroll_offset(NodeId(1)), [0.0, 120.0]);
    assert_eq!(app.stylesheet().theme_token("--radius-sm"), Some("4px"));
}

#[test]
fn hot_reload_keeps_previous_stylesheet_on_parse_error() {
    let initial = "@theme { --color-ok: #fff; }";
    let mut app = AppState::new(
        button("Ok").node_id(NodeId(1)),
        match parse_stylesheet(initial) {
            Ok(s) => s,
            Err(err) => unreachable!("parse failed: {err}"),
        },
    );
    let mut reloader = match CssReloader::new(initial, Duration::ZERO) {
        Ok(r) => r,
        Err(err) => unreachable!("init failed: {err}"),
    };
    assert!(reloader.reload_into(".bad { color: ; }", &mut app).is_err());
    assert_eq!(app.stylesheet().theme_token("--color-ok"), Some("#fff"));
}

fn sample_inspector_style() -> ComputedStyle {
    let side = |width| BorderSide {
        width,
        color: crate::ir::Color::BLACK,
        style: LineStyle::Solid,
    };
    ComputedStyle {
        margin: EdgeSizes {
            top: 4.0,
            right: 6.0,
            bottom: 8.0,
            left: 10.0,
        },
        padding: EdgeSizes::all(5.0),
        borders: Borders {
            top: side(2.0),
            right: side(3.0),
            bottom: side(4.0),
            left: side(1.0),
        },
        ..ComputedStyle::default()
    }
}

#[test]
fn inspector_computes_box_model_stacking_overlays_and_diagnostics() {
    let style = sample_inspector_style();
    let node = ResolvedNode {
        id: NodeId(7),
        parent: None,
        bounds: Rect {
            x: 20.0,
            y: 30.0,
            width: 100.0,
            height: 60.0,
        },
        clip_rect: None,
        scroll_offset: [0.0, 0.0],
        content_size: [100.0, 60.0],
        style,
        text: None,
        image: None,
        children: Vec::new(),
    };
    let stacking = vec![StackingItem {
        node_id: NodeId(7),
        z_index: 12,
        creates_context: true,
        paint_order: 3,
        bounds: node.bounds,
        clip_rect: None,
    }];
    let sheet: Stylesheet = match parse_stylesheet(".card { color: red; } .card { color: blue; }") {
        Ok(s) => s,
        Err(err) => unreachable!("parse failed: {err}"),
    };
    let winners = find_cascade_winners(&sheet, &[".card"]);
    let diags = vec![Diagnostic {
        severity: DiagnosticSeverity::Unsupported,
        property: "mix-blend-mode".to_owned(),
        value: "difference".to_owned(),
        message: "not yet implemented".to_owned(),
    }];
    let Some(snap) = inspect_node(&[node], &stacking, NodeId(7), winners, diags) else {
        unreachable!("snapshot missing");
    };
    assert_eq!(
        snap.box_model.margin_rect,
        Rect {
            x: 10.0,
            y: 26.0,
            width: 116.0,
            height: 72.0
        }
    );
    assert_eq!(
        snap.box_model.padding_rect,
        Rect {
            x: 21.0,
            y: 32.0,
            width: 96.0,
            height: 54.0
        }
    );
    assert_eq!(
        snap.box_model.content_rect,
        Rect {
            x: 26.0,
            y: 37.0,
            width: 86.0,
            height: 44.0
        }
    );
    assert_eq!(snap.stacking_z_index, 12);
    assert!(snap.creates_stacking_context);
    assert_eq!(snap.winners.len(), 1);
    assert_eq!(snap.winners[0].value, "blue");
    assert_eq!(snap.diagnostics.len(), 1);
    assert_eq!(overlay_boxes(&snap).len(), 4);
}

#[test]
fn watch_parent_defaults_empty_and_relative_filename_to_dot() {
    use std::path::Path;

    assert_eq!(hot_reload::watch_parent(Path::new("styles.css")), Path::new("."));
    assert_eq!(hot_reload::watch_parent(Path::new("")), Path::new("."));
    assert_eq!(hot_reload::watch_parent(Path::new("dir/styles.css")), Path::new("dir"));
    assert_eq!(hot_reload::watch_parent(Path::new("/abs/styles.css")), Path::new("/abs"));
}

#[test]
fn hot_reload_detects_media_container_layer_only_changes() {
    let initial = "@media (min-width: 800px) { .a { padding: 4px; } }";
    let updated = "@media (min-width: 600px) { .a { padding: 4px; } }";
    let sheet = match parse_stylesheet(initial) {
        Ok(s) => s,
        Err(err) => unreachable!("css failed: {err}"),
    };
    let mut app = AppState::new(button("A").node_id(NodeId(1)), sheet);
    let mut reloader = match CssReloader::new(initial, Duration::ZERO) {
        Ok(r) => r,
        Err(err) => unreachable!("init failed: {err}"),
    };
    let diff = match reloader.reload_into(updated, &mut app) {
        Ok(d) => d,
        Err(err) => unreachable!("reload failed: {err}"),
    };
    assert!(diff.rules_changed);
    assert!(!diff.is_empty());
}

#[test]
fn css_reloader_from_file_tracks_imports_and_inspector_uses_cascade_rules() {
    let dir = std::env::temp_dir().join(format!("rsswind-dx-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    assert!(std::fs::create_dir_all(&dir).is_ok());
    let partial = dir.join("tokens.css");
    let main_css = dir.join("main.css");
    assert!(std::fs::write(&partial, "@theme { --accent: #112233; }").is_ok());
    assert!(
        std::fs::write(
            &main_css,
            "@import \"./tokens.css\";\n@layer base, ui;\n@layer base { .btn { padding: 4px; } }\n@layer ui { .btn { padding: 8px; } }\n",
        )
        .is_ok()
    );
    let mut reloader = match CssReloader::from_file(&main_css, Duration::ZERO) {
        Ok(r) => r,
        Err(err) => unreachable!("from_file failed: {err}"),
    };
    assert!(reloader.sources().len() >= 2);
    let mut app =
        AppState::new(button("Ok").node_id(NodeId(1)).class("btn"), reloader.current().clone());
    let winners = find_cascade_winners(reloader.current(), &[".btn"]);
    let pad = winners.iter().find(|w| w.property == "padding");
    assert_eq!(pad.map(|w| w.value.as_str()), Some("8px"));
    assert_eq!(pad.and_then(|w| w.layer.as_deref()), Some("ui"));
    let live_winners = find_node_cascade_winners(&app, NodeId(1));
    assert!(live_winners.iter().any(|w| w.property == "padding" && w.value == "8px"));

    #[cfg(feature = "shell")]
    {
        let watcher = match StylesheetWatcher::watch(&main_css, Duration::ZERO) {
            Ok(w) => w,
            Err(err) => unreachable!("watch failed: {err}"),
        };
        assert!(watcher.watched_files().len() >= 2);
    }

    assert!(std::fs::write(&partial, "@theme { --accent: #445566; }").is_ok());
    let diff = match reloader.reload_file_into(&mut app) {
        Ok(d) => d,
        Err(err) => unreachable!("reload_file_into failed: {err}"),
    };
    assert_eq!(diff.changed_tokens, vec!["--accent"]);
    assert_eq!(app.stylesheet().theme_token("--accent"), Some("#445566"));
    let _ = std::fs::remove_dir_all(&dir);
}
