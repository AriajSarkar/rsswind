#![deny(unsafe_code)]

use rsswind::ir::{
    BorderSide, Borders, BoxShadow, Color, ColorSpace, CornerRadii, Gradient, GradientStop,
    LineStyle, MaskSpec, Rect, ScrollbarStyle, ScrollbarWidth,
};
use rsswind::paint::{
    HueArc, apply_backdrop_blur, apply_mask_to_layer, color_to_oklch, compute_vertical_scrollbar,
    interpolate_color, paint_borders, paint_box_shadow, paint_vertical_scrollbar,
};

#[test]
fn oklch_gradient_midpoint_retains_higher_chroma_than_srgb() {
    let blue = Color::from_srgb(0.0, 0.25, 1.0, 1.0);
    let yellow = Color::from_srgb(1.0, 0.85, 0.0, 1.0);
    let mid_srgb = interpolate_color(blue, yellow, 0.5, ColorSpace::Srgb, HueArc::Shorter);
    let mid_oklch = interpolate_color(blue, yellow, 0.5, ColorSpace::Oklch, HueArc::Shorter);
    assert!(
        color_to_oklch(mid_oklch)[1] > color_to_oklch(mid_srgb)[1],
        "expected Oklch midpoint chroma > sRGB midpoint chroma"
    );
}

#[test]
fn erf_outer_and_inset_shadows_deposit_expected_alpha() {
    let (w, h) = (64_u32, 64_u32);
    let bounds = Rect {
        x: 20.0,
        y: 20.0,
        width: 24.0,
        height: 24.0,
    };
    let mut outer_buf = vec![0_u8; (w * h * 4) as usize];
    paint_box_shadow(
        &mut outer_buf,
        w,
        h,
        bounds,
        CornerRadii::all(6.0),
        BoxShadow {
            offset_x: 0.0,
            offset_y: 4.0,
            blur: 8.0,
            spread: 0.0,
            color: Color::BLACK,
            inset: false,
        },
        None,
    );
    let below_alpha = outer_buf[((46 * w + 32) * 4 + 3) as usize];
    let above_alpha = outer_buf[((10 * w + 32) * 4 + 3) as usize];
    assert!(below_alpha > above_alpha, "outer shadow should bias downward");

    let mut inset_buf = vec![255_u8; (w * h * 4) as usize];
    paint_box_shadow(
        &mut inset_buf,
        w,
        h,
        bounds,
        CornerRadii::all(4.0),
        BoxShadow {
            offset_x: 0.0,
            offset_y: 2.0,
            blur: 6.0,
            spread: 0.0,
            color: Color::BLACK,
            inset: true,
        },
        None,
    );
    let inner_edge_lum = inset_buf[((21 * w + 32) * 4) as usize];
    let center_lum = inset_buf[((32 * w + 32) * 4) as usize];
    assert!(inner_edge_lum < center_lum, "inset shadow should darken inner edge");
}

#[test]
fn mixed_borders_backdrop_blur_mask_and_overlay_scrollbar() {
    let (w, h) = (64_u32, 64_u32);
    let rect = Rect {
        x: 8.0,
        y: 8.0,
        width: 48.0,
        height: 48.0,
    };
    let mut b_buf = vec![0_u8; (w * h * 4) as usize];
    let borders = Borders {
        top: BorderSide {
            width: 4.0,
            color: Color::from_srgb_u8(255, 0, 0, 255),
            style: LineStyle::Solid,
        },
        right: BorderSide {
            width: 1.0,
            color: Color::from_srgb_u8(0, 255, 0, 255),
            style: LineStyle::Solid,
        },
        bottom: BorderSide {
            width: 2.0,
            color: Color::from_srgb_u8(0, 0, 255, 255),
            style: LineStyle::Solid,
        },
        left: BorderSide {
            width: 3.0,
            color: Color::from_srgb_u8(255, 255, 0, 255),
            style: LineStyle::Solid,
        },
    };
    paint_borders(&mut b_buf, w, h, rect, CornerRadii::all(8.0), borders, None);
    assert!(b_buf[((9 * w + 32) * 4) as usize] > 200, "top red border missing");

    // Backdrop blur should soften a hard vertical black/white step.
    let mut blur_buf = vec![0_u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let v = if x < w / 2 {
                255_u8
            } else {
                0_u8
            };
            let idx = ((y * w + x) * 4) as usize;
            blur_buf[idx..idx + 4].copy_from_slice(&[v, v, v, 255]);
        }
    }
    apply_backdrop_blur(&mut blur_buf, w, h, rect, CornerRadii::all(6.0), 8.0, None);
    let edge_l = blur_buf[((32 * w + 31) * 4) as usize];
    assert!(edge_l > 10 && edge_l < 245, "backdrop blur did not soften step edge: {edge_l}");

    // Mask attenuation fades alpha smoothly from left (opaque) to right (transparent).
    let mut mask_layer = vec![255_u8; (w * h * 4) as usize];
    let mask = MaskSpec::LinearGradient(Gradient::Linear {
        angle_deg: 90.0,
        space: ColorSpace::Srgb,
        hue_arc: rsswind::ir::HueArc::Shorter,
        repeating: false,
        stops: vec![
            GradientStop {
                color: Color::BLACK,
                position: 0.0,
            },
            GradientStop {
                color: Color::TRANSPARENT,
                position: 1.0,
            },
        ],
    });
    apply_mask_to_layer(&mut mask_layer, w, h, &mask, rect);
    let left_a = mask_layer[((32 * w + 10) * 4 + 3) as usize];
    let right_a = mask_layer[((32 * w + 54) * 4 + 3) as usize];
    assert!(left_a > right_a, "mask should attenuate alpha across gradient");

    // Custom overlay scrollbar widens on hover and paints non-zero pixels.
    let sb_style = ScrollbarStyle {
        width: ScrollbarWidth::Thin,
        thumb_color: Some(Color::from_srgb_u8(148, 163, 184, 220)),
        hover_thumb_color: None,
        track_color: Some(Color::from_srgb_u8(30, 41, 59, 120)),
        gutter_stable: false,
    };
    let idle = compute_vertical_scrollbar(rect, 300.0, 20.0, sb_style, false);
    let hov = compute_vertical_scrollbar(rect, 300.0, 20.0, sb_style, true);
    assert!(idle.is_some() && hov.is_some());
    if let (Some(g_idle), Some(g_hov)) = (idle, hov) {
        assert!(g_hov.track.width > g_idle.track.width);
        let mut sb_buf = vec![0_u8; (w * h * 4) as usize];
        paint_vertical_scrollbar(&mut sb_buf, w, h, g_hov, sb_style, true, None);
        assert!(sb_buf.as_chunks::<4>().0.iter().any(|p| p[3] > 0));
    }
}
