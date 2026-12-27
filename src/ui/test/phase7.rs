//! Phase 7B runtime tests: interactive scrollbars, overscroll chaining, smooth scroll, and snap.

use crate::css::MediaEnv;
use crate::ir::{
    ComputedStyle, EdgeSizes, NodeId, OverflowMode, OverscrollBehavior, Rect, ResolvedNode,
    ScrollBehavior, ScrollSnapAlign, ScrollSnapType, ScrollbarStyle, ScrollbarWidth,
};
use crate::paint::ScrollbarAxis;
use crate::ui::{AppState, div, scroll_view};

fn make_rn(
    id: u64,
    parent: Option<u64>,
    bounds: Rect,
    content_size: [f32; 2],
    style: ComputedStyle,
    children: Vec<u64>,
) -> ResolvedNode {
    ResolvedNode {
        id: NodeId(id),
        parent: parent.map(NodeId),
        bounds,
        clip_rect: Some(bounds),
        scroll_offset: [0.0, 0.0],
        content_size,
        style,
        text: None,
        image: None,
        children: children.into_iter().map(NodeId).collect(),
    }
}

fn scroll_style() -> ComputedStyle {
    ComputedStyle {
        overflow_x: OverflowMode::Auto,
        overflow_y: OverflowMode::Auto,
        scrollbar: ScrollbarStyle {
            width: ScrollbarWidth::Auto,
            ..ScrollbarStyle::default()
        },
        ..ComputedStyle::default()
    }
}

#[test]
fn scrollbar_hover_track_jump_thumb_drag_and_corner_reserve() {
    let root = scroll_view().node_id(NodeId(1));
    let mut app = AppState::new(root, crate::css::Stylesheet::default());
    let bounds = Rect {
        x: 0.0,
        y: 0.0,
        width: 200.0,
        height: 200.0,
    };
    app.set_resolved(
        vec![make_rn(1, None, bounds, [600.0, 800.0], scroll_style(), Vec::new())],
        Vec::new(),
    );

    // Hover vertical track right side (x=194, y=40 is inside thumb).
    let mv = app.pointer_move(194.0, 40.0);
    assert!(mv.needs_redraw);
    assert_eq!(app.hovered_scrollbar(), Some((NodeId(1), ScrollbarAxis::Vertical)));

    // Grab thumb and drag outside track bounds (x=300, y=140).
    let down = app.pointer_down(194.0, 40.0);
    assert!(down.needs_redraw);
    assert!(app.active_scrollbar_drag().is_some());
    let drag = app.pointer_move(300.0, 140.0);
    assert!(drag.needs_redraw);
    assert!(app.scroll_offset(NodeId(1))[1] > 100.0);

    // TrackBefore page jump after releasing drag.
    assert!(app.pointer_up(300.0, 140.0).needs_redraw);
    assert!(app.active_scrollbar_drag().is_none());
    let before = app.scroll_offset(NodeId(1))[1];
    let jump = app.pointer_down(194.0, 5.0);
    assert!(jump.needs_redraw);
    assert!(app.scroll_offset(NodeId(1))[1] < before);

    // Hovering + `pointer_leave` clears transient scrollbar hover and active states.
    assert!(app.pointer_leave().needs_redraw);
    assert!(app.hovered_scrollbar().is_none());
    assert!(app.active().is_none());
}

#[test]
fn overscroll_chaining_respects_auto_vs_contain_and_none() {
    for (mode, expect_outer_moved) in [
        (OverscrollBehavior::Auto, true),
        (OverscrollBehavior::Contain, false),
        (OverscrollBehavior::None, false),
    ] {
        let root = scroll_view().node_id(NodeId(1)).child(scroll_view().node_id(NodeId(2)));
        let mut app = AppState::new(root, crate::css::Stylesheet::default());
        let vp = Rect {
            x: 0.0,
            y: 0.0,
            width: 200.0,
            height: 200.0,
        };
        let mut inner = scroll_style();
        inner.overscroll_y = mode;
        app.set_resolved(
            vec![
                make_rn(1, None, vp, [200.0, 600.0], scroll_style(), vec![2]),
                make_rn(2, Some(1), vp, [200.0, 300.0], inner, Vec::new()),
            ],
            Vec::new(),
        );
        // Inner scroller hits bottom at y=100, remainder=50.
        let _ = app.wheel_scroll(50.0, 50.0, 0.0, 150.0);
        assert_eq!(app.scroll_offset(NodeId(2))[1], 100.0);
        if expect_outer_moved {
            assert_eq!(app.scroll_offset(NodeId(1))[1], 50.0);
        } else {
            assert_eq!(app.scroll_offset(NodeId(1))[1], 0.0);
        }
    }
}

#[test]
fn smooth_scroll_and_scroll_snap_animate_and_snap_to_child() {
    let root = scroll_view()
        .node_id(NodeId(1))
        .child(div().node_id(NodeId(2)))
        .child(div().node_id(NodeId(3)));
    let mut app = AppState::new(root, crate::css::Stylesheet::default());
    let mut sc = scroll_style();
    sc.scroll_behavior = ScrollBehavior::Smooth;
    sc.scroll_snap_type = ScrollSnapType::YMandatory;
    sc.scroll_padding = EdgeSizes::all(10.0);
    let snap_child = ComputedStyle {
        scroll_snap_align: ScrollSnapAlign::Start,
        ..ComputedStyle::default()
    };
    let vp = Rect {
        x: 0.0,
        y: 0.0,
        width: 200.0,
        height: 200.0,
    };
    app.set_resolved(
        vec![
            make_rn(1, None, vp, [200.0, 600.0], sc, vec![2, 3]),
            make_rn(
                2,
                Some(1),
                Rect {
                    x: 0.0,
                    y: 0.0,
                    width: 200.0,
                    height: 150.0,
                },
                [200.0, 150.0],
                snap_child.clone(),
                Vec::new(),
            ),
            make_rn(
                3,
                Some(1),
                Rect {
                    x: 0.0,
                    y: 150.0,
                    width: 200.0,
                    height: 150.0,
                },
                [200.0, 150.0],
                snap_child,
                Vec::new(),
            ),
        ],
        Vec::new(),
    );
    let _ = app.wheel_scroll(50.0, 50.0, 0.0, 120.0);
    assert!(app.has_active_animations());
    assert!(app.tick_animations(16.0));
    let mid = app.scroll_offset(NodeId(1))[1];
    assert!(mid > 0.0 && mid < 140.0, "expected mid-easing offset, got {mid}");
    for _ in 0..40 {
        let _ = app.tick_animations(32.0);
    }
    assert!(!app.has_active_animations());
    // Snaps to child 3 top (150) - scroll_padding.top (10) = 140.
    assert!((app.scroll_offset(NodeId(1))[1] - 140.0).abs() < 0.5);

    // Reduced motion jumps straight to target.
    app.set_media_env(MediaEnv {
        prefers_reduced_motion: true,
        ..MediaEnv::default()
    });
    let _ = app.wheel_scroll(50.0, 50.0, 0.0, -140.0);
    assert!(app.tick_animations(16.0));
    assert!((app.scroll_offset(NodeId(1))[1] - 0.0).abs() < 0.5);
}
