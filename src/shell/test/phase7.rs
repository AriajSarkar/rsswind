//! Phase 7B shell tests: `Ime::Disabled` redraw and AccessKit `TextSelection`/`Mixed`/flags.

use crate::ir::{ComputedStyle, NodeId, Rect, ResolvedNode};
#[cfg(feature = "shell")]
use crate::ui::AppState;
use crate::ui::{button, div, input};

use super::*;

#[cfg(feature = "shell")]
#[test]
fn ime_disabled_returns_redraw_when_clearing_active_preedit() {
    use winit::event::Ime;

    let root = div().node_id(NodeId(1)).child(input().node_id(NodeId(2)));
    let mut app = AppState::new(root, crate::css::Stylesheet::default());
    let mut state = WindowState::from_config(&WindowConfig::default());
    app.set_focus(Some(NodeId(2)), true);
    assert!(input_map::handle_ime_event(
        Ime::Preedit("a".to_owned(), Some((0, 1))),
        &mut app,
        &mut state,
    ));
    assert!(input_map::handle_ime_event(Ime::Disabled, &mut app, &mut state));
    assert!(!input_map::handle_ime_event(Ime::Disabled, &mut app, &mut state));
}

#[cfg(feature = "shell")]
#[test]
fn accesskit_exports_text_selection_mixed_indeterminate_and_flags() {
    let mut inp = input()
        .node_id(NodeId(2))
        .value("héllo")
        .required(true)
        .invalid(true)
        .read_only(true);
    inp.caret = "héllo".len();
    inp.selection = Some((0, "hé".len()));
    let chk = button("All").node_id(NodeId(3)).indeterminate(true);
    let root = div().node_id(NodeId(1)).child(inp).child(chk);
    let resolved = vec![ResolvedNode {
        id: NodeId(2),
        parent: Some(NodeId(1)),
        bounds: Rect {
            x: 0.0,
            y: 0.0,
            width: 120.0,
            height: 28.0,
        },
        clip_rect: None,
        scroll_offset: [0.0, 0.0],
        content_size: [120.0, 28.0],
        style: ComputedStyle::default(),
        text: None,
        image: None,
        children: Vec::new(),
    }];
    let tree = build_a11y_tree(&root, &resolved, Some(NodeId(2)));
    let update = to_accesskit_update(&tree);
    let inp_ak = update.nodes.iter().find(|(id, _)| *id == accesskit::NodeId(2)).map(|(_, n)| n);
    let Some(inp_ak) = inp_ak else {
        unreachable!("input node missing from accesskit update");
    };
    assert!(inp_ak.is_required());
    assert!(inp_ak.is_read_only());
    assert_eq!(inp_ak.invalid(), Some(accesskit::Invalid::True));
    let sel = inp_ak.text_selection();
    assert!(sel.is_some());
    if let Some(s) = sel {
        // UTF-8 "hé" is 2 chars (3 bytes), "héllo" is 5 chars.
        assert_eq!(s.anchor.character_index, 2);
        assert_eq!(s.focus.character_index, 5);
        assert!(
            update
                .nodes
                .iter()
                .any(|(id, n)| *id == s.focus.node && n.role() == accesskit::Role::TextRun),
            "TextSelection must reference a Role::TextRun node"
        );
    }
    let chk_ak = update.nodes.iter().find(|(id, _)| *id == accesskit::NodeId(3)).map(|(_, n)| n);
    assert_eq!(chk_ak.and_then(accesskit::Node::toggled), Some(accesskit::Toggled::Mixed));
}
