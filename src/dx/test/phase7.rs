//! Phase 7B inspector tests: specificity, `!important` reverse layers, and live pseudo-state.

use crate::css::parse_stylesheet;
use crate::ir::{ComputedStyle, NodeId, Rect, ResolvedNode};
use crate::ui::AppState;

use super::inspector::{find_cascade_winners, find_node_cascade_winners};

#[test]
fn inspector_respects_specificity_important_layers_and_live_pseudo_state() {
    let css = r"
        @layer base, ui;
        @layer base { .card { color: green !important; } }
        @layer ui { .card { color: yellow !important; } #hero { color: purple; } }
        .card:hover { background-color: rgb(10, 20, 30); }
        .card { background-color: rgb(0, 0, 0); }
    ";
    let sheet = match parse_stylesheet(css) {
        Ok(s) => s,
        Err(err) => unreachable!("css failed: {err}"),
    };
    let winners = find_cascade_winners(&sheet, &[".card", "#hero"]);
    let color = winners.iter().find(|w| w.property == "color");
    assert_eq!(color.map(|w| w.value.as_str()), Some("green"));
    assert_eq!(color.and_then(|w| w.layer.as_deref()), Some("base"));

    let root = crate::ui::div().node_id(NodeId(1)).class("card").id("hero");
    let mut app = AppState::new(root, sheet);
    app.set_resolved(
        vec![ResolvedNode {
            id: NodeId(1),
            parent: None,
            bounds: Rect {
                x: 0.0,
                y: 0.0,
                width: 100.0,
                height: 40.0,
            },
            clip_rect: None,
            scroll_offset: [0.0, 0.0],
            content_size: [100.0, 40.0],
            style: ComputedStyle::default(),
            text: None,
            image: None,
            children: Vec::new(),
        }],
        Vec::new(),
    );
    let _ = app.pointer_move(10.0, 10.0);
    let live = find_node_cascade_winners(&app, NodeId(1));
    assert!(
        live.iter()
            .any(|w| w.property == "background-color" && w.value == "rgb(10, 20, 30)")
    );
}
