//! Phase 7B regression tests for unified scrollbars, grid end/auto tracks, subgrid ordering,
//! nested flex `order`, `sr-only`, `TextWrap::Balance` binary search, and `pixel_to_byte_offset`.

use crate::ir::{
    ComputedStyle, DisplayMode, GridSpan, GridTrack, NodeId, OverflowMode, PositionMode, Rect,
    ResolvedNode, ScrollbarStyle, ScrollbarWidth, TextStyle, TextWrap,
};
use crate::layout::{
    LayoutTree, SCROLLBAR_WIDTH_AUTO, SCROLLBAR_WIDTH_THIN, TextDirection, TextMeasurer,
    build_stacking_order, compute_scrollbar_geometry,
};
use crate::paint::{
    ScrollbarInteractionState, compute_horizontal_scrollbar_ex, compute_vertical_scrollbar_ex,
    scrollbar_corner_reserve,
};

fn ok<T, E: std::fmt::Debug>(res: Result<T, E>) -> T {
    match res {
        Ok(v) => v,
        Err(err) => unreachable!("unexpected error: {err:?}"),
    }
}

fn some<T>(opt: Option<T>, label: &str) -> T {
    match opt {
        Some(v) => v,
        None => unreachable!("missing {label}"),
    }
}

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect {
        x,
        y,
        width,
        height,
    }
}

#[test]
fn scrollbar_geometry_matches_paint_and_trims_corner_overlap() {
    assert!((SCROLLBAR_WIDTH_AUTO - 10.0).abs() < f32::EPSILON);
    assert!((SCROLLBAR_WIDTH_THIN - 6.0).abs() < f32::EPSILON);
    let vp = rect(10.0, 20.0, 120.0, 80.0);
    let style = ScrollbarStyle {
        width: ScrollbarWidth::Auto,
        ..ScrollbarStyle::default()
    };
    let (content, scroll) = ([360.0, 320.0], [60.0, 80.0]);
    let layout_sb = compute_scrollbar_geometry(
        NodeId(1),
        vp,
        content,
        scroll,
        OverflowMode::Auto,
        OverflowMode::Auto,
        &style,
    );
    let rv = scrollbar_corner_reserve(style, true, false);
    let idle = ScrollbarInteractionState::Idle;
    let pv = some(compute_vertical_scrollbar_ex(vp, content[1], scroll[1], style, idle, rv), "pv");
    let ph =
        some(compute_horizontal_scrollbar_ex(vp, content[0], scroll[0], style, idle, rv), "ph");
    let lvt = some(layout_sb.vertical_track, "layout v track");
    let lht = some(layout_sb.horizontal_track, "layout h track");
    assert_eq!(lvt, pv.track);
    assert_eq!(some(layout_sb.vertical_thumb, "layout v thumb"), pv.thumb);
    assert_eq!(lht, ph.track);
    assert!(lvt.y + lvt.height < lht.y && lht.x + lht.width < lvt.x);
}

#[test]
fn grid_negative_end_line_and_auto_rows_resolve() {
    let mut tree = LayoutTree::new();
    let (span_full, auto_item, root) = (NodeId(1), NodeId(2), NodeId(10));
    ok(tree.insert_leaf(
        span_full,
        ComputedStyle {
            grid_column: GridSpan {
                start: Some(1),
                end: Some(-1),
                span: None,
            },
            height: Some(24.0),
            ..ComputedStyle::default()
        },
        None,
    ));
    ok(tree.insert_leaf(auto_item, ComputedStyle::default(), None));
    ok(tree.insert_container(
        root,
        ComputedStyle {
            display: DisplayMode::Grid,
            width: Some(300.0),
            grid_tracks_cols: vec![GridTrack::Px(100.0); 3],
            grid_auto_rows: vec![GridTrack::Px(42.0)],
            ..ComputedStyle::default()
        },
        &[span_full, auto_item],
    ));
    ok(tree.set_root(root));
    let snap = ok(tree.compute_layout(rect(0.0, 0.0, 300.0, 200.0)));
    let full = some(snap.nodes.iter().find(|n| n.id == span_full), "span_full").bounds;
    let row2 = some(snap.nodes.iter().find(|n| n.id == auto_item), "auto_item").bounds;
    assert!((full.width - 300.0).abs() < 0.5 && (row2.height - 42.0).abs() < 0.5);
}

#[test]
fn subgrid_respects_css_order_and_out_of_flow_siblings() {
    let mut tree = LayoutTree::new();
    let (abs_sib, first_dom, sub, sub_child, root) =
        (NodeId(1), NodeId(2), NodeId(3), NodeId(4), NodeId(10));
    ok(tree.insert_leaf(
        abs_sib,
        ComputedStyle {
            position: PositionMode::Absolute,
            width: Some(20.0),
            height: Some(20.0),
            ..ComputedStyle::default()
        },
        None,
    ));
    ok(tree.insert_leaf(
        first_dom,
        ComputedStyle {
            order: 2,
            height: Some(20.0),
            ..ComputedStyle::default()
        },
        None,
    ));
    ok(tree.insert_leaf(sub_child, ComputedStyle::default(), None));
    ok(tree.insert_container(
        sub,
        ComputedStyle {
            display: DisplayMode::Grid,
            order: -1,
            grid_subgrid_cols: true,
            grid_column: GridSpan {
                start: None,
                end: None,
                span: Some(2),
            },
            ..ComputedStyle::default()
        },
        &[sub_child],
    ));
    ok(tree.insert_container(
        root,
        ComputedStyle {
            display: DisplayMode::Grid,
            width: Some(320.0),
            gap: [10.0, 0.0],
            grid_tracks_cols: vec![GridTrack::Px(60.0), GridTrack::Px(100.0), GridTrack::Px(140.0)],
            ..ComputedStyle::default()
        },
        &[abs_sib, first_dom, sub],
    ));
    ok(tree.set_root(root));
    let snap = ok(tree.compute_layout(rect(0.0, 0.0, 320.0, 120.0)));
    let child_b = some(snap.nodes.iter().find(|n| n.id == sub_child), "sub_child").bounds;
    assert!((child_b.width - 60.0).abs() < 0.5, "sub_child={child_b:?}");
}

#[test]
fn stacking_order_sorts_nested_flex_children_by_order() {
    let make =
        |id: u64, parent: Option<u64>, display, order: i32, children: Vec<NodeId>| ResolvedNode {
            id: NodeId(id),
            parent: parent.map(NodeId),
            bounds: Rect::ZERO,
            clip_rect: None,
            scroll_offset: [0.0, 0.0],
            content_size: [0.0, 0.0],
            style: ComputedStyle {
                display,
                order,
                ..ComputedStyle::default()
            },
            text: None,
            image: None,
            children,
        };
    let nodes = vec![
        make(1, None, DisplayMode::Block, 0, vec![NodeId(2)]),
        make(2, Some(1), DisplayMode::Flex, 0, vec![NodeId(3), NodeId(4)]),
        make(3, Some(2), DisplayMode::Block, 2, Vec::new()),
        make(4, Some(2), DisplayMode::Block, 1, Vec::new()),
    ];
    let order = build_stacking_order(&nodes);
    let pos3 = some(order.iter().position(|i| i.node_id == NodeId(3)), "pos 3");
    let pos4 = some(order.iter().position(|i| i.node_id == NodeId(4)), "pos 4");
    assert!(pos4 < pos3, "order=1 must precede order=2 in nested flex container");
}

#[test]
fn sr_only_takes_zero_flow_space_and_keeps_1x1_bounds() {
    let mut tree = LayoutTree::new();
    let (hidden, visible, root) = (NodeId(1), NodeId(2), NodeId(10));
    ok(tree.insert_leaf(
        hidden,
        ComputedStyle {
            sr_only: true,
            width: Some(120.0),
            height: Some(40.0),
            ..ComputedStyle::default()
        },
        Some("Screen reader label".to_owned()),
    ));
    ok(tree.insert_leaf(
        visible,
        ComputedStyle {
            width: Some(80.0),
            height: Some(24.0),
            ..ComputedStyle::default()
        },
        None,
    ));
    ok(tree.insert_container(
        root,
        ComputedStyle {
            display: DisplayMode::Flex,
            width: Some(200.0),
            ..ComputedStyle::default()
        },
        &[hidden, visible],
    ));
    ok(tree.set_root(root));
    let snap = ok(tree.compute_layout(rect(0.0, 0.0, 200.0, 100.0)));
    let h = some(snap.nodes.iter().find(|n| n.id == hidden), "hidden").bounds;
    let v = some(snap.nodes.iter().find(|n| n.id == visible), "visible").bounds;
    assert!((h.width - 1.0).abs() < 0.01 && (h.height - 1.0).abs() < 0.01);
    assert!(v.x.abs() < 0.01, "sr_only must not push sibling: v={v:?}");
}

#[test]
fn balance_binary_search_and_pixel_to_byte_offset() {
    let mut measurer = TextMeasurer::new();
    let text = "Balancing headline words cleanly across exactly two balanced lines";
    let base_style = TextStyle {
        font_size: 16.0,
        text_wrap: TextWrap::Wrap,
        ..TextStyle::default()
    };
    let bal_style = TextStyle {
        text_wrap: TextWrap::Balance,
        ..base_style.clone()
    };
    let plain = measurer.build_layout(text, &base_style, Some(340.0), TextDirection::Auto);
    let balanced = measurer.build_layout(text, &bal_style, Some(340.0), TextDirection::Auto);
    assert_eq!(plain.lines().count(), balanced.lines().count());
    let widest = |l: &parley::Layout<()>| {
        l.lines().map(|line| line.metrics().advance).fold(0.0_f32, f32::max)
    };
    assert!(widest(&balanced) <= widest(&plain) + 0.5);

    let mut tree = LayoutTree::new();
    let sample = "café menu";
    assert_eq!(tree.pixel_to_byte_offset("", &base_style, Some(200.0), 10.0, 8.0), 0);
    assert_eq!(tree.pixel_to_byte_offset(sample, &base_style, Some(200.0), 0.0, 8.0), 0);
    let idx_mid = tree.pixel_to_byte_offset(sample, &base_style, Some(200.0), 22.0, 8.0);
    assert!(idx_mid > 0 && idx_mid < sample.len() && sample.is_char_boundary(idx_mid));
    assert_eq!(
        tree.pixel_to_byte_offset(sample, &base_style, Some(200.0), 400.0, 8.0),
        sample.len()
    );
}
