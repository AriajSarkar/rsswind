//! Phase 8A shell tests: `Radio` and `ProgressIndicator` AccessKit roles and numeric values.

use crate::ir::{ComputedStyle, NodeId, Rect, ResolvedNode};
use crate::ui::{checkbox, div, progress, radio};

use super::*;

#[test]
fn accesskit_exports_radio_checkbox_and_progress_numeric_values() {
    let root = div()
        .node_id(NodeId(1))
        .child(checkbox(true).node_id(NodeId(2)).label("Confirm"))
        .child(radio(false).node_id(NodeId(3)).label("Dark"))
        .child(progress(42.0, 100.0).node_id(NodeId(4)).label("Loading"));
    let resolved = vec![ResolvedNode {
        id: NodeId(4),
        parent: Some(NodeId(1)),
        bounds: Rect {
            x: 0.0,
            y: 0.0,
            width: 100.0,
            height: 8.0,
        },
        clip_rect: None,
        scroll_offset: [0.0, 0.0],
        content_size: [100.0, 8.0],
        style: ComputedStyle::default(),
        text: None,
        image: None,
        children: Vec::new(),
    }];
    let tree = build_a11y_tree(&root, &resolved, Some(NodeId(2)));
    let update = to_accesskit_update(&tree);
    let chk = update.nodes.iter().find(|(id, _)| *id == accesskit::NodeId(2)).map(|(_, n)| n);
    let rad = update.nodes.iter().find(|(id, _)| *id == accesskit::NodeId(3)).map(|(_, n)| n);
    let prog = update.nodes.iter().find(|(id, _)| *id == accesskit::NodeId(4)).map(|(_, n)| n);
    assert_eq!(chk.map(accesskit::Node::role), Some(accesskit::Role::CheckBox));
    assert_eq!(chk.and_then(accesskit::Node::toggled), Some(accesskit::Toggled::True));
    assert_eq!(rad.map(accesskit::Node::role), Some(accesskit::Role::RadioButton));
    assert_eq!(rad.and_then(accesskit::Node::toggled), Some(accesskit::Toggled::False));
    assert_eq!(prog.map(accesskit::Node::role), Some(accesskit::Role::ProgressIndicator));
    assert_eq!(prog.and_then(accesskit::Node::numeric_value), Some(42.0));
    assert_eq!(prog.and_then(accesskit::Node::max_numeric_value), Some(100.0));
}
