//! Regression tests for text shaping/wrapping, toolbar buttons, percentages, and scroll state.

use std::collections::HashMap;

use super::tests::{leaf_style, ok, some};
use super::*;
use crate::ir::{
    BorderSide, Borders, ComputedStyle, DisplayMode, EdgeSizes, FlexDirection, LineStyle, NodeId,
    OverflowMode, PositionMode, Rect, TextAlign, TextOverflow, TextStyle, WhiteSpace,
};

#[test]
fn percentage_dimensions_and_insets_resolve_via_taffy() {
    let mut tree = LayoutTree::new();
    let child = NodeId(2);
    ok(tree.insert_leaf(
        child,
        ComputedStyle {
            width_pct: Some(0.5),
            height_pct: Some(0.25),
            min_width_pct: Some(0.2),
            max_width_pct: Some(0.75),
            position: PositionMode::Absolute,
            inset_pct: [Some(0.5), None, None, Some(0.25)],
            ..ComputedStyle::default()
        },
        None,
    ));
    let root = NodeId(1);
    ok(tree.insert_container(
        root,
        ComputedStyle {
            width_pct: Some(1.0),
            height_pct: Some(1.0),
            ..ComputedStyle::default()
        },
        &[child],
    ));
    ok(tree.set_root(root));

    let snap = ok(tree.compute_layout(Rect {
        x: 0.0,
        y: 0.0,
        width: 400.0,
        height: 200.0,
    }));
    let r = some(snap.nodes.iter().find(|n| n.id == root), "root");
    let c = some(snap.nodes.iter().find(|n| n.id == child), "child");
    assert!((r.bounds.width - 400.0).abs() < 0.5);
    assert!((r.bounds.height - 200.0).abs() < 0.5);
    assert!((c.bounds.width - 200.0).abs() < 0.5);
    assert!((c.bounds.height - 50.0).abs() < 0.5);
    assert!((c.bounds.x - 100.0).abs() < 0.5);
    assert!((c.bounds.y - 100.0).abs() < 0.5);
}

#[test]
fn multi_word_nowrap_and_toolbar_buttons_never_undermeasure_or_overlap() {
    let labels = [
        "Task Manager",
        "6.8 GiB",
        "0 Mbps",
        "CPU: 13%",
        "Startup apps",
        "+ Run new task",
        "End task",
        "Efficiency mode",
        "Cores",
        "View (Dark)",
    ];
    let mut measurer = TextMeasurer::new();
    let mut tree = LayoutTree::new();
    let mut ids = Vec::new();
    let mut expected_content_widths = Vec::new();

    for (idx, label) in labels.iter().enumerate() {
        let style = ComputedStyle {
            flex_shrink: 0.0,
            padding: EdgeSizes::xy(10.0, 4.0),
            borders: Borders {
                top: BorderSide {
                    width: 1.0,
                    style: LineStyle::Solid,
                    ..BorderSide::default()
                },
                right: BorderSide {
                    width: 1.0,
                    style: LineStyle::Solid,
                    ..BorderSide::default()
                },
                bottom: BorderSide {
                    width: 1.0,
                    style: LineStyle::Solid,
                    ..BorderSide::default()
                },
                left: BorderSide {
                    width: 1.0,
                    style: LineStyle::Solid,
                    ..BorderSide::default()
                },
            },
            text: TextStyle {
                font_size: 13.0,
                white_space: WhiteSpace::Nowrap,
                text_overflow: TextOverflow::Ellipsis,
                text_align: TextAlign::Center,
                ..TextStyle::default()
            },
            ..ComputedStyle::default()
        };
        let m = measurer.measure_cached(label, &style.text, Some(10.0), TextDirection::Auto);
        assert_eq!(m.line_count, 1, "Nowrap text must stay single-line for {label:?}");
        expected_content_widths.push(m.width);
        let id = NodeId(idx as u64 + 10);
        ok(tree.insert_leaf(id, style, Some((*label).to_owned())));
        ids.push(id);
    }
    let toolbar = NodeId(1);
    ok(tree.insert_container(
        toolbar,
        ComputedStyle {
            display: DisplayMode::Flex,
            flex_direction: FlexDirection::Row,
            gap: [6.0, 0.0],
            width: Some(1600.0),
            height: Some(40.0),
            ..ComputedStyle::default()
        },
        &ids,
    ));
    ok(tree.set_root(toolbar));

    let snap = ok(tree.compute_layout(Rect {
        x: 0.0,
        y: 0.0,
        width: 1600.0,
        height: 40.0,
    }));
    let mut prev_right = -6.0_f32;
    for (idx, (&id, &text_w)) in ids.iter().zip(expected_content_widths.iter()).enumerate() {
        let node = some(snap.nodes.iter().find(|n| n.id == id), "button");
        let min_outer = text_w + 20.0 + 2.0;
        assert!(
            node.bounds.width + 0.01 >= min_outer,
            "button {} ({:?}) width {} < text+pad+border {}",
            idx,
            labels[idx],
            node.bounds.width,
            min_outer
        );
        assert!(
            node.bounds.x >= prev_right + 5.5,
            "button {} overlapped previous sibling (x={}, prev_right={})",
            idx,
            node.bounds.x,
            prev_right
        );
        prev_right = node.bounds.x + node.bounds.width;
    }
}

#[test]
fn compute_layout_with_scroll_uses_external_map_as_source_of_truth() {
    let mut tree = LayoutTree::new();
    let (scroller, child) = (NodeId(1), NodeId(2));
    ok(tree.insert_leaf(child, leaf_style(200.0, 400.0), None));
    ok(tree.insert_container(
        scroller,
        ComputedStyle {
            width: Some(200.0),
            height: Some(100.0),
            overflow_y: OverflowMode::Auto,
            ..ComputedStyle::default()
        },
        &[child],
    ));
    ok(tree.set_root(scroller));
    tree.set_scroll_offset(scroller, [0.0, 99.0]);

    let vp = Rect {
        x: 0.0,
        y: 0.0,
        width: 200.0,
        height: 100.0,
    };
    let mut external = HashMap::new();
    external.insert(scroller, [0.0, 42.0]);
    let snap = ok(tree.compute_layout_with_scroll(vp, &external));
    let sc = some(snap.nodes.iter().find(|n| n.id == scroller), "scroller");
    assert!((sc.scroll_offset[1] - 42.0).abs() < 0.01);

    // Passing an empty map must produce scroll_offset 0 (never leak stale internal 99.0).
    let snap_zero = ok(tree.compute_layout_with_scroll(vp, &HashMap::new()));
    let sc_zero = some(snap_zero.nodes.iter().find(|n| n.id == scroller), "scroller zero");
    assert!(sc_zero.scroll_offset[1].abs() < 0.01);

    assert_eq!(tree.register_font_bytes(Vec::new()), 0);
}

#[test]
fn sanitize_dpi_scale_and_hidpi_text_consistency() {
    assert!((sanitize_dpi_scale(0.75) - 0.75).abs() < f32::EPSILON);
    assert!((sanitize_dpi_scale(2.5) - 2.5).abs() < f32::EPSILON);
    assert!((sanitize_dpi_scale(0.0) - 1.0).abs() < f32::EPSILON);
    assert!((sanitize_dpi_scale(f32::NAN) - 1.0).abs() < f32::EPSILON);
    assert!((sanitize_dpi_scale(10.0) - 4.0).abs() < f32::EPSILON);

    let mut measurer = TextMeasurer::new();
    let style = TextStyle {
        font_size: 13.0,
        white_space: WhiteSpace::Nowrap,
        ..TextStyle::default()
    };
    let mut widths = Vec::new();
    for scale in [1.0_f32, 1.25, 1.5, 2.0, 2.5] {
        measurer.set_dpi_scale(scale);
        let m = measurer.measure_cached("Task Manager", &style, None, TextDirection::Auto);
        assert!((m.scale - scale).abs() < f32::EPSILON);
        assert_eq!(m.line_count, 1);
        widths.push(m.width);
    }
    let min_w = widths.iter().copied().fold(f32::INFINITY, f32::min);
    let max_w = widths.iter().copied().fold(0.0_f32, f32::max);
    assert!(max_w - min_w <= 2.5, "HiDPI logical widths diverged: {widths:?}");
}

#[test]
fn relative_parent_does_not_trap_child_z_index_stacking_context() {
    let make = |id, parent: Option<u64>, position, z_index| crate::ir::ResolvedNode {
        id: NodeId(id),
        parent: parent.map(NodeId),
        bounds: Rect::ZERO,
        clip_rect: None,
        scroll_offset: [0.0, 0.0],
        content_size: [0.0, 0.0],
        style: ComputedStyle {
            position,
            z_index,
            ..ComputedStyle::default()
        },
        text: None,
        image: None,
        children: Vec::new(),
    };
    let mut root = make(1, None, PositionMode::Static, None);
    root.children = vec![NodeId(2), NodeId(4)];
    let mut rel_wrapper = make(2, Some(1), PositionMode::Relative, None);
    rel_wrapper.children = vec![NodeId(3)];
    let popup = make(3, Some(2), PositionMode::Absolute, Some(50));
    let later_sibling = make(4, Some(1), PositionMode::Relative, Some(10));
    let order: Vec<u64> = build_stacking_order(&[root, rel_wrapper, popup, later_sibling])
        .into_iter()
        .map(|i| i.node_id.0)
        .collect();
    assert_eq!(order, vec![1, 2, 4, 3]);
}
