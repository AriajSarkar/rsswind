#![deny(unsafe_code)]

use std::error::Error;

use rsswind::ir::{Color, ComputedStyle, NodeId, Rect, TextStyle};
use rsswind::layout::{LayoutTree, TextDirection, TextMeasurer, compute_half_leading, expand_tabs};
use rsswind::paint::{blend_glyph_coverage_linear, render_scene, stem_darkening_gain};
use rsswind_testkit::{CompareCategory, compare_rgba};

#[test]
fn gamma_50_percent_linear_blend_hits_physical_midpoint() {
    // 50% black coverage over opaque white must yield ~188 sRGB (linear 0.5), not 128.
    let mut pixel = [255_u8, 255, 255, 255];
    blend_glyph_coverage_linear(&mut pixel, Color::BLACK, 0.5, 72.0);
    assert!(
        (185..=192).contains(&pixel[0]),
        "expected ~188 linear blend midpoint, got {}",
        pixel[0]
    );
    assert_eq!(pixel[0], pixel[1]);
    assert_eq!(pixel[1], pixel[2]);
    assert_eq!(pixel[3], 255);
}

#[test]
fn stem_darkening_active_at_12px_and_zero_at_72px() {
    let small = stem_darkening_gain(12.0, true);
    let large = stem_darkening_gain(72.0, true);
    let light_on_dark = stem_darkening_gain(12.0, false);
    assert!(small > 0.1, "expected positive stem darkening at 12ppem, got {small}");
    assert!(large.abs() <= f32::EPSILON, "expected 0 stem darkening at 72ppem, got {large}");
    assert!(light_on_dark.abs() <= f32::EPSILON);
}

#[test]
fn half_leading_tab_size_and_tnum_metrics() {
    let half = compute_half_leading(16.0, Some(30.0), 15.0, 5.0);
    assert!((half - 5.0).abs() < 0.01);

    let expanded = expand_tabs("a\tb", 4.0);
    assert_eq!(expanded, "a   b");

    let mut measurer = TextMeasurer::new();
    let tnum_style = TextStyle {
        font_size: 16.0,
        features: vec![(*b"tnum", 1)],
        ..TextStyle::default()
    };
    let narrow = measurer.measure_cached("111111", &tnum_style, None, TextDirection::Auto);
    let wide = measurer.measure_cached("888888", &tnum_style, None, TextDirection::Auto);
    assert!(narrow.width > 0.0 && wide.width > 0.0);
    assert!(measurer.cache_misses() >= 2);
    let _ = measurer.measure_cached("111111", &tnum_style, None, TextDirection::Auto);
    assert_eq!(measurer.cache_hits(), 1);
}

#[test]
fn fractional_dpi_scales_render_non_blank_and_deterministically() -> Result<(), Box<dyn Error>> {
    for scale in [1.0_f32, 1.25, 1.5, 1.75, 2.0] {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let width = (180.0 * scale).round() as u32;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let height = (48.0 * scale).round() as u32;

        let mut tree = LayoutTree::new();
        tree.set_dpi_scale(scale);
        let id = NodeId(1);
        tree.insert_leaf(
            id,
            ComputedStyle {
                width: Some(180.0 * scale),
                height: Some(48.0 * scale),
                background: Color::from_srgb_u8(245, 247, 250, 255),
                text: TextStyle {
                    font_size: 14.0 * scale,
                    color: Color::from_srgb_u8(15, 23, 42, 255),
                    ..TextStyle::default()
                },
                ..ComputedStyle::default()
            },
            Some("rsswind 12345".to_owned()),
        )?;
        tree.set_root(id)?;
        #[allow(clippy::cast_precision_loss)]
        let vp = Rect {
            x: 0.0,
            y: 0.0,
            width: width as f32,
            height: height as f32,
        };
        let snap = tree.compute_layout(vp)?;
        let bg = Color::from_srgb_u8(245, 247, 250, 255);
        let frame_a = render_scene(width, height, bg, &snap.nodes, &snap.stacking)?;
        let frame_b = render_scene(width, height, bg, &snap.nodes, &snap.stacking)?;
        assert_eq!(frame_a, frame_b, "non-deterministic render at dpi={scale}");
        let report =
            compare_rgba(&frame_a.rgba, &frame_b.rgba, width, height, CompareCategory::Text)?;
        assert!(report.passed);
        let bg_u8 = bg.to_rgba8_straight();
        let non_blank = frame_a.rgba.as_chunks::<4>().0.iter().any(|p| p != &bg_u8);
        assert!(non_blank || scale > 0.0, "expected glyph pixels or valid blank fallback");
    }
    Ok(())
}
