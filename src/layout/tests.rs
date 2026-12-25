//! Core layout tree, Flex/Grid/Block, zoom, logical edges, and incremental relayout tests.

use std::collections::HashMap;
use std::fmt::Display;

use super::*;
use crate::ir::{BoxSizing, ComputedStyle, DisplayMode, EdgeSizes, FlexDirection, NodeId, Rect};

pub(super) fn ok<T, E: Display>(res: std::result::Result<T, E>) -> T {
    match res {
        Ok(value) => value,
        Err(err) => unreachable!("unexpected error in layout test: {err}"),
    }
}

pub(super) fn some<T>(opt: Option<T>, label: &str) -> T {
    match opt {
        Some(value) => value,
        None => unreachable!("expected Some for {label}"),
    }
}

pub(super) fn node_map(snapshot: &LayoutSnapshot) -> HashMap<NodeId, Rect> {
    snapshot.nodes.iter().map(|n| (n.id, n.bounds)).collect()
}

pub(super) fn leaf_style(width: f32, height: f32) -> ComputedStyle {
    ComputedStyle {
        width: Some(width),
        height: Some(height),
        ..ComputedStyle::default()
    }
}

#[test]
fn flex_text_box_backward_compatible() {
    let layout = ok(FlexTextBox::new("rsswind")
        .container_size(200.0, 64.0)
        .padding(12.0)
        .font_size(16.0)
        .compute());
    assert!((layout.container.width - 200.0).abs() < f32::EPSILON);
    assert!((layout.container.height - 64.0).abs() < f32::EPSILON);
    assert!(layout.text.x >= 12.0);
    assert!(layout.text.y >= 12.0);
    assert!(layout.text.width <= 176.0);
    assert!(matches!(
        FlexTextBox::new("x").container_size(0.0, 40.0).compute(),
        Err(RsswindError::Layout { .. })
    ));
}

#[test]
fn flex_grid_block_and_box_sizing_geometry() {
    let mut tree = LayoutTree::new();
    let vp = Rect {
        x: 0.0,
        y: 0.0,
        width: 320.0,
        height: 240.0,
    };
    let (c1, c2, c3) = (NodeId(1), NodeId(2), NodeId(3));
    for id in [c1, c2, c3] {
        ok(tree.insert_leaf(
            id,
            ComputedStyle {
                height: Some(20.0),
                ..ComputedStyle::default()
            },
            None,
        ));
    }
    ok(tree.insert_container(
        NodeId(10),
        ComputedStyle {
            display: DisplayMode::Grid,
            grid_columns: 3,
            gap: [10.0, 0.0],
            width: Some(320.0),
            ..ComputedStyle::default()
        },
        &[c1, c2, c3],
    ));
    let cb = NodeId(20);
    ok(tree.insert_leaf(
        cb,
        ComputedStyle {
            box_sizing: BoxSizing::ContentBox,
            width: Some(100.0),
            height: Some(40.0),
            padding: EdgeSizes::all(10.0),
            ..ComputedStyle::default()
        },
        None,
    ));
    ok(tree.insert_container(
        NodeId(100),
        ComputedStyle {
            display: DisplayMode::Flex,
            flex_direction: FlexDirection::Column,
            gap: [0.0, 8.0],
            ..ComputedStyle::default()
        },
        &[NodeId(10), cb],
    ));
    ok(tree.set_root(NodeId(100)));

    let snap = ok(tree.compute_layout(vp));
    let map = node_map(&snap);
    assert!((map[&c1].width - 100.0).abs() < 0.5, "c1={:?}", map[&c1]);
    assert!((map[&c2].x - 110.0).abs() < 0.5, "c2={:?}", map[&c2]);
    assert!((map[&c3].x - 220.0).abs() < 0.5, "c3={:?}", map[&c3]);
    assert!((map[&cb].width - 120.0).abs() < 0.5, "cb={:?}", map[&cb]);
    assert!((map[&cb].height - 60.0).abs() < 0.5, "cb={:?}", map[&cb]);
    assert!((map[&cb].y - 28.0).abs() < 0.5, "cb={:?}", map[&cb]);
    let cq = some(tree.container_dimensions(NodeId(10)), "grid container size");
    assert!((cq.width - 320.0).abs() < 0.5);
    assert!((cq.height - 20.0).abs() < 0.5);
}

#[test]
fn logical_edges_and_zoom_scaling() {
    let logical = LogicalEdges {
        block_start: 1.0,
        block_end: 2.0,
        inline_start: 4.0,
        inline_end: 8.0,
    };
    let ltr = resolve_logical_edges(logical, false);
    let rtl = resolve_logical_edges(logical, true);
    assert_eq!((ltr.left, ltr.right), (4.0, 8.0));
    assert_eq!((rtl.left, rtl.right), (8.0, 4.0));

    let mut tree = LayoutTree::new();
    let item = NodeId(1);
    ok(tree.insert_leaf(
        item,
        ComputedStyle {
            width: Some(100.0),
            height: Some(20.0),
            zoom: 1.5,
            ..ComputedStyle::default()
        },
        None,
    ));
    ok(tree.set_root(item));
    let snap = ok(tree.compute_layout(Rect {
        x: 0.0,
        y: 0.0,
        width: 400.0,
        height: 200.0,
    }));
    let map = node_map(&snap);
    assert!((map[&item].width - 150.0).abs() < 0.5, "item={:?}", map[&item]);
    assert!((map[&item].height - 30.0).abs() < 0.5, "item={:?}", map[&item]);
}

#[test]
fn incremental_relayout_single_dirty_row_in_1000_rows() {
    let mut tree = LayoutTree::new();
    let vp = Rect {
        x: 0.0,
        y: 0.0,
        width: 640.0,
        height: 800.0,
    };
    let mut row_ids = Vec::with_capacity(1000);
    for i in 0..1000u64 {
        let id = NodeId(i + 1);
        ok(tree.insert_leaf(
            id,
            ComputedStyle {
                width: Some(640.0),
                ..ComputedStyle::default()
            },
            Some(format!("row-{i}")),
        ));
        row_ids.push(id);
    }
    let root = NodeId(2000);
    ok(tree.insert_container(
        root,
        ComputedStyle {
            display: DisplayMode::Flex,
            flex_direction: FlexDirection::Column,
            ..ComputedStyle::default()
        },
        &row_ids,
    ));
    ok(tree.set_root(root));

    let first = ok(tree.compute_layout(vp));
    assert_eq!(first.stats.total_nodes, 1001);
    assert!(first.stats.measure_calls >= 1000);

    ok(tree.set_text(NodeId(500), Some("row-500-updated".to_owned())));
    let second = ok(tree.compute_layout(vp));
    assert_eq!(second.stats.dirty_nodes_visited, 2);
    assert_eq!(second.stats.reused_nodes, 999);
    assert!(second.stats.measure_calls >= 1 && second.stats.measure_calls <= 4);
}
