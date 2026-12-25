//! Regression tests for Round 3 scroll overflow, bounded text cache, caret/selection, and
//! incremental `LayoutTree` reconciliation.

use std::collections::{HashMap, HashSet};

use super::tests::{leaf_style, ok, some};
use super::*;
use crate::ir::{
    ComputedStyle, DisplayMode, FlexDirection, NodeId, OverflowMode, PositionMode, Rect, TextStyle,
    WhiteSpace,
};

#[test]
fn nested_and_absolute_descendants_extend_scroll_content_size() {
    let mut tree = LayoutTree::new();
    let abs_child = NodeId(4);
    ok(tree.insert_leaf(
        abs_child,
        ComputedStyle {
            position: PositionMode::Absolute,
            inset: [Some(260.0), None, None, Some(0.0)],
            width: Some(80.0),
            height: Some(60.0),
            ..ComputedStyle::default()
        },
        None,
    ));
    let tall_child = NodeId(3);
    ok(tree.insert_leaf(tall_child, leaf_style(100.0, 240.0), None));
    let wrapper = NodeId(2);
    ok(tree.insert_container(
        wrapper,
        ComputedStyle {
            width: Some(120.0),
            height: Some(100.0),
            ..ComputedStyle::default()
        },
        &[tall_child, abs_child],
    ));
    let scroller = NodeId(1);
    ok(tree.insert_container(
        scroller,
        ComputedStyle {
            width: Some(120.0),
            height: Some(100.0),
            overflow_y: OverflowMode::Auto,
            ..ComputedStyle::default()
        },
        &[wrapper],
    ));
    ok(tree.set_root(scroller));
    let mut scroll = HashMap::new();
    scroll.insert(scroller, [0.0, 500.0]);
    let snap = ok(tree.compute_layout_with_scroll(
        Rect {
            x: 0.0,
            y: 0.0,
            width: 120.0,
            height: 100.0,
        },
        &scroll,
    ));
    let sc = some(snap.nodes.iter().find(|n| n.id == scroller), "scroller");
    assert!(sc.content_size[1] >= 319.5, "content_size={:?}", sc.content_size);
    assert!((sc.scroll_offset[1] - 220.0).abs() < 0.5, "scroll_offset={:?}", sc.scroll_offset);
}

#[test]
fn text_measurer_cache_is_bounded_and_caret_selection_work() {
    let mut measurer = TextMeasurer::new();
    let style = TextStyle {
        font_size: 13.0,
        white_space: WhiteSpace::Nowrap,
        ..TextStyle::default()
    };
    for i in 0..5000_u32 {
        let _ = measurer.measure_cached(&format!("dyn-{i}.5%"), &style, None, TextDirection::Auto);
    }
    assert!(
        measurer.cache_len() <= MAX_TEXT_MEASURE_ENTRIES,
        "cache grew unbounded: {}",
        measurer.cache_len()
    );

    let box_rect = Rect {
        x: 10.0,
        y: 5.0,
        width: 200.0,
        height: 28.0,
    };
    let (empty_caret, empty_sel) =
        measurer.measure_input_caret_and_selection("", &style, box_rect, 0, None);
    assert!(empty_caret.is_some());
    assert_eq!(empty_sel, [] as [Rect; 0]);

    let sample = "h\u{00e9}llo world";
    let (caret, sel) = measurer.measure_input_caret_and_selection(
        sample,
        &style,
        box_rect,
        sample.len(),
        Some((1, 6)),
    );
    let c = some(caret, "caret");
    assert!(c.x > box_rect.x && c.height > 0.0);
    assert_eq!(sel.len(), 1);
    assert!(sel[0].width > 1.0);
}

#[test]
fn layout_tree_upsert_and_retain_reuse_clean_subtrees() {
    let mut tree = LayoutTree::new();
    let (root, a, b, c) = (NodeId(1), NodeId(2), NodeId(3), NodeId(4));
    let style = ComputedStyle {
        width: Some(200.0),
        ..ComputedStyle::default()
    };
    ok(tree.upsert_leaf(a, style.clone(), Some("alpha".to_owned()), None));
    ok(tree.upsert_leaf(b, style.clone(), Some("beta".to_owned()), None));
    ok(tree.upsert_leaf(c, style.clone(), Some("gamma".to_owned()), None));
    let col = ComputedStyle {
        display: DisplayMode::Flex,
        flex_direction: FlexDirection::Column,
        ..ComputedStyle::default()
    };
    ok(tree.upsert_container(root, col.clone(), &[a, b, c]));
    ok(tree.set_root(root));
    let vp = Rect {
        x: 0.0,
        y: 0.0,
        width: 240.0,
        height: 240.0,
    };
    let _ = ok(tree.compute_layout(vp));

    assert!(!ok(tree.upsert_leaf(a, style.clone(), Some("alpha".to_owned()), None)));
    assert!(!ok(tree.upsert_leaf(b, style.clone(), Some("beta".to_owned()), None)));
    let clean = ok(tree.compute_layout(vp));
    assert_eq!(clean.stats.dirty_nodes_visited, 0);
    assert_eq!(clean.stats.measure_calls, 0);

    assert!(ok(tree.upsert_leaf(b, style.clone(), Some("beta-2".to_owned()), None)));
    let partial = ok(tree.compute_layout(vp));
    assert_eq!(partial.stats.dirty_nodes_visited, 2);
    assert_eq!(partial.stats.reused_nodes, 2);

    let keep: HashSet<NodeId> = [root, a, b].into_iter().collect();
    ok(tree.upsert_container(root, col.clone(), &[a, b]));
    tree.retain_nodes(&keep);
    assert!(tree.has_node(a));
    assert!(!tree.has_node(c));

    // Flipping a leaf that had an image into a container must clear `entry.image`.
    let icon = std::sync::Arc::new(crate::ir::RgbaImage {
        width: 1,
        height: 1,
        rgba: vec![0, 128, 255, 255],
    });
    let img_leaf = NodeId(99);
    ok(tree.upsert_leaf(img_leaf, style.clone(), None, Some(std::sync::Arc::clone(&icon))));
    let child_leaf = NodeId(100);
    ok(tree.upsert_leaf(child_leaf, style, Some("child".to_owned()), None));
    assert!(ok(tree.upsert_container(img_leaf, col, &[child_leaf])));
    ok(tree.set_root(img_leaf));
    let snapped = ok(tree.compute_layout(vp));
    let promoted = some(snapped.nodes.iter().find(|n| n.id == img_leaf), "promoted container");
    assert!(promoted.image.is_none(), "stale image survived leaf->container promotion");
}

#[test]
fn reparenting_old_child_id_as_ancestor_never_cycles_or_hangs() {
    let mut tree = LayoutTree::new();
    let style = ComputedStyle {
        display: DisplayMode::Flex,
        flex_direction: FlexDirection::Column,
        width: Some(120.0),
        ..ComputedStyle::default()
    };
    let (row, cell, mid) = (NodeId(200), NodeId(201), NodeId(300));
    ok(tree.upsert_leaf(cell, style.clone(), Some("cell".to_owned()), None));
    ok(tree.upsert_container(row, style.clone(), &[cell]));
    ok(tree.set_root(row));
    let vp = Rect {
        x: 0.0,
        y: 0.0,
        width: 200.0,
        height: 200.0,
    };
    let _ = ok(tree.compute_layout(vp));

    // Frame 2: `row(200)` becomes a leaf inside `mid(300)`, and old child `cell(201)` becomes
    // the new ancestor container wrapping `mid(300)` — previously caused an infinite loop in
    // `mark_ancestors_dirty`.
    ok(tree.upsert_leaf(row, style.clone(), Some("row-text".to_owned()), None));
    ok(tree.upsert_container(mid, style.clone(), &[row]));
    ok(tree.upsert_container(cell, style, &[mid]));
    ok(tree.set_root(cell));
    let snap = ok(tree.compute_layout(vp));
    assert_eq!(snap.nodes.len(), 3);
    assert_eq!(snap.nodes[0].id, cell);
    assert_eq!(snap.nodes[1].id, mid);
    assert_eq!(snap.nodes[2].id, row);
}
