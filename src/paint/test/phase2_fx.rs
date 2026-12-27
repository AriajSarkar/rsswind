//! Phase 2 paint tests for dashed/dotted borders, reverse multi-shadow, `Visibility`, culling,
//! filters, blend modes, `transform-origin`/skew/drop-shadow, and `object-position`.

use std::sync::Arc;

use crate::ir::{
    BlendMode, BorderSide, Borders, BoxShadow, Color, ComputedStyle, CornerRadii, DropShadow,
    FilterOps, LineStyle, NodeId, ObjectFit, Rect, ResolvedNode, RgbaImage, Transform2D,
    Visibility,
};
use crate::layout::build_stacking_order;

use super::*;

fn px(buf: &[u8], w: u32, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * w + x) * 4) as usize;
    [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
}

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect {
        x,
        y,
        width,
        height,
    }
}

fn node(id: u64, parent: Option<u64>, bounds: Rect, style: ComputedStyle) -> ResolvedNode {
    ResolvedNode {
        id: NodeId(id),
        parent: parent.map(NodeId),
        bounds,
        clip_rect: None,
        scroll_offset: [0.0, 0.0],
        content_size: [bounds.width, bounds.height],
        style,
        text: None,
        image: None,
        children: Vec::new(),
    }
}

#[test]
fn dashed_dotted_borders_reverse_multi_shadow_and_visibility() {
    let mut bbuf = vec![255_u8; 80 * 24 * 4];
    let dashed = BorderSide {
        width: 4.0,
        color: Color::BLACK,
        style: LineStyle::Dashed,
    };
    paint_borders(
        &mut bbuf,
        80,
        24,
        rect(4.0, 4.0, 72.0, 16.0),
        CornerRadii::all(6.0),
        Borders {
            top: dashed,
            right: dashed,
            bottom: dashed,
            left: dashed,
        },
        None,
    );
    let has_gap = (10..70_u32).any(|x| px(&bbuf, 80, x, 5)[0] > 200);
    let has_ink = (10..70_u32).any(|x| px(&bbuf, 80, x, 5)[0] < 80);
    assert!(has_gap && has_ink, "dashed border missing dashes or gaps");

    let mut parent = node(
        1,
        None,
        rect(0.0, 0.0, 40.0, 40.0),
        ComputedStyle {
            background: Color::from_srgb_u8(255, 0, 0, 255),
            visibility: Visibility::Hidden,
            ..ComputedStyle::default()
        },
    );
    parent.children = vec![NodeId(2)];
    let child = node(
        2,
        Some(1),
        rect(10.0, 10.0, 20.0, 20.0),
        ComputedStyle {
            background: Color::from_srgb_u8(16, 185, 129, 255),
            visibility: Visibility::Visible,
            ..ComputedStyle::default()
        },
    );
    let nodes = vec![parent, child];
    let order = build_stacking_order(&nodes);
    let Ok(frame) = render_scene(40, 40, Color::WHITE, &nodes, &order) else {
        unreachable!("visibility render failed");
    };
    assert_eq!(px(&frame.rgba, 40, 2, 2), [255, 255, 255, 255]);
    assert_eq!(px(&frame.rgba, 40, 20, 20), [16, 185, 129, 255]);

    let visible_node = node(
        1,
        None,
        rect(10.0, 10.0, 20.0, 20.0),
        ComputedStyle {
            box_shadows: vec![
                BoxShadow {
                    spread: 4.0,
                    color: Color::from_srgb_u8(0, 255, 0, 255),
                    ..BoxShadow::default()
                },
                BoxShadow {
                    spread: 6.0,
                    color: Color::from_srgb_u8(255, 0, 0, 255),
                    ..BoxShadow::default()
                },
            ],
            ..ComputedStyle::default()
        },
    );
    let vorder = build_stacking_order(std::slice::from_ref(&visible_node));
    let dl = build_display_list(40, 40, Color::WHITE, &[visible_node], &vorder, &[]);
    let shadows: Vec<f32> = dl
        .commands
        .iter()
        .filter_map(|cmd| match cmd {
            DrawCommand::BoxShadow {
                shadow,
                ..
            } => Some(shadow.spread),
            _ => None,
        })
        .collect();
    assert_eq!(shadows, vec![6.0, 4.0], "first CSS shadow must emit last (paint on top)");
    assert!(
        !DrawCommand::BackdropBlur {
            rect: rect(200.0, 200.0, 20.0, 20.0),
            radii: CornerRadii::ZERO,
            blur_radius: 4.0,
            filters: FilterOps::default(),
            clip: None,
        }
        .is_visible_in(rect(0.0, 0.0, 100.0, 100.0))
    );
}

#[test]
fn horizontal_overlay_scrollbar_emits_and_paints() {
    let hnode = node(
        1,
        None,
        rect(0.0, 0.0, 80.0, 40.0),
        ComputedStyle {
            overflow_x: crate::ir::OverflowMode::Auto,
            scrollbar: crate::ir::ScrollbarStyle {
                width: crate::ir::ScrollbarWidth::Thin,
                thumb_color: Some(Color::from_srgb_u8(220, 38, 38, 255)),
                hover_thumb_color: None,
                track_color: Some(Color::from_srgb_u8(30, 41, 59, 180)),
                gutter_stable: false,
            },
            ..ComputedStyle::default()
        },
    );
    let hnode = ResolvedNode {
        content_size: [240.0, 40.0],
        scroll_offset: [80.0, 0.0],
        ..hnode
    };
    let order = build_stacking_order(std::slice::from_ref(&hnode));
    let dl = build_display_list(80, 40, Color::WHITE, std::slice::from_ref(&hnode), &order, &[]);
    assert!(dl.commands.iter().any(|c| matches!(c, DrawCommand::OverlayScrollbarH { .. })));
    let Ok(frame) = render_scene(80, 40, Color::WHITE, &[hnode], &order) else {
        unreachable!("horizontal scrollbar render failed");
    };
    let thumb_px = px(&frame.rgba, 80, 36, 35);
    assert!(thumb_px[0] > 180 && thumb_px[1] < 80, "horizontal thumb missing: {thumb_px:?}");
    let outside_px = px(&frame.rgba, 80, 36, 10);
    assert_eq!(outside_px, [255, 255, 255, 255]);
}

#[test]
fn filters_blend_modes_transform_origin_shadow_and_object_position() {
    let mut fbuf = vec![200, 100, 50, 255];
    apply_filter_ops_rgba(
        &mut fbuf,
        1,
        1,
        FilterOps {
            grayscale: 1.0,
            ..FilterOps::default()
        },
    );
    assert!(fbuf[0].abs_diff(fbuf[1]) <= 1 && fbuf[1].abs_diff(fbuf[2]) <= 1);
    assert!(blend_channel(0.5, 0.5, BlendMode::Multiply) < 0.3);
    assert!(blend_channel(0.5, 0.5, BlendMode::Screen) > 0.7);

    let (nr, nuv) =
        resolve_object_fit_pos(rect(0.0, 0.0, 100.0, 100.0), 40, 20, ObjectFit::None, [1.0, 0.0]);
    assert!((nr.x - 60.0).abs() < 0.5 && nr.y.abs() < 0.5 && (nuv[2] - 1.0).abs() < 0.01);
    let (sd, _) = resolve_object_fit_pos(
        rect(0.0, 0.0, 100.0, 100.0),
        20,
        10,
        ObjectFit::ScaleDown,
        [0.5, 0.5],
    );
    assert!((sd.width - 20.0).abs() < 0.5);

    let shifted = node(
        1,
        None,
        rect(10.0, 10.0, 16.0, 16.0),
        ComputedStyle {
            background: Color::from_srgb_u8(59, 130, 246, 255),
            drop_shadows: vec![DropShadow {
                offset_x: 2.0,
                offset_y: 2.0,
                blur: 0.0,
                color: Color::from_srgb_u8(220, 38, 38, 255),
            }],
            transform: Transform2D {
                translate_x: 24.0,
                origin_x: 0.0,
                origin_y: 0.0,
                ..Transform2D::IDENTITY
            },
            ..ComputedStyle::default()
        },
    );
    let order = build_stacking_order(std::slice::from_ref(&shifted));
    let Ok(frame) = render_scene(64, 64, Color::WHITE, &[shifted], &order) else {
        unreachable!("transformed shadow failed");
    };
    assert_eq!(px(&frame.rgba, 64, 18, 18), [255, 255, 255, 255]);
    let s_px = px(&frame.rgba, 64, 51, 27);
    assert!(s_px[0] > 180 && s_px[2] < 80, "drop shadow did not follow transform: {s_px:?}");

    let mut img_node = node(
        1,
        None,
        rect(0.0, 0.0, 20.0, 20.0),
        ComputedStyle {
            object_fit: ObjectFit::Contain,
            object_position: [0.0, 1.0],
            ..ComputedStyle::default()
        },
    );
    img_node.image = Some(Arc::new(RgbaImage {
        width: 2,
        height: 1,
        rgba: vec![255, 0, 0, 255, 0, 0, 255, 255],
    }));
    let iorder = build_stacking_order(std::slice::from_ref(&img_node));
    let Ok(iframe) = render_scene(20, 20, Color::WHITE, &[img_node], &iorder) else {
        unreachable!("object-position render failed");
    };
    assert_eq!(px(&iframe.rgba, 20, 10, 2), [255, 255, 255, 255]);
    assert!(px(&iframe.rgba, 20, 4, 18)[0] > 200);
}

#[test]
fn backdrop_filter_opacity_scales_alpha_preserving_rgb() {
    let mut op_buf = [200_u8, 100, 50, 255].repeat(4);
    crate::paint::apply_backdrop_filters(
        &mut op_buf,
        2,
        2,
        rect(0.0, 0.0, 2.0, 2.0),
        CornerRadii::ZERO,
        FilterOps {
            opacity: 0.5,
            ..FilterOps::default()
        },
        None,
    );
    assert!((126..=129).contains(&op_buf[3]));
    assert_eq!((op_buf[0], op_buf[1], op_buf[2]), (200, 100, 50));

    let mut zero_a = [200_u8, 100, 50, 0];
    apply_filter_ops_rgba(
        &mut zero_a,
        1,
        1,
        FilterOps {
            opacity: 0.5,
            ..FilterOps::default()
        },
    );
    assert_eq!(zero_a[3], 0);
}
