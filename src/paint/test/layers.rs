//! Regression tests for stacking layers, transforms, OOM guards, and image blitting.

use std::sync::Arc;

use crate::error::RsswindError;
use crate::ir::{
    BlendMode, Color, ComputedStyle, CornerRadii, FilterOps, MaskSpec, NodeId, ObjectFit,
    OverflowMode, PositionMode, Rect, ResolvedNode, RgbaImage, Transform2D,
};
use crate::layout::build_stacking_order;

use super::*;

fn px(buf: &[u8], w: u32, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * w + x) * 4) as usize;
    [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
}

fn plain_node(id: u64, parent: Option<u64>, bounds: Rect, style: ComputedStyle) -> ResolvedNode {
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

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect {
        x,
        y,
        width,
        height,
    }
}

#[test]
fn stacking_layer_wraps_children_and_hoists_z_popup() {
    let mut parent = plain_node(
        1,
        None,
        rect(0.0, 0.0, 64.0, 64.0),
        ComputedStyle {
            opacity: 0.5,
            overflow_x: OverflowMode::Hidden,
            overflow_y: OverflowMode::Hidden,
            radii: CornerRadii::all(12.0),
            ..ComputedStyle::default()
        },
    );
    parent.children = vec![NodeId(2)];
    let child = plain_node(
        2,
        Some(1),
        rect(0.0, 0.0, 64.0, 64.0),
        ComputedStyle {
            background: Color::BLACK,
            ..ComputedStyle::default()
        },
    );
    let nodes = vec![parent, child];
    let order = build_stacking_order(&nodes);
    let dl = build_display_list(64, 64, Color::WHITE, &nodes, &order, &[]);
    assert!(matches!(dl.commands.get(1), Some(DrawCommand::BeginLayer { .. })));
    assert!(matches!(dl.commands.last(), Some(DrawCommand::EndLayer)));

    let Ok(frame) = rasterize_display_list(&dl) else {
        unreachable!("render failed");
    };
    let center = px(&frame.rgba, 64, 32, 32);
    assert!(center[0] > 150 && center[0] < 220, "child not attenuated: {center:?}");
    assert_eq!(px(&frame.rgba, 64, 0, 0), [255, 255, 255, 255]);

    let mut root = plain_node(10, None, rect(0.0, 0.0, 64.0, 64.0), ComputedStyle::default());
    root.children = vec![NodeId(11), NodeId(13)];
    let mut toolbar =
        plain_node(11, Some(10), rect(0.0, 0.0, 64.0, 16.0), ComputedStyle::default());
    toolbar.children = vec![NodeId(12)];
    let popup = plain_node(
        12,
        Some(11),
        rect(10.0, 10.0, 32.0, 32.0),
        ComputedStyle {
            position: PositionMode::Absolute,
            z_index: Some(50),
            background: Color::from_srgb_u8(220, 38, 38, 255),
            ..ComputedStyle::default()
        },
    );
    let table = plain_node(
        13,
        Some(10),
        rect(0.0, 16.0, 64.0, 48.0),
        ComputedStyle {
            background: Color::from_srgb_u8(37, 99, 235, 255),
            ..ComputedStyle::default()
        },
    );
    let hnodes = vec![root, toolbar, popup, table];
    let horder = build_stacking_order(&hnodes);
    let Ok(hframe) = render_scene(64, 64, Color::WHITE, &hnodes, &horder) else {
        unreachable!("hoist render failed");
    };
    assert_eq!(px(&hframe.rgba, 64, 20, 28), [220, 38, 38, 255]);
}

#[test]
fn transform_moves_scales_and_rotates_painted_pixels() {
    let tnode = plain_node(
        1,
        None,
        rect(10.0, 10.0, 20.0, 10.0),
        ComputedStyle {
            background: Color::from_srgb_u8(16, 185, 129, 255),
            transform: Transform2D {
                translate_x: 24.0,
                translate_y: 12.0,
                ..Transform2D::IDENTITY
            },
            ..ComputedStyle::default()
        },
    );
    let order = build_stacking_order(std::slice::from_ref(&tnode));
    let Ok(moved) = render_scene(64, 64, Color::WHITE, &[tnode], &order) else {
        unreachable!("translate failed");
    };
    assert_eq!(px(&moved.rgba, 64, 20, 15), [255, 255, 255, 255]);
    assert_eq!(px(&moved.rgba, 64, 44, 27), [16, 185, 129, 255]);

    let rot_node = plain_node(
        1,
        None,
        rect(16.0, 26.0, 32.0, 12.0),
        ComputedStyle {
            background: Color::from_srgb_u8(59, 130, 246, 255),
            transform: Transform2D {
                rotate_deg: 90.0,
                scale_x: 1.5,
                scale_y: 1.0,
                ..Transform2D::IDENTITY
            },
            ..ComputedStyle::default()
        },
    );
    let rorder = build_stacking_order(std::slice::from_ref(&rot_node));
    let Ok(rot) = render_scene(64, 64, Color::WHITE, &[rot_node], &rorder) else {
        unreachable!("rotate failed");
    };
    assert_eq!(px(&rot.rgba, 64, 32, 12), [59, 130, 246, 255]);
}

#[test]
fn frame_budget_guards_reject_oversized_and_deep_layers() {
    assert!(matches!(
        checked_frame_bytes(65_535, 65_535),
        Err(RsswindError::InvalidCanvasSize {
            width: 65_535,
            height: 65_535
        })
    ));
    let dl_big = DisplayList {
        width: 65_535,
        height: 65_535,
        commands: Vec::new(),
    };
    assert!(matches!(rasterize_display_list(&dl_big), Err(RsswindError::InvalidCanvasSize { .. })));

    let mut deep_cmds = vec![DrawCommand::Clear(Color::WHITE)];
    for _ in 0..=MAX_LAYER_DEPTH {
        deep_cmds.push(DrawCommand::BeginLayer {
            opacity: 0.9,
            blur_radius: 0.0,
            filters: FilterOps::default(),
            blend_mode: BlendMode::Normal,
            mask: MaskSpec::None,
            mask_mode: crate::ir::MaskMode::Alpha,
            mask_rect: Rect::ZERO,
            mask_size: crate::ir::BgSize::Auto,
            mask_position: [0.0, 0.0],
            mask_repeat: crate::ir::BgRepeat::Repeat,
            mask_composite: crate::ir::MaskComposite::Add,
            drop_shadows: Vec::new(),
            clip_rect: None,
            clip_radii: None,
            transform: Transform2D::IDENTITY,
        });
    }
    let dl_deep = DisplayList {
        width: 16,
        height: 16,
        commands: deep_cmds,
    };
    assert!(matches!(
        rasterize_display_list(&dl_deep),
        Err(RsswindError::InvalidCanvasSize { .. })
    ));
}

#[test]
fn image_blit_supports_object_fit_and_rounded_clip() {
    let img = Arc::new(RgbaImage {
        width: 2,
        height: 1,
        rgba: vec![255, 0, 0, 255, 0, 0, 255, 255],
    });
    let mut node = plain_node(
        1,
        None,
        rect(0.0, 0.0, 32.0, 32.0),
        ComputedStyle {
            object_fit: ObjectFit::Contain,
            radii: CornerRadii::all(4.0),
            ..ComputedStyle::default()
        },
    );
    node.image = Some(Arc::clone(&img));
    let order = build_stacking_order(std::slice::from_ref(&node));
    let Ok(frame) = render_scene(32, 32, Color::WHITE, &[node], &order) else {
        unreachable!("image render failed");
    };
    assert_eq!(px(&frame.rgba, 32, 16, 2), [255, 255, 255, 255]);
    assert!(px(&frame.rgba, 32, 6, 16)[0] > 200);
    assert!(px(&frame.rgba, 32, 26, 16)[2] > 200);
    assert!(resolve_object_fit(rect(0.0, 0.0, 10.0, 10.0), 20, 10, ObjectFit::Cover).1[2] < 1.0);
}

#[test]
fn cpu_hidpi_scaling_and_relative_popup_hoisting() {
    let box_node = plain_node(
        1,
        None,
        rect(10.0, 10.0, 20.0, 20.0),
        ComputedStyle {
            background: Color::from_srgb_u8(16, 185, 129, 255),
            ..ComputedStyle::default()
        },
    );
    let order = build_stacking_order(std::slice::from_ref(&box_node));
    for scale in [1.25_f32, 1.5, 2.0, 2.5] {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let (pw, ph) = ((40.0 * scale).round() as u32, (40.0 * scale).round() as u32);
        let dl =
            build_display_list(pw, ph, Color::WHITE, std::slice::from_ref(&box_node), &order, &[]);
        let opts = RasterOptions {
            dpi_scale: scale,
            fonts: &[],
        };
        let Ok(frame) = rasterize_display_list_with_options(&dl, &opts) else {
            unreachable!("HiDPI raster failed at {scale}");
        };
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let sample_x = (25.0 * scale).round() as u32;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let sample_y = (25.0 * scale).round() as u32;
        assert_eq!(px(&frame.rgba, pw, sample_x, sample_y), [16, 185, 129, 255], "scale={scale}");
        assert_eq!(px(&frame.rgba, pw, 2, 2), [255, 255, 255, 255], "scale={scale}");
    }

    // `position: relative` (auto z-index) must NOT trap its `z-index: 50` popup behind a sibling.
    let mut root = plain_node(1, None, rect(0.0, 0.0, 64.0, 64.0), ComputedStyle::default());
    root.children = vec![NodeId(2), NodeId(4)];
    let rel = ComputedStyle {
        position: PositionMode::Relative,
        ..ComputedStyle::default()
    };
    let mut wrapper = plain_node(2, Some(1), rect(0.0, 0.0, 64.0, 16.0), rel.clone());
    wrapper.children = vec![NodeId(3)];
    let popup_st = ComputedStyle {
        position: PositionMode::Absolute,
        z_index: Some(50),
        background: Color::from_srgb_u8(220, 38, 38, 255),
        ..ComputedStyle::default()
    };
    let sib_st = ComputedStyle {
        z_index: Some(10),
        background: Color::from_srgb_u8(37, 99, 235, 255),
        ..rel
    };
    let popup = plain_node(3, Some(2), rect(10.0, 10.0, 32.0, 32.0), popup_st);
    let sibling = plain_node(4, Some(1), rect(0.0, 16.0, 64.0, 48.0), sib_st);
    let nodes = vec![root, wrapper, popup, sibling];
    let horder = build_stacking_order(&nodes);
    let Ok(hframe) = render_scene(64, 64, Color::WHITE, &nodes, &horder) else {
        unreachable!("relative popup render failed");
    };
    assert_eq!(px(&hframe.rgba, 64, 20, 28), [220, 38, 38, 255]);
}
