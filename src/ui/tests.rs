use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::css::Stylesheet;
use crate::ir::{
    ComputedStyle, CursorKind, NodeId, OverflowMode, Rect, ResolvedNode, StackingItem,
};

use super::*;

fn resolved_node(id: u64, parent: Option<u64>, bounds: Rect, style: ComputedStyle) -> ResolvedNode {
    ResolvedNode {
        id: NodeId(id),
        parent: parent.map(NodeId),
        bounds,
        clip_rect: None,
        scroll_offset: [0.0, 0.0],
        content_size: [bounds.width, bounds.height],
        style,
        text: None,
        image: None,
        children: Vec::new(),
    }
}

#[test]
fn fluent_builder_constructs_tree_and_assigns_ids() {
    let mut tree = div()
        .id("root")
        .class("flex items-center gap-2 group")
        .child(button("Save").id("save").role(Role::Button))
        .child(input().id("search").label("Search"))
        .child(scroll_view().child(text("Hello")));

    let mut next = 0;
    tree.assign_stable_ids(&mut next);
    assert_eq!(tree.node_id, NodeId(1));
    assert!(tree.is_group);
    assert_eq!(tree.classes, vec!["flex", "items-center", "gap-2", "group"]);
    assert_eq!(tree.children.len(), 3);
    assert_eq!(tree.children[0].role, Role::Button);
    assert_eq!(tree.children[1].label.as_deref(), Some("Search"));
    assert_eq!(tree.children[2].children[0].text.as_deref(), Some("Hello"));
}

#[test]
fn virtual_slice_materializes_only_visible_range_for_10k_rows() {
    let spec = VirtualRows::new(10_000, 24.0, 240.0).overscan(2).scroll_offset(2400.0);
    let rows =
        virtual_slice(spec, |idx, y| div().id(format!("row-{idx}")).label(format!("{y:.0}")));
    assert_eq!(spec.visible_range(), 98..112);
    assert_eq!(rows.len(), 14);
    assert_eq!(rows[0].element_id.as_deref(), Some("row-98"));
    assert!((spec.row_offset_y(98) - 2352.0).abs() < f32::EPSILON);
}

#[test]
fn hit_test_picks_topmost_z_order_and_respects_clip_rect() {
    let bounds = Rect {
        x: 0.0,
        y: 0.0,
        width: 100.0,
        height: 100.0,
    };
    let nodes = vec![
        resolved_node(1, None, bounds, ComputedStyle::default()),
        resolved_node(2, Some(1), bounds, ComputedStyle::default()),
    ];
    let stacking = vec![
        StackingItem {
            node_id: NodeId(1),
            z_index: 10,
            creates_context: true,
            paint_order: 2,
            bounds,
            clip_rect: Some(Rect {
                x: 0.0,
                y: 0.0,
                width: 40.0,
                height: 40.0,
            }),
        },
        StackingItem {
            node_id: NodeId(2),
            z_index: 5,
            creates_context: true,
            paint_order: 1,
            bounds,
            clip_rect: None,
        },
    ];
    assert_eq!(hit_test(&nodes, &stacking, 20.0, 20.0), Some(NodeId(1)));
    assert_eq!(hit_test(&nodes, &stacking, 80.0, 80.0), Some(NodeId(2)));
}

fn sample_interaction_layout(btn_style: &ComputedStyle) -> Vec<ResolvedNode> {
    vec![
        resolved_node(
            1,
            None,
            Rect {
                x: 0.0,
                y: 0.0,
                width: 200.0,
                height: 100.0,
            },
            ComputedStyle::default(),
        ),
        resolved_node(
            2,
            Some(1),
            Rect {
                x: 10.0,
                y: 10.0,
                width: 80.0,
                height: 32.0,
            },
            btn_style.clone(),
        ),
        resolved_node(
            3,
            Some(1),
            Rect {
                x: 10.0,
                y: 50.0,
                width: 80.0,
                height: 20.0,
            },
            ComputedStyle::default(),
        ),
    ]
}

#[test]
fn hover_active_focus_group_peer_and_click_dispatch() {
    let clicks = Arc::new(AtomicUsize::new(0));
    let clicks_cb = Arc::clone(&clicks);
    let btn_style = ComputedStyle {
        cursor: CursorKind::Pointer,
        ..ComputedStyle::default()
    };
    let root = div()
        .node_id(NodeId(1))
        .class("group")
        .child(
            button("Trigger")
                .node_id(NodeId(2))
                .class("peer")
                .style(btn_style.clone())
                .on_click(move |_| {
                    clicks_cb.fetch_add(1, Ordering::Relaxed);
                }),
        )
        .child(div().node_id(NodeId(3)));

    let mut app = AppState::new(root, Stylesheet::default());
    app.set_resolved(sample_interaction_layout(&btn_style), Vec::new());

    let mv = app.pointer_move(20.0, 20.0);
    assert!(mv.needs_redraw);
    assert_eq!(mv.cursor, CursorKind::Pointer);
    assert!(app.pseudo_state(NodeId(2)).hovered);
    assert!(app.pseudo_state(NodeId(3)).peer_hovered);

    let root_only = sample_interaction_layout(&btn_style).into_iter().take(1).collect();
    app.set_resolved(root_only, Vec::new());
    app.pointer_move(5.0, 5.0);
    assert!(app.pseudo_state(NodeId(1)).hovered);
    assert!(app.pseudo_state(NodeId(2)).group_hovered);

    app.set_resolved(sample_interaction_layout(&btn_style), Vec::new());
    app.pointer_move(20.0, 20.0);

    let down = app.pointer_down(20.0, 20.0);
    assert!(app.pseudo_state(NodeId(2)).active);
    assert_eq!(down.focus_changed, Some(NodeId(2)));
    assert!(!app.pseudo_state(NodeId(2)).focus_visible);

    let up = app.pointer_up(20.0, 20.0);
    assert_eq!(up.clicked, Some(NodeId(2)));
    assert_eq!(clicks.load(Ordering::Relaxed), 1);
    assert!(!app.pseudo_state(NodeId(2)).active);
}

#[test]
fn tab_cycles_focus_with_wrap_around_and_focus_visible() {
    let root = div()
        .node_id(NodeId(1))
        .child(button("Second").node_id(NodeId(2)).tab_index(2))
        .child(button("Disabled").node_id(NodeId(3)).disabled(true))
        .child(button("First").node_id(NodeId(4)).tab_index(1))
        .child(button("Zero").node_id(NodeId(5)).tab_index(0));
    let mut app = AppState::new(root, Stylesheet::default());

    assert_eq!(app.key_tab(false).focus_changed, Some(NodeId(4)));
    assert!(app.pseudo_state(NodeId(4)).focus_visible);
    assert_eq!(app.key_tab(false).focus_changed, Some(NodeId(2)));
    assert_eq!(app.key_tab(false).focus_changed, Some(NodeId(5)));
    assert_eq!(app.key_tab(false).focus_changed, Some(NodeId(4)));
    assert_eq!(app.key_tab(true).focus_changed, Some(NodeId(5)));
}

#[test]
fn wheel_scroll_clamps_to_content_bounds() {
    let scrolled = Arc::new(AtomicUsize::new(0));
    let cb = Arc::clone(&scrolled);
    let root = scroll_view()
        .node_id(NodeId(1))
        .on_scroll(move |_| {
            cb.fetch_add(1, Ordering::Relaxed);
        })
        .child(div().node_id(NodeId(2)));
    let mut app = AppState::new(root, Stylesheet::default());
    let sc_style = ComputedStyle {
        overflow_y: OverflowMode::Scroll,
        ..ComputedStyle::default()
    };
    let mut sc_node = resolved_node(
        1,
        None,
        Rect {
            x: 0.0,
            y: 0.0,
            width: 100.0,
            height: 100.0,
        },
        sc_style,
    );
    sc_node.content_size = [100.0, 300.0];
    app.set_resolved(
        vec![
            sc_node,
            resolved_node(
                2,
                Some(1),
                Rect {
                    x: 0.0,
                    y: 0.0,
                    width: 100.0,
                    height: 100.0,
                },
                ComputedStyle::default(),
            ),
        ],
        Vec::new(),
    );

    let r1 = app.wheel_scroll(50.0, 50.0, 0.0, 999.0);
    assert_eq!(r1.scrolled, Some((NodeId(1), [0.0, 200.0])));
    let r2 = app.wheel_scroll(50.0, 50.0, 0.0, -999.0);
    assert_eq!(r2.scrolled, Some((NodeId(1), [0.0, 0.0])));
    assert_eq!(scrolled.load(Ordering::Relaxed), 2);
}
