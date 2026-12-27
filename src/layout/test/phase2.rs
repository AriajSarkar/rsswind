//! Phase 2 regression tests for `margin: auto`, grid tracks/spans, and flex align/order/basis.

use super::tests::{leaf_style, ok, some};
use super::*;
use crate::ir::{
    AlignMode, ComputedStyle, DisplayMode, FlexDirection, GridSpan, GridTrack, JustifyMode, NodeId,
    Rect,
};

#[test]
fn margin_auto_centers_block_and_pushes_flex_item() {
    let mut tree = LayoutTree::new();
    let centered = NodeId(2);
    ok(tree.insert_leaf(
        centered,
        ComputedStyle {
            width: Some(100.0),
            height: Some(20.0),
            margin_auto: [false, true, false, true],
            ..ComputedStyle::default()
        },
        None,
    ));
    let root = NodeId(1);
    ok(tree.insert_container(
        root,
        ComputedStyle {
            display: DisplayMode::Block,
            width: Some(300.0),
            height: Some(40.0),
            ..ComputedStyle::default()
        },
        &[centered],
    ));
    ok(tree.set_root(root));
    let snap = ok(tree.compute_layout(Rect {
        x: 0.0,
        y: 0.0,
        width: 300.0,
        height: 40.0,
    }));
    let c = some(snap.nodes.iter().find(|n| n.id == centered), "centered");
    assert!((c.bounds.x - 100.0).abs() < 0.5, "c={:?}", c.bounds);

    let mut ftree = LayoutTree::new();
    let (left, right, froot) = (NodeId(10), NodeId(11), NodeId(12));
    ok(ftree.insert_leaf(left, leaf_style(40.0, 20.0), None));
    ok(ftree.insert_leaf(
        right,
        ComputedStyle {
            width: Some(50.0),
            height: Some(20.0),
            margin_auto: [false, false, false, true],
            ..ComputedStyle::default()
        },
        None,
    ));
    ok(ftree.insert_container(
        froot,
        ComputedStyle {
            display: DisplayMode::Flex,
            flex_direction: FlexDirection::Row,
            width: Some(200.0),
            height: Some(20.0),
            ..ComputedStyle::default()
        },
        &[left, right],
    ));
    ok(ftree.set_root(froot));
    let fsnap = ok(ftree.compute_layout(Rect {
        x: 0.0,
        y: 0.0,
        width: 200.0,
        height: 20.0,
    }));
    let r = some(fsnap.nodes.iter().find(|n| n.id == right), "right");
    assert!((r.bounds.x - 150.0).abs() < 0.5, "r={:?}", r.bounds);
}

#[test]
fn grid_tracks_and_spans() {
    let mut gtree = LayoutTree::new();
    let (a, b, c, root) = (NodeId(1), NodeId(2), NodeId(3), NodeId(10));
    ok(gtree.insert_leaf(
        a,
        ComputedStyle {
            grid_column: GridSpan {
                start: Some(1),
                end: None,
                span: Some(2),
            },
            height: Some(20.0),
            ..ComputedStyle::default()
        },
        None,
    ));
    ok(gtree.insert_leaf(
        b,
        ComputedStyle {
            height: Some(20.0),
            ..ComputedStyle::default()
        },
        None,
    ));
    ok(gtree.insert_leaf(
        c,
        ComputedStyle {
            height: Some(20.0),
            justify_self: Some(AlignMode::End),
            ..ComputedStyle::default()
        },
        None,
    ));
    ok(gtree.insert_container(
        root,
        ComputedStyle {
            display: DisplayMode::Grid,
            width: Some(300.0),
            grid_tracks_cols: vec![GridTrack::Px(100.0), GridTrack::Fr(1.0), GridTrack::Fr(1.0)],
            grid_tracks_rows: vec![GridTrack::Px(30.0), GridTrack::Px(40.0)],
            ..ComputedStyle::default()
        },
        &[a, b, c],
    ));
    ok(gtree.set_root(root));
    let gsnap = ok(gtree.compute_layout(Rect {
        x: 0.0,
        y: 0.0,
        width: 300.0,
        height: 200.0,
    }));
    let na = some(gsnap.nodes.iter().find(|n| n.id == a), "grid a");
    let nb = some(gsnap.nodes.iter().find(|n| n.id == b), "grid b");
    assert!((na.bounds.width - 200.0).abs() < 0.5, "na={:?}", na.bounds);
    assert!((nb.bounds.x - 200.0).abs() < 0.5, "nb={:?}", nb.bounds);
    assert!((nb.bounds.width - 100.0).abs() < 0.5, "nb={:?}", nb.bounds);
}

#[test]
fn flex_order_basis_and_align_self() {
    let mut ftree = LayoutTree::new();
    let (first, second, froot) = (NodeId(21), NodeId(22), NodeId(20));
    ok(ftree.insert_leaf(
        first,
        ComputedStyle {
            order: 2,
            flex_basis: Some(80.0),
            height: Some(10.0),
            align_self: Some(AlignMode::End),
            ..ComputedStyle::default()
        },
        None,
    ));
    ok(ftree.insert_leaf(
        second,
        ComputedStyle {
            order: 1,
            flex_basis_pct: Some(0.25),
            height: Some(10.0),
            ..ComputedStyle::default()
        },
        None,
    ));
    ok(ftree.insert_container(
        froot,
        ComputedStyle {
            display: DisplayMode::Flex,
            flex_direction: FlexDirection::Row,
            flex_wrap_reverse: false,
            align_content: Some(JustifyMode::Start),
            width: Some(200.0),
            height: Some(50.0),
            ..ComputedStyle::default()
        },
        &[first, second],
    ));
    ok(ftree.set_root(froot));
    let fsnap = ok(ftree.compute_layout(Rect {
        x: 0.0,
        y: 0.0,
        width: 200.0,
        height: 50.0,
    }));
    let nf = some(fsnap.nodes.iter().find(|n| n.id == first), "first");
    let ns = some(fsnap.nodes.iter().find(|n| n.id == second), "second");
    assert!(ns.bounds.x < nf.bounds.x, "order failed: ns={:?} nf={:?}", ns.bounds, nf.bounds);
    assert!((ns.bounds.width - 50.0).abs() < 0.5);
    assert!((nf.bounds.y - 40.0).abs() < 0.5, "align-self failed: {:?}", nf.bounds);
}
