//! Phase 5A paint tests for real 3x RGB subpixel masks and Rec. 709 `MaskMode::Luminance`.

use crate::ir::{Color, ColorSpace, Gradient, GradientStop, HueArc, MaskMode, MaskSpec, Rect};

use super::*;

#[test]
fn fir_3x_subpixel_mask_preserves_distinct_rgb_edges() {
    // Impulse on the middle subpixel channel of pixel 1 (3*1 + 1 = 4) in a 4x1 row.
    let mut sub = vec![0_u8; 4 * 3];
    sub[4] = 255;
    let mask = fir_filter_3x_to_rgb(&sub, 4, 1);
    assert_eq!((mask.width, mask.height), (4, 1));
    let p1 = &mask.rgba[4..8];
    assert!(p1[1] > p1[0] && p1[1] > 0 && p1[3] == p1[1], "unexpected FIR center: {p1:?}");
    let p2 = &mask.rgba[8..12];
    assert!(p2[0] > p2[2], "expected right-neighbor red fringe > blue: {p2:?}");

    let mut fctx = parley::FontContext::new();
    let mut lctx = parley::LayoutContext::<()>::new();
    let style = crate::ir::TextStyle {
        font_size: 16.0,
        color: Color::BLACK,
        white_space: crate::ir::WhiteSpace::Nowrap,
        ..crate::ir::TextStyle::default()
    };
    let bounds = Rect {
        x: 0.0,
        y: 0.0,
        width: 80.0,
        height: 28.0,
    };
    let layout = crate::layout::resolve_text_layout(
        &mut fctx,
        &mut lctx,
        "I|H",
        &style,
        bounds,
        crate::layout::TextDirection::Ltr,
        1.0,
    );
    let real_mask = rasterize_rgb_subpixel_mask(&layout, 80, 28, 1.0, false, &[(0.0, 0.0)]);
    let has_chroma_edge =
        real_mask.rgba.as_chunks::<4>().0.iter().any(|p| p[0] != p[1] || p[1] != p[2]);
    assert!(has_chroma_edge, "real 3x oversampled glyph mask should produce subpixel RGB edge");

    let mut dst = vec![255_u8; 80 * 28 * 4];
    composite_rgb_subpixel_mask(&mut dst, 80, 28, 0, 0, &real_mask, Color::BLACK, 16.0, None);
    assert!(dst.as_chunks::<4>().0.iter().any(|p| p[0] != p[1] || p[1] != p[2]));
}

#[test]
fn mask_mode_luminance_attenuates_by_rec709_brightness() {
    let rect = Rect {
        x: 0.0,
        y: 0.0,
        width: 40.0,
        height: 10.0,
    };
    let mask = MaskSpec::LinearGradient(Gradient::Linear {
        angle_deg: 90.0,
        space: ColorSpace::LinearSrgb,
        hue_arc: HueArc::Shorter,
        repeating: false,
        stops: vec![
            GradientStop {
                color: Color::BLACK,
                position: 0.0,
            },
            GradientStop {
                color: Color::WHITE,
                position: 1.0,
            },
        ],
    });
    let alpha_left = evaluate_mask_factor(&mask, MaskMode::Alpha, rect, 2.0, 5.0);
    let lum_left = evaluate_mask_factor(&mask, MaskMode::Luminance, rect, 2.0, 5.0);
    let lum_right = evaluate_mask_factor(&mask, MaskMode::Luminance, rect, 38.0, 5.0);
    assert!((alpha_left - 1.0).abs() < 1e-3, "opaque black in Alpha mode stays 1.0");
    assert!(lum_left < 0.15 && lum_right > 0.85, "lum_left={lum_left} lum_right={lum_right}");

    let mut layer = vec![255_u8; 40 * 10 * 4];
    apply_mask_to_layer_with_mode(&mut layer, 40, 10, &mask, MaskMode::Luminance, rect);
    let left_a = layer[((5 * 40 + 2) * 4 + 3) as usize];
    let right_a = layer[((5 * 40 + 38) * 4 + 3) as usize];
    assert!(left_a < 40 && right_a > 215, "left_a={left_a} right_a={right_a}");
}
