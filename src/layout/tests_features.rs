//! Rich text, scroll/sticky/fixed/scrollbar, and stacking-context unit tests.

use super::tests::{leaf_style, ok, some};
use super::*;
use crate::ir::{
    ComputedStyle, NodeId, OverflowMode, PositionMode, Rect, ResolvedNode, ScrollbarStyle,
    ScrollbarWidth, TextStyle, Transform2D,
};

#[test]
fn rich_text_half_leading_tabs_tnum_rtl_and_dpi() {
    assert!((compute_half_leading(16.0, Some(32.0), 12.0, 4.0) - 8.0).abs() < f32::EPSILON);
    assert_eq!(expand_tabs("a\tb", 4.0).as_ref(), "a   b");
    assert_eq!(expand_tabs("ab\tc", 4.0).as_ref(), "ab  c");
    assert_eq!(expand_tabs("a\tb", 0.0).as_ref(), "ab");
    assert!(matches!(expand_tabs("plain", 4.0), std::borrow::Cow::Borrowed("plain")));

    let mut measurer = TextMeasurer::new();
    let base = TextStyle {
        font_size: 16.0,
        line_height: Some(32.0),
        ..TextStyle::default()
    };
    let m1 = measurer.measure_cached("Hello", &base, None, TextDirection::Auto);
    let m2 = measurer.measure_cached("Hello", &base, None, TextDirection::Auto);
    assert_eq!(m1, m2);
    assert_eq!(measurer.cache_hits(), 1);
    assert!((m1.height - 32.0).abs() < 1.0);

    let tab2 = TextStyle {
        tab_size: 2.0,
        ..base.clone()
    };
    let tab8 = TextStyle {
        tab_size: 8.0,
        ..base.clone()
    };
    assert!(
        measurer.measure_cached("a\tb", &tab8, None, TextDirection::Ltr).width
            > measurer.measure_cached("a\tb", &tab2, None, TextDirection::Ltr).width
    );

    let tnum = TextStyle {
        features: vec![(*b"tnum", 1)],
        ..base.clone()
    };
    let w_ones = measurer.measure_cached("1111", &tnum, None, TextDirection::Ltr).width;
    let w_eights = measurer.measure_cached("8888", &tnum, None, TextDirection::Ltr).width;
    assert!(w_ones > 0.0 && w_eights > 0.0);

    let rtl = measurer.measure_cached("مرحبا", &base, None, TextDirection::Auto);
    assert!(rtl.has_rtl);

    for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
        measurer.set_dpi_scale(scale);
        let ms = measurer.measure_cached("Scale", &base, None, TextDirection::Auto);
        assert!(ms.width > 0.0 && (ms.scale - scale).abs() < f32::EPSILON);
    }
}

#[test]
fn sticky_fixed_and_scrollbar_gutter_stable() {
    let vp = Rect {
        x: 0.0,
        y: 0.0,
        width: 200.0,
        height: 100.0,
    };
    let sticky = Rect {
        x: 0.0,
        y: 20.0,
        width: 100.0,
        height: 20.0,
    };
    let containing = Rect {
        x: 0.0,
        y: 0.0,
        width: 200.0,
        height: 120.0,
    };
    let top0 = [Some(0.0), None, None, None];
    assert_eq!(compute_sticky_offset(sticky, vp, containing, [0.0, 0.0], top0), [0.0, 0.0]);
    assert_eq!(compute_sticky_offset(sticky, vp, containing, [0.0, 50.0], top0), [0.0, 30.0]);
    assert_eq!(compute_sticky_offset(sticky, vp, containing, [0.0, 140.0], top0), [0.0, 80.0]);

    let fixed = resolve_fixed_bounds(
        Rect {
            x: 0.0,
            y: 0.0,
            width: 40.0,
            height: 20.0,
        },
        vp,
        [None, Some(8.0), Some(6.0), None],
    );
    assert_eq!((fixed.x, fixed.y), (152.0, 74.0));

    let mut tree = LayoutTree::new();
    let (scroller, child) = (NodeId(1), NodeId(2));
    ok(tree.insert_leaf(child, leaf_style(200.0, 300.0), None));
    ok(tree.insert_container(
        scroller,
        ComputedStyle {
            width: Some(200.0),
            height: Some(100.0),
            overflow_y: OverflowMode::Auto,
            scrollbar: ScrollbarStyle {
                width: ScrollbarWidth::Thin,
                gutter_stable: true,
                ..ScrollbarStyle::default()
            },
            ..ComputedStyle::default()
        },
        &[child],
    ));
    ok(tree.set_root(scroller));
    tree.set_scroll_offset(scroller, [0.0, 999.0]);
    let snap = ok(tree.compute_layout(vp));
    let sb = some(snap.scrollbars.first(), "scrollbar geometry");
    assert!((sb.reserved_right - SCROLLBAR_WIDTH_THIN).abs() < f32::EPSILON);
    let sc_node = some(snap.nodes.iter().find(|n| n.id == scroller), "scroller node");
    let ch_node = some(snap.nodes.iter().find(|n| n.id == child), "child node");
    assert!(
        sb.vertical_thumb.is_some(),
        "sb={sb:?}, sc={:?}, ch={:?}",
        sc_node.bounds,
        ch_node.bounds
    );
    assert!((sc_node.scroll_offset[1] - 200.0).abs() < 0.5, "sc={sc_node:?}");
    assert_eq!(
        reserved_scrollbar_thickness(
            &ScrollbarStyle {
                width: ScrollbarWidth::None,
                gutter_stable: true,
                ..ScrollbarStyle::default()
            },
            OverflowMode::Scroll
        ),
        0.0
    );
}

#[test]
fn stacking_context_paint_order() {
    let make =
        |id, parent: Option<u64>, z_index, position, opacity, transform, backdrop_blur, isolate| {
            ResolvedNode {
                id: NodeId(id),
                parent: parent.map(NodeId),
                bounds: Rect::ZERO,
                clip_rect: None,
                scroll_offset: [0.0, 0.0],
                content_size: [0.0, 0.0],
                style: ComputedStyle {
                    position,
                    z_index,
                    isolate,
                    opacity,
                    backdrop_blur,
                    transform,
                    ..ComputedStyle::default()
                },
                text: None,
                image: None,
                children: Vec::new(),
            }
        };
    let mut root =
        make(1, None, None, PositionMode::Static, 1.0, Transform2D::IDENTITY, 0.0, false);
    root.children = vec![NodeId(2), NodeId(3), NodeId(4), NodeId(5), NodeId(6)];
    let nodes = vec![
        root,
        make(2, Some(1), Some(2), PositionMode::Relative, 1.0, Transform2D::IDENTITY, 0.0, false),
        make(3, Some(1), None, PositionMode::Static, 1.0, Transform2D::IDENTITY, 0.0, false),
        make(4, Some(1), Some(-1), PositionMode::Relative, 1.0, Transform2D::IDENTITY, 0.0, false),
        make(5, Some(1), None, PositionMode::Relative, 1.0, Transform2D::IDENTITY, 0.0, false),
        make(6, Some(1), None, PositionMode::Static, 0.5, Transform2D::IDENTITY, 0.0, false),
    ];
    let order: Vec<u64> = build_stacking_order(&nodes).into_iter().map(|i| i.node_id.0).collect();
    assert_eq!(order, vec![1, 4, 3, 5, 6, 2]);
    assert!(creates_stacking_context(&nodes[5].style));
    assert!(creates_stacking_context(&ComputedStyle {
        backdrop_blur: 4.0,
        ..ComputedStyle::default()
    }));
    assert!(creates_stacking_context(&ComputedStyle {
        isolate: true,
        ..ComputedStyle::default()
    }));
    assert!(creates_stacking_context(&ComputedStyle {
        transform: Transform2D {
            translate_x: 1.0,
            ..Transform2D::IDENTITY
        },
        ..ComputedStyle::default()
    }));
}
