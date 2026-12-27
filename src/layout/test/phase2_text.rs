//! Phase 2 layout tests for sticky/fixed stretch, single-axis overflow, text transform,
//! `line-clamp`, multi-line selection, duplicate child IDs, and intrinsic image sizing.

use std::collections::HashMap;
use std::sync::Arc;

use super::tests::{leaf_style, ok, some};
use super::*;
use crate::ir::{
    ComputedStyle, DisplayMode, FlexDirection, NodeId, OverflowMode, PositionMode, Rect, RgbaImage,
    TextStyle, TextTransform, WhiteSpace, WordBreak,
};

#[test]
fn sticky_fixed_stretch_and_single_axis_overflow_clip() {
    let vp = Rect {
        x: 0.0,
        y: 0.0,
        width: 200.0,
        height: 100.0,
    };
    let stretched = resolve_fixed_bounds(
        Rect {
            x: 0.0,
            y: 0.0,
            width: 10.0,
            height: 10.0,
        },
        vp,
        [Some(10.0), Some(20.0), Some(15.0), Some(30.0)],
    );
    assert_eq!((stretched.x, stretched.width), (30.0, 150.0));
    assert_eq!((stretched.y, stretched.height), (10.0, 75.0));

    let mut tree = LayoutTree::new();
    let (scroller, holder, sticky, tall, xclip, deep_y) =
        (NodeId(1), NodeId(2), NodeId(3), NodeId(4), NodeId(5), NodeId(6));
    ok(tree.insert_leaf(
        sticky,
        ComputedStyle {
            position: PositionMode::Sticky,
            inset: [Some(0.0), None, None, None],
            height: Some(20.0),
            width: Some(100.0),
            ..ComputedStyle::default()
        },
        None,
    ));
    ok(tree.insert_leaf(tall, leaf_style(100.0, 200.0), None));
    ok(tree.insert_container(
        holder,
        ComputedStyle {
            display: DisplayMode::Flex,
            flex_direction: FlexDirection::Column,
            width: Some(200.0),
            height: Some(220.0),
            ..ComputedStyle::default()
        },
        &[sticky, tall],
    ));
    ok(tree.insert_leaf(deep_y, leaf_style(40.0, 180.0), None));
    ok(tree.insert_container(
        xclip,
        ComputedStyle {
            width: Some(100.0),
            height: Some(50.0),
            overflow_x: OverflowMode::Hidden,
            overflow_y: OverflowMode::Visible,
            ..ComputedStyle::default()
        },
        &[deep_y],
    ));
    ok(tree.insert_container(
        scroller,
        ComputedStyle {
            display: DisplayMode::Flex,
            flex_direction: FlexDirection::Column,
            width: Some(200.0),
            height: Some(100.0),
            overflow_y: OverflowMode::Auto,
            ..ComputedStyle::default()
        },
        &[holder, xclip],
    ));
    ok(tree.set_root(scroller));
    let mut scroll = HashMap::new();
    scroll.insert(scroller, [0.0, 60.0]);
    let snap = ok(tree.compute_layout_with_scroll(vp, &scroll));
    let sn = some(snap.nodes.iter().find(|n| n.id == sticky), "sticky");
    assert!(sn.bounds.y.abs() < 0.5, "sticky did not stick to top: {:?}", sn.bounds);
    let dy = some(snap.nodes.iter().find(|n| n.id == deep_y), "deep_y");
    let clip = some(dy.clip_rect, "deep_y clip");
    assert!((clip.width - 100.0).abs() < 0.5 && (clip.height - 100.0).abs() < 0.5, "clip={clip:?}");
}

#[test]
fn text_transform_line_clamp_multiline_selection_and_image_intrinsic() {
    assert_eq!(
        apply_text_transform("hello world", TextTransform::Uppercase).as_ref(),
        "HELLO WORLD"
    );
    assert_eq!(
        apply_text_transform("hELLO wORLD", TextTransform::Capitalize).as_ref(),
        "HELLO WORLD"
    );

    let mut fctx = parley::FontContext::new();
    let mut lctx = parley::LayoutContext::<()>::new();
    let style = TextStyle {
        font_size: 14.0,
        white_space: WhiteSpace::PreWrap,
        line_clamp: Some(2),
        word_break: WordBreak::BreakWord,
        ..TextStyle::default()
    };
    let bounds = Rect {
        x: 0.0,
        y: 0.0,
        width: 90.0,
        height: 100.0,
    };
    let long = "alpha beta gamma delta epsilon zeta eta theta iota";
    let clamped =
        resolve_text_layout(&mut fctx, &mut lctx, long, &style, bounds, TextDirection::Ltr, 1.0);
    assert!(
        clamped.lines().count() <= 2,
        "line_clamp exceeded 2 lines: {}",
        clamped.lines().count()
    );

    let multi = "line one\nline two\nline three";
    let sel_style = TextStyle {
        font_size: 14.0,
        white_space: WhiteSpace::Pre,
        ..TextStyle::default()
    };
    let (_, rects) = measure_input_caret_and_selection(
        &mut fctx,
        &mut lctx,
        multi,
        &sel_style,
        Rect {
            x: 0.0,
            y: 0.0,
            width: 200.0,
            height: 120.0,
        },
        multi.len(),
        Some((0, multi.len())),
        1.0,
    );
    assert!(rects.len() >= 3, "expected per-line selection rects, got {rects:?}");

    let img = Arc::new(RgbaImage {
        width: 24,
        height: 12,
        rgba: vec![255; 24 * 12 * 4],
    });
    let mut tree = LayoutTree::new();
    let (root, img_node, dup_leaf) = (NodeId(1), NodeId(2), NodeId(3));
    ok(tree.insert_leaf_with_image(img_node, ComputedStyle::default(), None, Some(img)));
    ok(tree.insert_leaf(dup_leaf, leaf_style(10.0, 10.0), None));
    ok(tree.insert_container(
        root,
        ComputedStyle {
            display: DisplayMode::Flex,
            align_items: crate::ir::AlignMode::Start,
            ..ComputedStyle::default()
        },
        &[img_node, dup_leaf, dup_leaf],
    ));
    ok(tree.set_root(root));
    let snap = ok(tree.compute_layout(Rect {
        x: 0.0,
        y: 0.0,
        width: 100.0,
        height: 100.0,
    }));
    let in_node = some(snap.nodes.iter().find(|n| n.id == img_node), "img_node");
    assert!(
        (in_node.bounds.width - 24.0).abs() < 0.5 && (in_node.bounds.height - 12.0).abs() < 0.5
    );
    assert_eq!(snap.nodes.iter().find(|n| n.id == root).map(|n| n.children.len()), Some(2));
}
