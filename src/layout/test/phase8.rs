//! Phase 8A layout regression tests for `display: contents/flow-root/inline-block`,
//! `flex-basis` intrinsic keywords, `text-indent`, `font-stretch`, `hyphens`, and list markers.

use crate::ir::{
    ComputedStyle, DisplayMode, IntrinsicSize, ListStyleType, NodeId, Rect, TextStyle,
};
use crate::layout::{
    LayoutTree, TextDirection, TextMeasurer, apply_hyphens, build_stacking_order,
    format_list_marker,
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
fn display_contents_flattens_children_into_parent_flex_and_stacking() {
    let mut tree = LayoutTree::new();
    let (a, b, wrapper, root) = (NodeId(1), NodeId(2), NodeId(3), NodeId(10));
    let item = ComputedStyle {
        width: Some(50.0),
        height: Some(20.0),
        ..ComputedStyle::default()
    };
    ok(tree.insert_leaf(a, item.clone(), None));
    ok(tree.insert_leaf(b, item, None));
    ok(tree.insert_container(
        wrapper,
        ComputedStyle {
            display: DisplayMode::Contents,
            ..ComputedStyle::default()
        },
        &[a, b],
    ));
    ok(tree.insert_container(
        root,
        ComputedStyle {
            display: DisplayMode::Flex,
            gap: [10.0, 0.0],
            width: Some(200.0),
            ..ComputedStyle::default()
        },
        &[wrapper],
    ));
    ok(tree.set_root(root));
    let snap = ok(tree.compute_layout(rect(0.0, 0.0, 200.0, 100.0)));
    let ba = some(snap.nodes.iter().find(|n| n.id == a), "a").bounds;
    let bb = some(snap.nodes.iter().find(|n| n.id == b), "b").bounds;
    assert!(ba.x.abs() < 0.5 && (bb.x - 60.0).abs() < 0.5, "a={ba:?} b={bb:?}");
    let order = build_stacking_order(&snap.nodes);
    assert!(order.iter().all(|s| s.node_id != wrapper));
    assert!(order.iter().any(|s| s.node_id == a) && order.iter().any(|s| s.node_id == b));
}

#[test]
fn flow_root_inline_block_and_flex_basis_intrinsic_resolve() {
    let mut tree = LayoutTree::new();
    let (flow, ib, flex_item, root) = (NodeId(1), NodeId(2), NodeId(3), NodeId(10));
    ok(tree.insert_leaf(
        ib,
        ComputedStyle {
            display: DisplayMode::InlineBlock,
            ..ComputedStyle::default()
        },
        Some("Tag".to_owned()),
    ));
    ok(tree.insert_container(
        flow,
        ComputedStyle {
            display: DisplayMode::FlowRoot,
            width: Some(200.0),
            ..ComputedStyle::default()
        },
        &[ib],
    ));
    ok(tree.insert_leaf(
        flex_item,
        ComputedStyle {
            flex_basis_intrinsic: Some(IntrinsicSize::MaxContent),
            ..ComputedStyle::default()
        },
        Some("Button Label".to_owned()),
    ));
    ok(tree.insert_container(
        root,
        ComputedStyle {
            display: DisplayMode::Flex,
            width: Some(320.0),
            ..ComputedStyle::default()
        },
        &[flow, flex_item],
    ));
    ok(tree.set_root(root));
    let snap = ok(tree.compute_layout(rect(0.0, 0.0, 320.0, 120.0)));
    let ib_b = some(snap.nodes.iter().find(|n| n.id == ib), "ib").bounds;
    let fi_b = some(snap.nodes.iter().find(|n| n.id == flex_item), "flex_item").bounds;
    assert!(ib_b.width > 0.0 && ib_b.width < 120.0, "inline-block should shrink-wrap: {ib_b:?}");
    assert!(fi_b.width > 40.0, "flex-basis:max-content width={}", fi_b.width);
}

#[test]
fn text_indent_shifts_first_line_and_font_stretch_hyphens_list_markers() {
    let mut measurer = TextMeasurer::new();
    let style = TextStyle {
        font_size: 16.0,
        ..TextStyle::default()
    };
    let text = "Indented paragraph first line shifts cleanly right relative to line two.";
    let plain =
        measurer.build_layout_with_indent(text, &style, Some(220.0), TextDirection::Auto, 0.0);
    let indented =
        measurer.build_layout_with_indent(text, &style, Some(220.0), TextDirection::Auto, 32.0);
    let mut plain_lines = plain.lines();
    let mut ind_lines = indented.lines();
    let p0 = some(plain_lines.next(), "p0").metrics().offset;
    let i0 = some(ind_lines.next(), "i0").metrics().offset;
    let i1 = some(ind_lines.next(), "i1").metrics().offset;
    assert!((i0 - p0 - 32.0).abs() < 0.5, "p0={p0} i0={i0}");
    assert!(i1.abs() < 0.5, "second line must not indent: i1={i1}");

    let stretched = TextStyle {
        font_stretch_pct: 125.0,
        ..style
    };
    let s_m = measurer.measure_cached("Width", &stretched, None, TextDirection::Auto);
    assert!(s_m.width > 0.0);
    assert_eq!(apply_hyphens("hy\u{00AD}phen", crate::ir::HyphensMode::None), "hyphen");
    assert_eq!(format_list_marker(ListStyleType::Disc, 1).as_deref(), Some("• "));
    assert_eq!(format_list_marker(ListStyleType::Decimal, 3).as_deref(), Some("3. "));
}
