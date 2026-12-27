//! Phase 7B regression tests for unified scrollbar hit/drag/per-axis display list state, square
//! outlines, `LineStyle::{Double, Wavy}`, `sr_only`, and `BackgroundClip::PaddingBox`.

use crate::ir::{
    BackgroundClip, BorderSide, Borders, Color, ComputedStyle, CornerRadii, LineStyle, NodeId,
    Outline, OverflowMode, Rect, ResolvedNode, ScrollbarStyle, ScrollbarWidth, TEXT_DECO_UNDERLINE,
    TextStyle,
};
use crate::layout::build_stacking_order;
use crate::paint::{
    DrawCommand, ScrollbarAxis, ScrollbarHit, ScrollbarInteractionState,
    build_display_list_with_scrollbars, compute_horizontal_scrollbar_ex,
    compute_vertical_scrollbar_ex, hit_test_scrollbar, paint_borders, paint_outline,
    render_styled_text, resolve_scrollbar_colors, scroll_for_thumb_drag, scrollbar_corner_reserve,
};

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect {
        x,
        y,
        width,
        height,
    }
}

fn px(buf: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * width + x) * 4) as usize;
    [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
}

fn node(
    id: u64,
    parent: Option<u64>,
    bounds: Rect,
    content_size: [f32; 2],
    style: ComputedStyle,
    children: Vec<NodeId>,
) -> ResolvedNode {
    ResolvedNode {
        id: NodeId(id),
        parent: parent.map(NodeId),
        bounds,
        clip_rect: None,
        scroll_offset: [0.0, 0.0],
        content_size,
        style,
        text: None,
        image: None,
        children,
    }
}

#[test]
fn scrollbar_hit_test_drag_corner_dead_zone_and_colors() {
    let vp = rect(0.0, 0.0, 120.0, 80.0);
    let hover_color = Color::from_srgb_u8(203, 213, 225, 220);
    let style = ScrollbarStyle {
        width: ScrollbarWidth::Auto,
        thumb_color: Some(Color::from_srgb_u8(100, 116, 139, 180)),
        hover_thumb_color: Some(hover_color),
        track_color: None,
        gutter_stable: false,
    };
    let (content, scroll) = ([360.0, 320.0], [80.0, 80.0]);
    let (reserve, idle) =
        (scrollbar_corner_reserve(style, true, false), ScrollbarInteractionState::Idle);
    let vg = compute_vertical_scrollbar_ex(vp, content[1], scroll[1], style, idle, reserve);
    let hg = compute_horizontal_scrollbar_ex(vp, content[0], scroll[0], style, idle, reserve);
    let (Some(vg), Some(hg)) = (vg, hg) else {
        unreachable!("missing scrollbar geometry");
    };
    let hit = |pt: [f32; 2]| hit_test_scrollbar(vp, content, scroll, style, pt, None, None);
    assert_eq!(hit([119.0, 79.0]), None, "corner dead-zone must not hit");
    assert_eq!(
        hit([vg.thumb.x + 2.0, vg.thumb.y + 2.0]),
        Some((ScrollbarAxis::Vertical, ScrollbarHit::Thumb))
    );
    assert_eq!(
        hit([vg.track.x + 2.0, vg.track.y + 1.0]),
        Some((ScrollbarAxis::Vertical, ScrollbarHit::TrackBefore))
    );
    assert_eq!(
        hit([vg.track.x + 2.0, vg.track.y + vg.track.height - 1.0]),
        Some((ScrollbarAxis::Vertical, ScrollbarHit::TrackAfter))
    );
    assert_eq!(
        hit([hg.thumb.x + 2.0, hg.thumb.y + 2.0]),
        Some((ScrollbarAxis::Horizontal, ScrollbarHit::Thumb))
    );

    let drag = |pos: f32| {
        scroll_for_thumb_drag(
            vp,
            content[1],
            style,
            ScrollbarAxis::Vertical,
            pos,
            0.0,
            true,
            reserve,
        )
    };
    assert_eq!(drag(-50.0), 0.0);
    assert!((drag(500.0) - (content[1] - vp.height)).abs() < 0.01);
    let (_, idle_thumb) = resolve_scrollbar_colors(style, idle);
    let (_, hover_thumb) = resolve_scrollbar_colors(style, ScrollbarInteractionState::Hovered);
    let (_, active_thumb) = resolve_scrollbar_colors(style, ScrollbarInteractionState::Active);
    assert_eq!(hover_thumb, hover_color);
    assert!(active_thumb.a >= hover_thumb.a && hover_thumb.a > idle_thumb.a);
}

#[test]
fn display_list_propagates_per_axis_scrollbar_state_to_nested_block() {
    let nodes = [
        node(
            1,
            None,
            rect(0.0, 0.0, 200.0, 200.0),
            [200.0, 200.0],
            ComputedStyle::default(),
            vec![NodeId(2)],
        ),
        node(
            2,
            Some(1),
            rect(0.0, 0.0, 120.0, 80.0),
            [300.0, 300.0],
            ComputedStyle {
                overflow_x: OverflowMode::Auto,
                overflow_y: OverflowMode::Auto,
                ..ComputedStyle::default()
            },
            Vec::new(),
        ),
    ];
    let order = build_stacking_order(&nodes);
    let dl = build_display_list_with_scrollbars(
        200,
        200,
        Color::WHITE,
        &nodes,
        &order,
        Some((NodeId(2), ScrollbarAxis::Vertical)),
        Some((NodeId(2), ScrollbarAxis::Vertical)),
    );
    let v_cmd = dl.commands.iter().find(|c| matches!(c, DrawCommand::OverlayScrollbar { .. }));
    let h_cmd = dl.commands.iter().find(|c| matches!(c, DrawCommand::OverlayScrollbarH { .. }));
    match (v_cmd, h_cmd) {
        (
            Some(DrawCommand::OverlayScrollbar {
                hovered: vh,
                active: va,
                reserve_corner: vr,
                ..
            }),
            Some(DrawCommand::OverlayScrollbarH {
                hovered: hh,
                active: ha,
                reserve_corner: hr,
                ..
            }),
        ) => {
            assert!(*vh && *va && *vr > 0.0);
            assert!(!*hh && !*ha && *hr > 0.0);
        }
        _ => unreachable!("expected both V and H scrollbar commands"),
    }
}

#[test]
fn outline_keeps_square_corners_when_radii_zero() {
    let mut buf = vec![0_u8; 32 * 32 * 4];
    paint_outline(
        &mut buf,
        32,
        32,
        rect(10.0, 10.0, 12.0, 12.0),
        CornerRadii::ZERO,
        Outline {
            width: 2.0,
            offset: 4.0,
            color: Color::from_srgb_u8(255, 0, 0, 255),
            style: LineStyle::Solid,
        },
        None,
    );
    assert_eq!(px(&buf, 32, 4, 4)[3], 255);
    assert_eq!(px(&buf, 32, 8, 8)[3], 0);
}

#[test]
fn double_and_wavy_border_and_text_decorations_paint() {
    let solid = |width: f32, style: LineStyle, color: Color| BorderSide {
        width,
        color,
        style,
    };
    let mut border_buf = vec![0_u8; 40 * 40 * 4];
    let side = solid(6.0, LineStyle::Double, Color::from_srgb_u8(0, 0, 255, 255));
    paint_borders(
        &mut border_buf,
        40,
        40,
        rect(4.0, 4.0, 32.0, 32.0),
        CornerRadii::ZERO,
        Borders {
            top: side,
            right: side,
            bottom: side,
            left: side,
        },
        None,
    );
    assert!(px(&border_buf, 40, 20, 4)[3] > 200);
    assert_eq!(px(&border_buf, 40, 20, 7)[3], 0);
    assert!(px(&border_buf, 40, 20, 9)[3] > 200);

    let mut wavy_buf = vec![255_u8; 120 * 40 * 4];
    let wavy_style = TextStyle {
        font_size: 16.0,
        color: Color::BLACK,
        decoration_line: TEXT_DECO_UNDERLINE,
        decoration_style: LineStyle::Wavy,
        decoration_color: Some(Color::from_srgb_u8(220, 38, 38, 255)),
        decoration_thickness: Some(1.5),
        ..TextStyle::default()
    };
    render_styled_text(
        &mut wavy_buf,
        120,
        40,
        rect(4.0, 4.0, 112.0, 32.0),
        "Underline",
        &wavy_style,
        crate::ir::TextAaMode::GrayscaleStemDarkened,
        None,
        &mut parley::FontContext::new(),
        &mut parley::LayoutContext::new(),
    );
    let red_px = (0..40_u32)
        .flat_map(|y| (4..90_u32).map(move |x| (x, y)))
        .filter(|&(x, y)| {
            let p = px(&wavy_buf, 120, x, y);
            p[0] > 180 && p[1] < 120 && p[2] < 120
        })
        .count();
    assert!(red_px > 10, "wavy underline red_px={red_px}");
}

#[test]
fn sr_only_emits_no_commands_and_background_clip_padding_box() {
    let mut hidden = node(
        1,
        None,
        rect(0.0, 0.0, 100.0, 40.0),
        [100.0, 40.0],
        ComputedStyle {
            sr_only: true,
            background: Color::BLACK,
            ..ComputedStyle::default()
        },
        Vec::new(),
    );
    hidden.text = Some("Hidden".to_owned());
    let h_order = build_stacking_order(std::slice::from_ref(&hidden));
    let h_dl =
        build_display_list_with_scrollbars(100, 40, Color::WHITE, &[hidden], &h_order, None, None);
    assert_eq!(h_dl.commands.len(), 1);

    let b = BorderSide {
        width: 4.0,
        color: Color::WHITE,
        style: LineStyle::Solid,
    };
    let style = ComputedStyle {
        background: Color::BLACK,
        background_clip: BackgroundClip::PaddingBox,
        borders: Borders {
            top: b,
            right: b,
            bottom: b,
            left: b,
        },
        ..ComputedStyle::default()
    };
    let padded = node(2, None, rect(0.0, 0.0, 100.0, 60.0), [100.0, 60.0], style, Vec::new());
    let p_order = build_stacking_order(std::slice::from_ref(&padded));
    let p_dl =
        build_display_list_with_scrollbars(100, 60, Color::WHITE, &[padded], &p_order, None, None);
    let fill = p_dl.commands.iter().find_map(|c| match c {
        DrawCommand::FillRect {
            rect,
            ..
        } => Some(*rect),
        _ => None,
    });
    assert_eq!(fill, Some(rect(4.0, 4.0, 92.0, 52.0)));
}
