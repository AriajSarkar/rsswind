//! Phase 8A paint regression tests: W3C L2 blend modes, `plus-lighter`/`plus-darker`,
//! 3D perspective homography, elliptical borders & miter bevels, `DrawCommand::Ring`,
//! `BackgroundImage`, `TextBgClip`, `mask-*` geometry/composite, and `skip-ink` / `text-indent`.

use std::sync::Arc;

use crate::ir::{
    BackgroundClip, BgAttachment, BgRepeat, BgSize, BlendMode, BorderSide, Borders, Color,
    ComputedStyle, CornerRadii, Gradient, GradientStop, LineStyle, MaskComposite, MaskMode,
    MaskSpec, NodeId, Rect, ResolvedNode, RgbaImage, RingSpec, TEXT_DECO_UNDERLINE, TextStyle,
    Transform2D,
};
use crate::layout::{TextDirection, build_stacking_order};
use crate::paint::{
    DrawCommand, MaskGeometry, apply_mask_composite, blend_pixel_mode, blend_rgb_mode,
    build_display_list_with_scrollbars, composite_layer_transformed, elliptical_inner_coverage,
    evaluate_mask_factor_ex, has_3d_transform, miter_bevel_weights, paint_background_image,
    paint_borders, paint_ir_ring, project_point_3x3, render_bg_clipped_text_physical,
    render_styled_text_physical, resolve_homography_3x3,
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

#[test]
fn non_separable_and_plus_blend_modes_match_w3c_l2() {
    let red = [1.0, 0.0, 0.0];
    let gray = [0.5, 0.5, 0.5];
    let lum_out = blend_rgb_mode(red, gray, BlendMode::Luminosity);
    let lum_val = 0.3 * lum_out[0] + 0.59 * lum_out[1] + 0.11 * lum_out[2];
    assert!((lum_val - 0.5).abs() < 0.02, "lum_out={lum_out:?}");

    let color_out = blend_rgb_mode(gray, red, BlendMode::Color);
    assert!(color_out[0] > color_out[1] && color_out[0] > color_out[2]);
    let hue_out = blend_rgb_mode([0.2, 0.8, 0.2], red, BlendMode::Hue);
    assert!(hue_out[0] > hue_out[1]);
    let sat_out = blend_rgb_mode([0.4, 0.5, 0.4], red, BlendMode::Saturation);
    assert!(sat_out[1] > sat_out[0]);

    let mut dst = [100_u8, 100, 100, 255];
    blend_pixel_mode(&mut dst, Color::from_srgb_u8(200, 50, 50, 255), 1.0, BlendMode::PlusLighter);
    assert!(dst[0] > 200 && dst[1] > 100);
    let mut dst_dark = [200_u8, 200, 200, 255];
    blend_pixel_mode(
        &mut dst_dark,
        Color::from_srgb_u8(120, 120, 120, 255),
        1.0,
        BlendMode::PlusDarker,
    );
    assert!(dst_dark[0] < 100);
}

#[test]
fn elliptical_inner_border_and_diagonal_miter_bevels() {
    let side = |width, color| BorderSide {
        width,
        color,
        style: LineStyle::Solid,
    };
    let b = Borders {
        top: side(10.0, Color::from_srgb_u8(255, 0, 0, 255)),
        right: side(20.0, Color::from_srgb_u8(0, 255, 0, 255)),
        bottom: side(10.0, Color::from_srgb_u8(0, 0, 255, 255)),
        left: side(4.0, Color::from_srgb_u8(255, 255, 0, 255)),
    };
    let bounds = rect(0.0, 0.0, 100.0, 80.0);
    let radii = CornerRadii::all(24.0);
    // Right edge (20px) vs top edge (10px): inner radius is (4px, 14px) elliptical.
    let cov_inside = elliptical_inner_coverage(76.0, 14.0, bounds, radii, b);
    let cov_outside = elliptical_inner_coverage(80.0, 10.0, bounds, radii, b);
    assert!(cov_inside > cov_outside);

    // Along diagonal seam dt/10 == dr/20 (e.g. y=5, x=90) weights blend smoothly.
    let w = miter_bevel_weights(90.0, 5.0, bounds, b);
    assert!(w[0] > 0.2 && w[1] > 0.2, "miter weights={w:?}");

    let mut buf = vec![0_u8; 100 * 80 * 4];
    paint_borders(&mut buf, 100, 80, bounds, radii, b, None);
    assert!(px(&buf, 100, 90, 5)[3] > 200);
}

#[test]
fn ring_inset_and_background_image_tile_and_text_bg_clip() {
    let mut ring_buf = vec![0_u8; 40 * 40 * 4];
    paint_ir_ring(
        &mut ring_buf,
        40,
        40,
        rect(4.0, 4.0, 32.0, 32.0),
        CornerRadii::ZERO,
        RingSpec {
            width: 3.0,
            color: Color::from_srgb_u8(59, 130, 246, 255),
            offset_width: 2.0,
            offset_color: Color::WHITE,
            inset: true,
        },
        None,
    );
    assert_eq!(px(&ring_buf, 40, 20, 4)[0], 255, "inset offset ring at outer edge");
    assert!(px(&ring_buf, 40, 20, 7)[2] > 200, "inset ring color inside offset");

    let img = RgbaImage {
        width: 2,
        height: 2,
        rgba: vec![
            255, 0, 0, 255, 0, 255, 0, 255, //
            0, 0, 255, 255, 255, 255, 0, 255,
        ],
    };
    let mut bg_buf = vec![0_u8; 32 * 32 * 4];
    paint_background_image(
        &mut bg_buf,
        32,
        32,
        rect(0.0, 0.0, 32.0, 32.0),
        CornerRadii::ZERO,
        rect(0.0, 0.0, 32.0, 32.0),
        &img,
        BgSize::Px(Some(8.0), Some(8.0)),
        [0.0, 0.0],
        BgRepeat::NoRepeat,
        BgAttachment::Scroll,
        BlendMode::Normal,
        None,
    );
    assert!(px(&bg_buf, 32, 2, 2)[3] > 200);
    assert_eq!(px(&bg_buf, 32, 20, 20)[3], 0, "no-repeat leaves outside empty");

    let mut clip_buf = vec![0_u8; 80 * 32 * 4];
    let grads = vec![Gradient::Linear {
        angle_deg: 90.0,
        space: crate::ir::ColorSpace::Srgb,
        hue_arc: crate::ir::HueArc::Shorter,
        repeating: false,
        stops: vec![
            GradientStop {
                color: Color::from_srgb_u8(255, 0, 0, 255),
                position: 0.0,
            },
            GradientStop {
                color: Color::from_srgb_u8(0, 0, 255, 255),
                position: 1.0,
            },
        ],
    }];
    let style = TextStyle {
        font_size: 20.0,
        ..TextStyle::default()
    };
    render_bg_clipped_text_physical(
        &mut clip_buf,
        80,
        32,
        rect(0.0, 0.0, 80.0, 32.0),
        Color::TRANSPARENT,
        &grads,
        rect(4.0, 4.0, 72.0, 24.0),
        "HELLO",
        &style,
        0.0,
        None,
        &mut parley::FontContext::new(),
        &mut parley::LayoutContext::new(),
        1.0,
        TextDirection::Auto,
    );
    let opaque_px = clip_buf.as_chunks::<4>().0.iter().filter(|p| p[3] > 100).count();
    let empty_px = clip_buf.as_chunks::<4>().0.iter().filter(|p| p[3] == 0).count();
    assert!(opaque_px > 20 && empty_px > 1000, "opaque={opaque_px} empty={empty_px}");
}

#[test]
fn mask_geometry_composite_and_3d_projection() {
    let mask = MaskSpec::RoundedRect(CornerRadii::ZERO);
    let geom = MaskGeometry {
        size: BgSize::Px(Some(10.0), Some(10.0)),
        position: [0.0, 0.0],
        repeat: BgRepeat::NoRepeat,
        composite: MaskComposite::Add,
    };
    let inside =
        evaluate_mask_factor_ex(&mask, MaskMode::Alpha, rect(0.0, 0.0, 40.0, 40.0), geom, 5.0, 5.0);
    let outside = evaluate_mask_factor_ex(
        &mask,
        MaskMode::Alpha,
        rect(0.0, 0.0, 40.0, 40.0),
        geom,
        25.0,
        25.0,
    );
    assert!(inside > 0.9 && outside == 0.0);
    assert!((apply_mask_composite(1.0, 0.4, MaskComposite::Subtract) - 0.6).abs() < 1e-4);
    assert!((apply_mask_composite(0.5, 0.5, MaskComposite::Exclude) - 0.5).abs() < 1e-4);

    let xf = Transform2D {
        perspective_px: 200.0,
        rotate_y_deg: 35.0,
        ..Transform2D::IDENTITY
    };
    assert!(has_3d_transform(xf));
    let h = resolve_homography_3x3(xf, rect(16.0, 16.0, 32.0, 32.0));
    let p_left = project_point_3x3(h, 16.0, 16.0);
    let p_right = project_point_3x3(h, 48.0, 16.0);
    assert!(p_left.is_some() && p_right.is_some() && p_left != p_right);

    let mut src = vec![0_u8; 64 * 64 * 4];
    for y in 16_u32..48 {
        for x in 16_u32..48 {
            let i = ((y * 64 + x) * 4) as usize;
            src[i..i + 4].copy_from_slice(&[255, 0, 0, 255]);
        }
    }
    let mut dst = vec![0_u8; 64 * 64 * 4];
    composite_layer_transformed(
        &mut dst,
        &src,
        64,
        64,
        1.0,
        None,
        None,
        xf,
        rect(16.0, 16.0, 32.0, 32.0),
    );
    assert!(dst.as_chunks::<4>().0.iter().any(|p| p[0] > 180));
}

#[test]
fn display_list_text_bg_clip_ring_and_skip_ink_decoration() {
    let node = ResolvedNode {
        id: NodeId(1),
        parent: None,
        bounds: rect(0.0, 0.0, 120.0, 40.0),
        clip_rect: None,
        scroll_offset: [0.0, 0.0],
        content_size: [120.0, 40.0],
        style: ComputedStyle {
            background: Color::BLACK,
            background_clip: BackgroundClip::Text,
            ring: Some(RingSpec {
                width: 2.0,
                color: Color::from_srgb_u8(59, 130, 246, 255),
                ..RingSpec::default()
            }),
            text_indent: 16.0,
            ..ComputedStyle::default()
        },
        text: Some("gjpqy".to_owned()),
        image: Some(Arc::new(RgbaImage {
            width: 1,
            height: 1,
            rgba: vec![255, 255, 255, 255],
        })),
        children: Vec::new(),
    };
    let order = build_stacking_order(std::slice::from_ref(&node));
    let dl = build_display_list_with_scrollbars(120, 40, Color::WHITE, &[node], &order, None, None);
    assert!(dl.commands.iter().any(|c| matches!(c, DrawCommand::TextBgClip { text_indent, .. } if (*text_indent - 16.0).abs() < 0.1)));
    assert!(dl.commands.iter().any(|c| matches!(c, DrawCommand::Ring { .. })));

    let mut deco_buf = vec![255_u8; 100 * 40 * 4];
    let deco_style = TextStyle {
        font_size: 20.0,
        color: Color::BLACK,
        decoration_line: TEXT_DECO_UNDERLINE,
        decoration_thickness_from_font: true,
        decoration_skip_ink: true,
        ..TextStyle::default()
    };
    render_styled_text_physical(
        &mut deco_buf,
        100,
        40,
        rect(4.0, 4.0, 92.0, 32.0),
        "gjpqy",
        &deco_style,
        crate::ir::TextAaMode::GrayscaleStemDarkened,
        0.0,
        None,
        &mut parley::FontContext::new(),
        &mut parley::LayoutContext::new(),
        1.0,
        TextDirection::Auto,
    );
    assert!(deco_buf.as_chunks::<4>().0.iter().any(|p| p[0] < 100));
}
