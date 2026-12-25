//! Regression tests for `NodeId` shifting across expand/collapse/hover rebuilds.

use std::sync::Arc;

use crate::anim::{ActiveTransition, AnimValue, EasingFunction};
use crate::css::Stylesheet;
use crate::ir::{Color, ColorSpace, RgbaImage};

use super::*;

fn solid_icon(r: u8, g: u8, b: u8) -> Arc<RgbaImage> {
    Arc::new(RgbaImage {
        width: 2,
        height: 2,
        rgba: [r, g, b, 255].repeat(4),
    })
}

fn build_rows(expanded: bool, vscode: &Arc<RgbaImage>, other: &Arc<RgbaImage>) -> Node {
    let mut rows = vec![
        div()
            .class("flex flex-row w-[400px] h-[24px] bg-[#23a9f2] hover:bg-[#333333]")
            .child(img(Arc::clone(vscode)).class("w-4 h-4"))
            .child(text("VS Code")),
    ];
    if expanded {
        for i in 0..2 {
            rows.push(
                div()
                    .class("flex flex-row w-[220px] h-[20px] bg-[#111111]")
                    .child(button("v").class("w-5 h-5").child(icon(">")))
                    .child(text(format!("Sub {i}"))),
            );
        }
    }
    rows.push(
        div()
            .class("flex flex-row w-[400px] h-[24px] transition-colors duration-300")
            .child(div().class("w-5 h-5").child(icon(">")))
            .child(img(Arc::clone(other)).class("w-4 h-4"))
            .child(text("Antigravity")),
    );
    rows.push(
        div()
            .class("flex flex-row w-[360px] h-[24px] transition-colors duration-300")
            .child(icon("c"))
            .child(text("COSMIC Comp")),
    );
    div().class("flex flex-col w-[400px] h-[200px]").children(rows)
}

fn assert_no_leaks(
    app: &AppState,
    vscode: &Arc<RgbaImage>,
    other: &Arc<RgbaImage>,
    expanded: bool,
    row0_bg: [u8; 4],
) {
    let mut vs_hits = 0usize;
    let mut ot_hits = 0usize;
    let mut row0_bg_hits = 0usize;
    for n in app.resolved() {
        if !n.children.is_empty() {
            assert!(n.image.is_none(), "container {:?} leaked stale image", n.id);
        }
        if let Some(im) = n.image.as_ref() {
            if Arc::ptr_eq(im, vscode) {
                vs_hits += 1;
                assert!((n.bounds.width - 16.0).abs() < 0.5);
            }
            if Arc::ptr_eq(im, other) {
                ot_hits += 1;
                assert!((n.bounds.width - 16.0).abs() < 0.5);
            }
        }
        if n.style.background.to_rgba8_straight() == row0_bg {
            row0_bg_hits += 1;
        }
        if row0_bg != [35, 169, 242, 255] {
            assert_ne!(n.style.background.to_rgba8_straight(), [35, 169, 242, 255]);
        }
        if n.text.as_deref() == Some("COSMIC Comp") {
            assert!(n.image.is_none());
            if let Some(pid) = n.parent
                && let Some(parent) = app.resolved().iter().find(|r| r.id == pid)
            {
                assert!((parent.bounds.width - 360.0).abs() < 0.5);
            }
        }
        if expanded
            && n.text.as_deref() == Some("Sub 0")
            && let Some(pid) = n.parent
            && let Some(parent) = app.resolved().iter().find(|r| r.id == pid)
        {
            assert!((parent.bounds.width - 220.0).abs() < 0.5);
        }
    }
    assert_eq!(vs_hits, 1);
    assert_eq!(ot_hits, 1);
    assert_eq!(row0_bg_hits, 1);
}

#[test]
fn expand_collapse_hover_with_shifted_node_ids_leaks_no_image_style_or_anim() {
    let vscode = solid_icon(35, 169, 242);
    let other = solid_icon(255, 160, 0);
    let mut app = AppState::new(build_rows(false, &vscode, &other), Stylesheet::default());
    assert!(app.layout_frame(400.0, 200.0, 1.0).is_ok());

    let old_img_id = app
        .resolved()
        .iter()
        .find(|n| n.image.as_ref().is_some_and(|i| Arc::ptr_eq(i, &vscode)))
        .map(|n| n.id);
    assert!(old_img_id.is_some());
    if let Some(id) = old_img_id {
        app.start_transition(ActiveTransition {
            node: id,
            property: "background-color".to_owned(),
            from: AnimValue::Color {
                value: Color::from_srgb_u8(35, 169, 242, 255),
                space: ColorSpace::LinearSrgb,
            },
            to: AnimValue::Color {
                value: Color::TRANSPARENT,
                space: ColorSpace::LinearSrgb,
            },
            elapsed_secs: 0.0,
            delay_secs: 0.0,
            duration_secs: 0.3,
            easing: EasingFunction::Linear,
        });
    }

    app.set_root(build_rows(true, &vscode, &other));
    assert!(!app.has_active_animations(), "stale transition survived NodeId shift");
    assert!(app.layout_frame(400.0, 200.0, 1.0).is_ok());
    assert_no_leaks(&app, &vscode, &other, true, [35, 169, 242, 255]);
    assert!(!app.has_active_animations(), "spurious transition started on shifted row");

    app.set_root(build_rows(false, &vscode, &other));
    assert!(app.layout_frame(400.0, 200.0, 1.0).is_ok());
    let _ = app.pointer_move(10.0, 10.0);
    assert!(app.layout_frame(400.0, 200.0, 1.0).is_ok());
    assert_no_leaks(&app, &vscode, &other, false, [51, 51, 51, 255]);
}

#[test]
fn preserve_root_state_prevents_duplicate_element_id_collision_and_keeps_stable_anim() {
    let build = |expanded: bool, opacity_cls: &str| {
        let mut list = div().id("list").class("flex flex-col w-[200px]");
        list = list.child(div().id("badge").class(&format!("w-10 h-10 {opacity_cls}")));
        if expanded {
            list = list.child(div().class("w-10 h-5"));
        }
        div().id("root").child(list)
    };
    let mut app = AppState::new(build(false, "opacity-100"), Stylesheet::default());
    assert!(app.layout_frame(200.0, 100.0, 1.0).is_ok());
    let badge_id = app.root().children[0].children[0].node_id;
    app.start_transition(ActiveTransition {
        node: badge_id,
        property: "opacity".to_owned(),
        from: AnimValue::Number(1.0),
        to: AnimValue::Number(0.5),
        elapsed_secs: 0.0,
        delay_secs: 0.0,
        duration_secs: 0.2,
        easing: EasingFunction::Linear,
    });
    app.set_root(build(true, "opacity-50"));
    assert!(app.has_active_animations(), "keyed element transition must survive sibling insert");

    // Duplicate element_id must never produce duplicate NodeId.
    let dup = div().id("root").child(div().id("badge")).child(div().id("badge"));
    app.set_root(dup);
    assert_ne!(app.root().children[0].node_id, app.root().children[1].node_id);
}

#[test]
fn keyed_row_child_id_is_never_reused_for_new_ancestor_on_rebuild() {
    let frame1 = div().class("flex flex-col w-[200px] h-[120px]").child(
        div()
            .id("row-a")
            .class("flex flex-row w-[200px] h-[24px]")
            .child(div().class("w-4 h-4").child(text("cell"))),
    );
    let mut app = AppState::new(frame1, Stylesheet::default());
    assert!(app.layout_frame(200.0, 120.0, 1.0).is_ok());
    let row_a = &app.root().children[0];
    let row_a_id = row_a.node_id;
    let old_child_id = row_a.children[0].node_id;
    let old_grandchild_id = row_a.children[0].children[0].node_id;

    // Wrap keyed `row-a` in newly inserted unnamed ancestors and prepend a sibling.
    let frame2 = div()
        .class("flex flex-col w-[200px] h-[120px]")
        .child(div().class("h-4"))
        .child(
            div().class("flex flex-col w-[200px]").child(
                div()
                    .id("row-a")
                    .class("flex flex-row w-[200px] h-[24px]")
                    .child(div().class("w-4 h-4").child(text("cell"))),
            ),
        );
    app.set_root(frame2);
    let new_ancestor_id = app.root().children[1].node_id;
    let kept_row_a_id = app.root().children[1].children[0].node_id;
    assert_eq!(kept_row_a_id, row_a_id);
    assert_ne!(new_ancestor_id, old_child_id);
    assert_ne!(new_ancestor_id, old_grandchild_id);
    assert!(app.layout_frame(200.0, 120.0, 1.0).is_ok());

    // Double set_root before layout_frame must also avoid live LayoutTree IDs.
    let live_mid = app.root().children[1].node_id;
    let frame3 = div()
        .class("flex flex-col w-[200px] h-[120px]")
        .child(div().class("h-2"))
        .child(div().id("row-a").class("flex flex-row w-[200px] h-[24px]").child(text("tmp")));
    app.set_root(frame3);
    let frame4 = div()
        .class("flex flex-col w-[200px] h-[120px]")
        .child(div().class("h-2"))
        .child(
            div().class("flex flex-col").child(
                div()
                    .id("row-a")
                    .class("flex flex-row w-[200px] h-[24px]")
                    .child(text("updated")),
            ),
        );
    app.set_root(frame4);
    assert_ne!(app.root().children[1].node_id, live_mid);
    assert!(app.layout_frame(200.0, 120.0, 1.0).is_ok());
}
