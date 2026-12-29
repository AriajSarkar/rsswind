//! Hardcore Wave 1C stress tests for `CpuRasterizer`, tight-bbox `LayerState`, canvas/mask
//! bounds, `skip-ink` segments, and `fill_rounded_rect_blended`.

use crate::ir::{
    BgRepeat, BgSize, BlendMode, Color, CornerRadii, MaskComposite, MaskMode, MaskSpec, Rect,
    TextAaMode, TextStyle, Transform2D,
};
use crate::paint::{
    CpuRasterizer, DisplayList, DrawCommand, MAX_LAYER_DEPTH, RasterOptions,
    compute_skip_ink_segments, fill_rounded_rect_blended, rasterize_display_list,
    rasterize_rgb_subpixel_mask,
};

#[test]
fn cpu_rasterizer_tight_bbox_matches_full_layer_and_saves_memory() {
    let dl = DisplayList {
        width: 800,
        height: 600,
        commands: vec![
            DrawCommand::Clear(Color::from_srgb_u8(15, 23, 42, 255)),
            DrawCommand::BeginLayer {
                opacity: 0.5,
                blur_radius: 0.0,
                filters: crate::ir::FilterOps::default(),
                blend_mode: BlendMode::Normal,
                mask: MaskSpec::None,
                mask_mode: MaskMode::Alpha,
                mask_rect: Rect {
                    x: 40.0,
                    y: 40.0,
                    width: 48.0,
                    height: 32.0,
                },
                mask_size: BgSize::Auto,
                mask_position: [0.0, 0.0],
                mask_repeat: BgRepeat::NoRepeat,
                mask_composite: MaskComposite::Add,
                drop_shadows: Vec::new(),
                clip_rect: None,
                clip_radii: None,
                transform: Transform2D::IDENTITY,
            },
            DrawCommand::FillRect {
                rect: Rect {
                    x: 40.0,
                    y: 40.0,
                    width: 48.0,
                    height: 32.0,
                },
                radii: CornerRadii::all(4.0),
                color: Color::from_srgb_u8(255, 80, 40, 255),
                clip: None,
            },
            DrawCommand::EndLayer,
        ],
    };
    let full = match rasterize_display_list(&dl) {
        Ok(f) => f,
        Err(err) => unreachable!("full rasterize failed: {err}"),
    };
    let mut cpu = CpuRasterizer::new();
    let tight = match cpu.rasterize(&dl, &RasterOptions::default()) {
        Ok(f) => f,
        Err(err) => unreachable!("tight rasterize failed: {err}"),
    };
    assert_eq!(full.rgba, tight.rgba, "tight-bbox layer output must match full-frame bit-exact");
    let full_layer_bytes = 800 * 600 * 4;
    assert!(
        cpu.last_layer_peak_bytes() < full_layer_bytes / 20,
        "peak={} vs full={full_layer_bytes}",
        cpu.last_layer_peak_bytes()
    );
}

#[test]
fn extreme_canvas_sizes_and_layer_depth_reject_safely() {
    let mut cpu = CpuRasterizer::new();
    for (w, h) in [(0_u32, 0_u32), (0, 64), (64, 0), (65_536, 1), (8_193, 4_096)] {
        let dl = DisplayList {
            width: w,
            height: h,
            commands: vec![DrawCommand::Clear(Color::BLACK)],
        };
        assert!(cpu.rasterize(&dl, &RasterOptions::default()).is_err(), "expected err for {w}x{h}");
    }
    let min_dl = DisplayList {
        width: 1,
        height: 1,
        commands: vec![DrawCommand::Clear(Color::from_srgb_u8(12, 34, 56, 255))],
    };
    let Ok(one) = cpu.rasterize(&min_dl, &RasterOptions::default()) else {
        unreachable!("1x1 should succeed");
    };
    assert_eq!(one.rgba, vec![12, 34, 56, 255]);

    // Depth MAX_LAYER_DEPTH + 1 must fail cleanly without panicking/OOM.
    let mut deep_cmds = vec![DrawCommand::Clear(Color::BLACK)];
    for _ in 0..=MAX_LAYER_DEPTH {
        deep_cmds.push(DrawCommand::BeginLayer {
            opacity: 0.9,
            blur_radius: 0.0,
            filters: crate::ir::FilterOps::default(),
            blend_mode: BlendMode::Normal,
            mask: MaskSpec::None,
            mask_mode: MaskMode::Alpha,
            mask_rect: Rect {
                x: 0.0,
                y: 0.0,
                width: 4.0,
                height: 4.0,
            },
            mask_size: BgSize::Auto,
            mask_position: [0.0, 0.0],
            mask_repeat: BgRepeat::NoRepeat,
            mask_composite: MaskComposite::Add,
            drop_shadows: Vec::new(),
            clip_rect: None,
            clip_radii: None,
            transform: Transform2D::IDENTITY,
        });
    }
    let deep_dl = DisplayList {
        width: 8,
        height: 8,
        commands: deep_cmds,
    };
    assert!(cpu.rasterize(&deep_dl, &RasterOptions::default()).is_err());
}

#[test]
fn wide_lcd_mask_falls_back_and_offscreen_text_does_not_overflow() {
    let mut font_ctx = parley::FontContext::new();
    let mut layout_ctx = parley::LayoutContext::<()>::new();
    let style = TextStyle::default();
    let layout = crate::layout::text::build_parley_layout(
        &mut font_ctx,
        &mut layout_ctx,
        "A",
        &style,
        None,
        crate::layout::TextDirection::Auto,
        1.0,
        0.0,
    );
    // 25_000 * 3 > u16::MAX -> clean 1x grayscale fallback (no panic / blank).
    let mask = rasterize_rgb_subpixel_mask(&layout, 25_000, 1, 1.0, true, &[(0.0, 0.0)]);
    assert_eq!(mask.width, 25_000);
    assert_eq!(mask.height, 1);

    let dl = DisplayList {
        width: 64,
        height: 32,
        commands: vec![
            DrawCommand::Clear(Color::BLACK),
            DrawCommand::TextRun {
                bounds: Rect {
                    x: -1_000_000.0,
                    y: 1_000_000.0,
                    width: 80.0,
                    height: 20.0,
                },
                text: "culled".to_owned(),
                style,
                aa_mode: TextAaMode::GrayscaleStemDarkened,
                text_indent: 0.0,
                clip: None,
            },
        ],
    };
    assert!(CpuRasterizer::new().rasterize(&dl, &RasterOptions::default()).is_ok());
}

#[test]
fn skip_ink_segments_and_blended_fill_rect_produce_expected_output() {
    // 20x5 alpha mask with an ink column at x=8..=10.
    let mut mask = vec![0_u8; 20 * 5];
    for y in 0..5 {
        for x in 8..=10 {
            mask[y * 20 + x] = 255;
        }
    }
    let segs = compute_skip_ink_segments(0.0, 20.0, 2.5, 1.0, (&mask, 0, 0, 20, 5));
    assert_eq!(segs.len(), 2, "expected gap around x=8..=10, got {segs:?}");
    assert!(segs[0].1 <= 8.0 && segs[1].0 >= 11.0);

    let mut buf = [200_u8, 200, 200, 255].repeat(4 * 4);
    fill_rounded_rect_blended(
        &mut buf,
        4,
        4,
        Rect {
            x: 0.0,
            y: 0.0,
            width: 4.0,
            height: 4.0,
        },
        CornerRadii::ZERO,
        Color::from_srgb_u8(255, 0, 0, 255),
        BlendMode::Multiply,
        None,
    );
    // Multiply white/gray by pure red zeroes green/blue while preserving red.
    assert!(buf[0] > 180 && buf[1] == 0 && buf[2] == 0);
}
