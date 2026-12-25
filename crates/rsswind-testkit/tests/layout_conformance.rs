#![deny(unsafe_code)]

use std::error::Error;

use rsswind::css::{UnitContext, parse_length};
use rsswind::ir::{
    BoxSizing, ComputedStyle, DisplayMode, EdgeSizes, FlexDirection, NodeId, OverflowMode,
    PositionMode, Rect,
};
use rsswind::layout::{LayoutTree, LogicalEdges, build_stacking_order, resolve_logical_edges};

fn viewport(w: f32, h: f32) -> Rect {
    Rect {
        x: 0.0,
        y: 0.0,
        width: w,
        height: h,
    }
}

#[test]
fn flex_grid_block_and_box_sizing_conform() -> Result<(), Box<dyn Error>> {
    let mut tree = LayoutTree::new();
    let c1 = NodeId(2);
    let c2 = NodeId(3);
    let content_box = ComputedStyle {
        box_sizing: BoxSizing::ContentBox,
        width: Some(100.0),
        height: Some(40.0),
        padding: EdgeSizes::all(10.0),
        ..ComputedStyle::default()
    };
    let grid_item = ComputedStyle {
        height: Some(50.0),
        ..ComputedStyle::default()
    };
    tree.insert_leaf(c1, content_box, None)?;
    tree.insert_leaf(c2, grid_item, None)?;
    let root = NodeId(1);
    tree.insert_container(
        root,
        ComputedStyle {
            display: DisplayMode::Flex,
            flex_direction: FlexDirection::Row,
            gap: [12.0, 0.0],
            width: Some(400.0),
            height: Some(100.0),
            ..ComputedStyle::default()
        },
        &[c1, c2],
    )?;
    tree.set_root(root)?;
    let snap = tree.compute_layout(viewport(400.0, 100.0))?;
    let b1 = snap.nodes.iter().find(|n| n.id == c1).ok_or("missing c1")?.bounds;
    let b2 = snap.nodes.iter().find(|n| n.id == c2).ok_or("missing c2")?.bounds;
    // content-box: 100 + 10 + 10 = 120 width, 40 + 10 + 10 = 60 height.
    assert!((b1.width - 120.0).abs() < 0.5);
    assert!((b1.height - 60.0).abs() < 0.5);
    assert!((b2.x - 132.0).abs() < 0.5);

    let mut gtree = LayoutTree::new();
    let g1 = NodeId(11);
    let g2 = NodeId(12);
    gtree.insert_leaf(
        g1,
        ComputedStyle {
            height: Some(30.0),
            ..ComputedStyle::default()
        },
        None,
    )?;
    gtree.insert_leaf(
        g2,
        ComputedStyle {
            height: Some(30.0),
            ..ComputedStyle::default()
        },
        None,
    )?;
    gtree.insert_container(
        NodeId(10),
        ComputedStyle {
            display: DisplayMode::Grid,
            grid_columns: 2,
            gap: [10.0, 0.0],
            width: Some(210.0),
            height: Some(60.0),
            ..ComputedStyle::default()
        },
        &[g1, g2],
    )?;
    gtree.set_root(NodeId(10))?;
    let gsnap = gtree.compute_layout(viewport(210.0, 60.0))?;
    let gb1 = gsnap.nodes.iter().find(|n| n.id == g1).ok_or("missing g1")?.bounds;
    let gb2 = gsnap.nodes.iter().find(|n| n.id == g2).ok_or("missing g2")?.bounds;
    assert!((gb1.width - 100.0).abs() < 0.5);
    assert!((gb2.x - 110.0).abs() < 0.5);
    Ok(())
}

#[test]
fn calc_aspect_ratio_and_logical_edges() -> Result<(), Box<dyn Error>> {
    let ctx = UnitContext {
        root_font_size: 16.0,
        font_size: 16.0,
        viewport_width: 1000.0,
        viewport_height: 600.0,
        container_width: 400.0,
        container_height: 300.0,
    };
    let calc_len = parse_length("calc(10rem + 24px)", ctx).ok_or("calc failed")?;
    assert!((calc_len - 184.0).abs() < 0.01);

    let clamped = parse_length("clamp(40px, 50vw, 120px)", ctx).ok_or("clamp failed")?;
    assert!((clamped - 120.0).abs() < 0.01);

    let mut tree = LayoutTree::new();
    let ratio_id = NodeId(1);
    tree.insert_leaf(
        ratio_id,
        ComputedStyle {
            width: Some(160.0),
            aspect_ratio: Some(16.0 / 9.0),
            ..ComputedStyle::default()
        },
        None,
    )?;
    tree.set_root(ratio_id)?;
    let snap = tree.compute_layout(viewport(400.0, 300.0))?;
    let b = snap.nodes.iter().find(|n| n.id == ratio_id).ok_or("missing ratio")?.bounds;
    assert!((b.height - 90.0).abs() < 0.5);

    let edges = LogicalEdges {
        block_start: 4.0,
        block_end: 8.0,
        inline_start: 12.0,
        inline_end: 20.0,
    };
    let ltr = resolve_logical_edges(edges, false);
    let rtl = resolve_logical_edges(edges, true);
    assert!((ltr.left - 12.0).abs() < 0.01);
    assert!((ltr.right - 20.0).abs() < 0.01);
    assert!((rtl.left - 20.0).abs() < 0.01);
    assert!((rtl.right - 12.0).abs() < 0.01);
    Ok(())
}

#[test]
fn sticky_positioning_and_stacking_context_order() -> Result<(), Box<dyn Error>> {
    let mut tree = LayoutTree::new();
    let sticky_id = NodeId(2);
    let spacer_id = NodeId(3);
    tree.insert_leaf(
        sticky_id,
        ComputedStyle {
            position: PositionMode::Sticky,
            inset: [Some(8.0), None, None, None],
            width: Some(200.0),
            height: Some(32.0),
            z_index: Some(10),
            ..ComputedStyle::default()
        },
        None,
    )?;
    tree.insert_leaf(
        spacer_id,
        ComputedStyle {
            width: Some(200.0),
            height: Some(400.0),
            z_index: Some(1),
            position: PositionMode::Relative,
            ..ComputedStyle::default()
        },
        None,
    )?;
    let scroller = NodeId(1);
    tree.insert_container(
        scroller,
        ComputedStyle {
            display: DisplayMode::Flex,
            flex_direction: FlexDirection::Column,
            width: Some(200.0),
            height: Some(120.0),
            overflow_y: OverflowMode::Scroll,
            ..ComputedStyle::default()
        },
        &[sticky_id, spacer_id],
    )?;
    tree.set_root(scroller)?;
    tree.set_scroll_offset(scroller, [0.0, 100.0]);
    let snap = tree.compute_layout(viewport(200.0, 120.0))?;
    let sb = snap.nodes.iter().find(|n| n.id == sticky_id).ok_or("missing sticky")?.bounds;
    assert!((sb.y - 8.0).abs() < 0.5, "sticky node should pin near top inset=8, got {}", sb.y);

    let stack = build_stacking_order(&snap.nodes);
    let pos_sticky = stack.iter().position(|item| item.node_id == sticky_id).ok_or("no sticky")?;
    let pos_spacer = stack.iter().position(|item| item.node_id == spacer_id).ok_or("no spacer")?;
    assert!(pos_sticky > pos_spacer, "higher z-index should paint after lower z-index");
    Ok(())
}
