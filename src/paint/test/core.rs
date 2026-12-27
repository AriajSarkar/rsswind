//! Unit tests for the M2 `vello_cpu` paint pipeline.

use crate::error::RsswindError;
use crate::ir::{
    BorderSide, Borders, BoxShadow, Color, ColorSpace, ComputedStyle, CornerRadii, DropShadow,
    Gradient, GradientStop, LineStyle, MaskSpec, NodeId, Outline, OverflowMode, Rect, ResolvedNode,
    ScrollbarStyle, ScrollbarWidth, StackingItem, TextAaMode, TextShadow,
};
use crate::layout::LayoutRect;

use super::*;

fn px(buf: &[u8], w: u32, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * w + x) * 4) as usize;
    [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
}

#[test]
fn renders_deterministic_rounded_box() {
    let card = PaintBox::new(
        LayoutRect {
            x: 8.0,
            y: 8.0,
            width: 48.0,
            height: 48.0,
        },
        RgbaColor::rgb(59, 130, 246),
    )
    .with_radius(10.0);

    let bg = RgbaColor::rgb(15, 23, 42);
    let Ok(frame_a) = render_boxes(64, 64, bg, &[card]) else {
        unreachable!("render failed");
    };
    let Ok(frame_b) = render_boxes(64, 64, bg, &[card]) else {
        unreachable!("render failed");
    };

    assert_eq!(frame_a, frame_b);
    assert_eq!(frame_a.rgba.len(), 64 * 64 * 4);
    assert_eq!(px(&frame_a.rgba, 64, 0, 0), [15, 23, 42, 255]);
    assert_eq!(px(&frame_a.rgba, 64, 32, 32), [59, 130, 246, 255]);
}

#[test]
fn rejects_zero_canvas_size() {
    let err = render_boxes(0, 16, RgbaColor::rgb(0, 0, 0), &[]);
    assert!(matches!(
        err,
        Err(RsswindError::InvalidCanvasSize {
            width: 0,
            height: 16
        })
    ));
}

#[test]
fn oklch_midpoint_keeps_higher_chroma_than_srgb() {
    let blue = Color::from_srgb_u8(37, 99, 235, 255);
    let amber = Color::from_srgb_u8(245, 158, 11, 255);
    let mid_srgb = interpolate_color(blue, amber, 0.5, ColorSpace::Srgb, HueArc::Shorter);
    let mid_oklch = interpolate_color(blue, amber, 0.5, ColorSpace::Oklch, HueArc::Shorter);
    assert!(color_to_oklch(mid_oklch)[1] > color_to_oklch(mid_srgb)[1] + 0.04);

    let longer = interpolate_hue(10.0, 350.0, 0.5, HueArc::Longer);
    let shorter = interpolate_hue(10.0, 350.0, 0.5, HueArc::Shorter);
    assert!((longer - 180.0).abs() < 1.0);
    assert!((shorter - 0.0).abs() < 1.0 || (shorter - 360.0).abs() < 1.0);
}

#[test]
fn erf_outer_and_inset_shadows_are_symmetric_and_fall_off() {
    let bounds = Rect {
        x: 20.0,
        y: 20.0,
        width: 24.0,
        height: 24.0,
    };
    let mut outer = vec![255_u8; 64 * 64 * 4];
    paint_box_shadow(
        &mut outer,
        64,
        64,
        bounds,
        CornerRadii::all(6.0),
        BoxShadow {
            offset_x: 0.0,
            offset_y: 0.0,
            blur: 10.0,
            spread: 0.0,
            color: Color::from_srgb_u8(0, 0, 0, 255),
            inset: false,
        },
        None,
    );
    assert_eq!(px(&outer, 64, 17, 32), px(&outer, 64, 46, 32));
    assert!(px(&outer, 64, 18, 32)[0] < px(&outer, 64, 12, 32)[0]);
    assert_eq!(px(&outer, 64, 32, 32), [255, 255, 255, 255]);

    let mut inset = vec![255_u8; 64 * 64 * 4];
    paint_box_shadow(
        &mut inset,
        64,
        64,
        bounds,
        CornerRadii::all(6.0),
        BoxShadow {
            offset_x: 0.0,
            offset_y: 0.0,
            blur: 10.0,
            spread: 0.0,
            color: Color::from_srgb_u8(0, 0, 0, 255),
            inset: true,
        },
        None,
    );
    assert_eq!(px(&inset, 64, 10, 32), [255, 255, 255, 255]);
    assert!(px(&inset, 64, 21, 32)[0] < px(&inset, 64, 32, 32)[0]);
}

#[test]
fn mixed_borders_clamp_radii_and_outline_is_layout_free() {
    let clamped = clamp_corner_radii(20.0, 20.0, CornerRadii::all(16.0));
    assert!((clamped.top_left - 10.0).abs() < 1e-4);

    let mut buf = vec![255_u8; 64 * 64 * 4];
    let rect = Rect {
        x: 16.0,
        y: 16.0,
        width: 32.0,
        height: 32.0,
    };
    let borders = Borders {
        top: BorderSide {
            width: 6.0,
            color: Color::from_srgb_u8(220, 38, 38, 255),
            style: LineStyle::Solid,
        },
        right: BorderSide {
            width: 2.0,
            color: Color::from_srgb_u8(22, 163, 74, 255),
            style: LineStyle::Solid,
        },
        bottom: BorderSide {
            width: 2.0,
            color: Color::from_srgb_u8(37, 99, 235, 255),
            style: LineStyle::Solid,
        },
        left: BorderSide {
            width: 2.0,
            color: Color::from_srgb_u8(234, 179, 8, 255),
            style: LineStyle::Solid,
        },
    };
    paint_borders(&mut buf, 64, 64, rect, CornerRadii::all(8.0), borders, None);
    assert!(px(&buf, 64, 32, 19)[0] > 200);
    assert_eq!(px(&buf, 64, 32, 32), [255, 255, 255, 255]);

    paint_outline(
        &mut buf,
        64,
        64,
        rect,
        CornerRadii::all(8.0),
        Outline {
            width: 3.0,
            offset: 4.0,
            color: Color::from_srgb_u8(59, 130, 246, 255),
            style: LineStyle::Solid,
        },
        None,
    );
    assert!(px(&buf, 64, 32, 10)[2] > 200);
    assert_eq!(px(&buf, 64, 32, 14), [255, 255, 255, 255]);
}

#[test]
fn backdrop_blur_and_mask_and_drop_shadow_work() {
    let mut buf = vec![0_u8; 64 * 64 * 4];
    for y in 0..64_u32 {
        for x in 0..64_u32 {
            let i = ((y * 64 + x) * 4) as usize;
            let c = if x < 32 {
                255
            } else {
                0
            };
            buf[i..i + 4].copy_from_slice(&[c, 0, 255 - c, 255]);
        }
    }
    let rect = Rect {
        x: 16.0,
        y: 16.0,
        width: 32.0,
        height: 32.0,
    };
    apply_backdrop_blur(&mut buf, 64, 64, rect, CornerRadii::all(4.0), 12.0, None);
    let edge = px(&buf, 64, 31, 32);
    assert!(edge[0] < 240 && edge[2] > 20);
    assert_eq!(px(&buf, 64, 31, 4), [255, 0, 0, 255]);

    let mut layer = vec![255_u8; 32 * 32 * 4];
    let mask = MaskSpec::LinearGradient(Gradient::Linear {
        angle_deg: 90.0,
        space: ColorSpace::Srgb,
        hue_arc: crate::ir::HueArc::Shorter,
        repeating: false,
        stops: vec![
            GradientStop {
                color: Color::from_srgb_u8(255, 255, 255, 255),
                position: 0.0,
            },
            GradientStop {
                color: Color::TRANSPARENT,
                position: 1.0,
            },
        ],
    });
    apply_mask_to_layer(
        &mut layer,
        32,
        32,
        &mask,
        Rect {
            x: 0.0,
            y: 0.0,
            width: 32.0,
            height: 32.0,
        },
    );
    assert!(px(&layer, 32, 2, 16)[3] > px(&layer, 32, 29, 16)[3]);

    let mut dst = vec![255_u8; 48 * 48 * 4];
    let mut icon = vec![0_u8; 16 * 16 * 4];
    icon.fill(255);
    paint_drop_shadow(
        &mut dst,
        48,
        48,
        10,
        10,
        &icon,
        16,
        16,
        DropShadow {
            offset_x: 6.0,
            offset_y: 6.0,
            blur: 4.0,
            color: Color::from_srgb_u8(16, 185, 129, 255),
        },
    );
    assert!(px(&dst, 48, 22, 22)[1] > px(&dst, 48, 22, 22)[0]);
}

#[test]
fn gamma_linear_blend_and_stem_darkening_and_scrollbar() {
    let mut p = [255_u8, 255, 255, 255];
    blend_glyph_coverage_linear(&mut p, Color::BLACK, 0.5, 72.0);
    assert!((185..=192).contains(&p[0]));

    let mut p12 = [255_u8, 255, 255, 255];
    blend_glyph_coverage_linear(&mut p12, Color::BLACK, 0.5, 12.0);
    assert!(p12[0] < p[0]);

    let mut lcd = [255_u8, 255, 255, 255];
    blend_glyph_lcd_linear(&mut lcd, Color::BLACK, [0.9, 0.5, 0.1], 12.0);
    assert!(lcd[0] < lcd[1] && lcd[1] < lcd[2]);

    let sb_style = ScrollbarStyle {
        width: ScrollbarWidth::Thin,
        thumb_color: Some(Color::from_srgb_u8(100, 116, 139, 255)),
        hover_thumb_color: None,
        track_color: Some(Color::from_srgb_u8(30, 41, 59, 255)),
        gutter_stable: true,
    };
    let vp = Rect {
        x: 0.0,
        y: 0.0,
        width: 64.0,
        height: 64.0,
    };
    let normal = compute_vertical_scrollbar(vp, 200.0, 0.0, sb_style, false);
    let hover = compute_vertical_scrollbar(vp, 200.0, 0.0, sb_style, true);
    let (Some(gn), Some(gh)) = (normal, hover) else {
        unreachable!("scrollbar missing");
    };
    assert!(gh.thumb.width > gn.thumb.width);

    let mut scene_style = ComputedStyle {
        background: Color::from_srgb_u8(15, 23, 42, 255),
        overflow_y: OverflowMode::Scroll,
        scrollbar: sb_style,
        text_aa: TextAaMode::GrayscaleStemDarkened,
        ..ComputedStyle::default()
    };
    scene_style.text.shadows.push(TextShadow {
        offset_x: 1.0,
        offset_y: 1.0,
        blur: 2.0,
        color: Color::BLACK,
    });
    let node = ResolvedNode {
        id: NodeId(1),
        parent: None,
        bounds: vp,
        clip_rect: None,
        scroll_offset: [0.0, 0.0],
        content_size: [64.0, 200.0],
        style: scene_style,
        text: None,
        image: None,
        children: Vec::new(),
    };
    let item = StackingItem {
        node_id: NodeId(1),
        z_index: 0,
        creates_context: false,
        paint_order: 0,
        bounds: vp,
        clip_rect: None,
    };
    let Ok(frame) = render_scene(64, 64, Color::WHITE, &[node], &[item]) else {
        unreachable!("render_scene failed");
    };
    assert_ne!(px(&frame.rgba, 64, 58, 10), [15, 23, 42, 255]);
}
