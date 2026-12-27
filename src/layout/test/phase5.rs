//! Phase 5A layout tests for `IntrinsicSize`, `GridAutoFlow`, `TextAlign::Justify`,
//! `TextWrap::{Balance, Pretty}`, `TextBoxTrim`, and `parley` visual/bidi cursor movement.

use super::tests::{leaf_style, ok, some};
use super::*;
use crate::ir::{
    ComputedStyle, DisplayMode, GridAutoFlow, GridTrack, IntrinsicSize, NodeId, Rect, TextAlign,
    TextBoxEdge, TextBoxTrim, TextStyle, TextWrap,
};

#[test]
fn intrinsic_size_and_grid_auto_flow_resolve_via_taffy() {
    let mut tree = LayoutTree::new();
    let child = NodeId(2);
    ok(tree.insert_leaf(
        child,
        ComputedStyle {
            width_intrinsic: Some(IntrinsicSize::MaxContent),
            height: Some(20.0),
            text: TextStyle {
                font_size: 14.0,
                ..TextStyle::default()
            },
            ..ComputedStyle::default()
        },
        Some("Hello World Intrinsic".to_owned()),
    ));
    let min_child = NodeId(3);
    ok(tree.insert_leaf(
        min_child,
        ComputedStyle {
            width_intrinsic: Some(IntrinsicSize::MinContent),
            height: Some(20.0),
            text: TextStyle {
                font_size: 14.0,
                ..TextStyle::default()
            },
            ..ComputedStyle::default()
        },
        Some("Hello World Intrinsic".to_owned()),
    ));
    let fit_child = NodeId(4);
    ok(tree.insert_leaf(
        fit_child,
        ComputedStyle {
            width_intrinsic: Some(IntrinsicSize::FitContent),
            height: Some(20.0),
            text: TextStyle {
                font_size: 14.0,
                ..TextStyle::default()
            },
            ..ComputedStyle::default()
        },
        Some("Short".to_owned()),
    ));
    let root = NodeId(1);
    ok(tree.insert_container(
        root,
        ComputedStyle {
            display: DisplayMode::Flex,
            flex_direction: crate::ir::FlexDirection::Column,
            width: Some(400.0),
            height: Some(120.0),
            ..ComputedStyle::default()
        },
        &[child, min_child, fit_child],
    ));
    ok(tree.set_root(root));
    let snap = ok(tree.compute_layout(Rect {
        x: 0.0,
        y: 0.0,
        width: 400.0,
        height: 120.0,
    }));
    let c_max = some(snap.nodes.iter().find(|n| n.id == child), "max-content");
    let c_min = some(snap.nodes.iter().find(|n| n.id == min_child), "min-content");
    let c_fit = some(snap.nodes.iter().find(|n| n.id == fit_child), "fit-content");
    assert!(
        c_max.bounds.width > c_min.bounds.width,
        "max={} min={}",
        c_max.bounds.width,
        c_min.bounds.width
    );
    assert!(c_fit.bounds.width > 0.0 && c_fit.bounds.width < 400.0);

    let mut gtree = LayoutTree::new();
    let (groot, g1, g2) = (NodeId(10), NodeId(11), NodeId(12));
    ok(gtree.insert_leaf(g1, leaf_style(40.0, 20.0), None));
    ok(gtree.insert_leaf(g2, leaf_style(40.0, 20.0), None));
    ok(gtree.insert_container(
        groot,
        ComputedStyle {
            display: DisplayMode::Grid,
            grid_auto_flow: GridAutoFlow::Column,
            grid_tracks_rows: vec![GridTrack::Px(20.0)],
            width: Some(200.0),
            height: Some(60.0),
            ..ComputedStyle::default()
        },
        &[g1, g2],
    ));
    ok(gtree.set_root(groot));
    let gsnap = ok(gtree.compute_layout(Rect {
        x: 0.0,
        y: 0.0,
        width: 200.0,
        height: 60.0,
    }));
    let n1 = some(gsnap.nodes.iter().find(|n| n.id == g1), "g1");
    let n2 = some(gsnap.nodes.iter().find(|n| n.id == g2), "g2");
    assert!(n2.bounds.x > n1.bounds.x, "GridAutoFlow::Column should place g2 in next column");
}

#[test]
fn text_justify_balance_pretty_box_trim_and_bidi_cursor() {
    let mut measurer = TextMeasurer::new();
    let normal = TextStyle {
        font_size: 14.0,
        text_align: TextAlign::Justify,
        text_wrap: TextWrap::Wrap,
        ..TextStyle::default()
    };
    let trimmed = TextStyle {
        text_box_trim: TextBoxTrim::Both,
        text_box_edge: TextBoxEdge::CapAlphabetic,
        ..normal.clone()
    };
    let m_norm = measurer.measure_cached("Hello world", &normal, Some(200.0), TextDirection::Ltr);
    let m_trim = measurer.measure_cached("Hello world", &trimmed, Some(200.0), TextDirection::Ltr);
    assert!(m_trim.height < m_norm.height, "text-box-trim should reduce line box height");

    let balanced = TextStyle {
        font_size: 14.0,
        text_wrap: TextWrap::Balance,
        ..TextStyle::default()
    };
    let pretty = TextStyle {
        font_size: 14.0,
        text_wrap: TextWrap::Pretty,
        ..TextStyle::default()
    };
    let sample = "Responsive native layout engine balances wrapped headings cleanly end";
    let mut fctx = parley::FontContext::new();
    let mut lctx = parley::LayoutContext::<()>::new();
    let bounds = Rect {
        x: 0.0,
        y: 0.0,
        width: 200.0,
        height: 200.0,
    };
    let lb = resolve_text_layout(
        &mut fctx,
        &mut lctx,
        sample,
        &balanced,
        bounds,
        TextDirection::Ltr,
        1.0,
    );
    let lp =
        resolve_text_layout(&mut fctx, &mut lctx, sample, &pretty, bounds, TextDirection::Ltr, 1.0);
    let lj =
        resolve_text_layout(&mut fctx, &mut lctx, sample, &normal, bounds, TextDirection::Ltr, 1.0);
    assert!(lb.lines().count() >= 2 && lp.lines().count() >= 2 && lj.lines().count() >= 2);

    // Visual bidi + grapheme cluster stepping on mixed ASCII + Arabic + accented text.
    let mixed = "a مرحبا b";
    let p0 = move_cursor_visual(
        &mut fctx,
        &mut lctx,
        mixed,
        &normal,
        Some(300.0),
        TextDirection::Auto,
        1.0,
        0,
        true,
        false,
    );
    assert!(p0 > 0 && mixed.is_char_boundary(p0));
    let p_word = move_cursor_visual(
        &mut fctx,
        &mut lctx,
        "one two three",
        &normal,
        Some(300.0),
        TextDirection::Ltr,
        1.0,
        0,
        true,
        true,
    );
    assert!(p_word >= 3);
    let p_back = move_cursor_visual(
        &mut fctx,
        &mut lctx,
        "e\u{0301}x",
        &normal,
        Some(200.0),
        TextDirection::Ltr,
        1.0,
        "e\u{0301}x".len(),
        false,
        false,
    );
    assert_eq!(p_back, "e\u{0301}".len());
}
