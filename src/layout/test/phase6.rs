//! Phase 6A tests for `subgrid` (columns, rows, nested), intrinsic `min-*`/`max-*` limits, and
//! `AlignMode::LastBaseline` multi-line row alignment.

use super::tests::{ok, some};
use super::*;
use crate::ir::{
    AlignMode, ComputedStyle, DisplayMode, FlexDirection, GridSpan, GridTrack, IntrinsicSize,
    NodeId, Rect, TextStyle,
};

#[test]
fn subgrid_columns_rows_and_nested_align_to_parent_tracks() {
    let mut tree = LayoutTree::new();
    let (a, b, deep, sub2, sub1, root) =
        (NodeId(1), NodeId(2), NodeId(3), NodeId(4), NodeId(5), NodeId(10));
    let stretch_leaf = ComputedStyle::default();
    ok(tree.insert_leaf(a, stretch_leaf.clone(), None));
    ok(tree.insert_leaf(b, stretch_leaf.clone(), None));
    ok(tree.insert_leaf(deep, stretch_leaf, None));
    ok(tree.insert_container(
        sub2,
        ComputedStyle {
            display: DisplayMode::Grid,
            grid_subgrid_cols: true,
            grid_subgrid_rows: true,
            grid_column: GridSpan {
                start: Some(2),
                end: None,
                span: Some(1),
            },
            ..ComputedStyle::default()
        },
        &[deep],
    ));
    ok(tree.insert_container(
        sub1,
        ComputedStyle {
            display: DisplayMode::Grid,
            grid_subgrid_cols: true,
            grid_subgrid_rows: true,
            grid_column: GridSpan {
                start: Some(2),
                end: None,
                span: Some(2),
            },
            grid_row: GridSpan {
                start: Some(1),
                end: None,
                span: Some(2),
            },
            ..ComputedStyle::default()
        },
        &[a, sub2, b],
    ));
    ok(tree.insert_container(
        root,
        ComputedStyle {
            display: DisplayMode::Grid,
            width: Some(320.0),
            gap: [10.0, 6.0],
            grid_tracks_cols: vec![GridTrack::Px(60.0), GridTrack::Px(100.0), GridTrack::Px(140.0)],
            grid_tracks_rows: vec![GridTrack::Px(30.0), GridTrack::Px(40.0)],
            ..ComputedStyle::default()
        },
        &[sub1],
    ));
    ok(tree.set_root(root));
    let snap = ok(tree.compute_layout(Rect {
        x: 0.0,
        y: 0.0,
        width: 320.0,
        height: 120.0,
    }));
    let na = some(snap.nodes.iter().find(|n| n.id == a), "a");
    let ns2 = some(snap.nodes.iter().find(|n| n.id == sub2), "sub2");
    let nd = some(snap.nodes.iter().find(|n| n.id == deep), "deep");
    let nb = some(snap.nodes.iter().find(|n| n.id == b), "b");
    assert!((na.bounds.x - 70.0).abs() < 0.5 && (na.bounds.width - 100.0).abs() < 0.5, "na={na:?}");
    assert!(
        (ns2.bounds.x - 180.0).abs() < 0.5 && (ns2.bounds.width - 140.0).abs() < 0.5,
        "sub2={ns2:?}"
    );
    assert!(
        (nd.bounds.x - 180.0).abs() < 0.5 && (nd.bounds.width - 140.0).abs() < 0.5,
        "deep={nd:?}"
    );
    assert!((nb.bounds.y - 36.0).abs() < 0.5 && (nb.bounds.height - 40.0).abs() < 0.5, "nb={nb:?}");
}

#[test]
fn intrinsic_min_max_limits_apply_and_restore_cleanly() {
    let mut tree = LayoutTree::new();
    let sample = "SuperLongWord Short";
    let (root, c_min, c_max, c_fit, h_box) =
        (NodeId(1), NodeId(2), NodeId(3), NodeId(4), NodeId(5));
    let txt = TextStyle {
        font_size: 14.0,
        ..TextStyle::default()
    };
    ok(tree.insert_leaf(
        c_min,
        ComputedStyle {
            width: Some(10.0),
            min_width_intrinsic: Some(IntrinsicSize::MinContent),
            text: txt.clone(),
            ..ComputedStyle::default()
        },
        Some(sample.to_owned()),
    ));
    ok(tree.insert_leaf(
        c_max,
        ComputedStyle {
            width: Some(500.0),
            max_width_intrinsic: Some(IntrinsicSize::MaxContent),
            text: txt.clone(),
            ..ComputedStyle::default()
        },
        Some(sample.to_owned()),
    ));
    ok(tree.insert_leaf(
        c_fit,
        ComputedStyle {
            width: Some(500.0),
            max_width_intrinsic: Some(IntrinsicSize::FitContent),
            text: txt.clone(),
            ..ComputedStyle::default()
        },
        Some("Alpha Beta Gamma Delta".to_owned()),
    ));
    ok(tree.insert_leaf(
        h_box,
        ComputedStyle {
            width: Some(120.0),
            height: Some(5.0),
            min_height_intrinsic: Some(IntrinsicSize::MinContent),
            max_height_intrinsic: Some(IntrinsicSize::MaxContent),
            text: txt,
            ..ComputedStyle::default()
        },
        Some("Tall".to_owned()),
    ));
    ok(tree.insert_container(
        root,
        ComputedStyle {
            display: DisplayMode::Flex,
            flex_direction: FlexDirection::Column,
            width: Some(200.0),
            height: Some(300.0),
            ..ComputedStyle::default()
        },
        &[c_min, c_max, c_fit, h_box],
    ));
    ok(tree.set_root(root));
    let snap = ok(tree.compute_layout(Rect {
        x: 0.0,
        y: 0.0,
        width: 200.0,
        height: 300.0,
    }));
    let n_min = some(snap.nodes.iter().find(|n| n.id == c_min), "c_min");
    let n_max = some(snap.nodes.iter().find(|n| n.id == c_max), "c_max");
    let n_fit = some(snap.nodes.iter().find(|n| n.id == c_fit), "c_fit");
    let n_h = some(snap.nodes.iter().find(|n| n.id == h_box), "h_box");
    assert!(n_min.bounds.width > 40.0, "min-w-min should expand past 10px: {:?}", n_min.bounds);
    assert!(n_max.bounds.width < 300.0, "max-w-max should cap 500px: {:?}", n_max.bounds);
    assert!(n_fit.bounds.width <= 200.5, "max-w-fit should clamp to parent: {:?}", n_fit.bounds);
    assert!(n_h.bounds.height >= 12.0, "min-h-min should expand past 5px: {:?}", n_h.bounds);
}

#[test]
fn last_baseline_aligns_multiline_and_single_line_flex_items() {
    let mut tree = LayoutTree::new();
    let (root, single, multi) = (NodeId(1), NodeId(2), NodeId(3));
    let txt = TextStyle {
        font_size: 14.0,
        line_height: Some(20.0),
        ..TextStyle::default()
    };
    ok(tree.insert_leaf(
        single,
        ComputedStyle {
            width: Some(100.0),
            text: txt.clone(),
            ..ComputedStyle::default()
        },
        Some("One".to_owned()),
    ));
    ok(tree.insert_leaf(
        multi,
        ComputedStyle {
            width: Some(60.0),
            text: txt.clone(),
            ..ComputedStyle::default()
        },
        Some("Line1 Line2 Line3".to_owned()),
    ));
    ok(tree.insert_container(
        root,
        ComputedStyle {
            display: DisplayMode::Flex,
            flex_direction: FlexDirection::Row,
            align_items: AlignMode::LastBaseline,
            width: Some(240.0),
            height: Some(120.0),
            ..ComputedStyle::default()
        },
        &[single, multi],
    ));
    ok(tree.set_root(root));
    let snap = ok(tree.compute_layout(Rect {
        x: 0.0,
        y: 0.0,
        width: 240.0,
        height: 120.0,
    }));
    let ns = some(snap.nodes.iter().find(|n| n.id == single), "single");
    let nm = some(snap.nodes.iter().find(|n| n.id == multi), "multi");
    assert!(
        ns.bounds.y > nm.bounds.y + 10.0,
        "single-line item should drop down to match last line of multi-line item: single={:?} multi={:?}",
        ns.bounds,
        nm.bounds
    );
}
