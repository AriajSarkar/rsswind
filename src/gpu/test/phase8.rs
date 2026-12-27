//! Phase 8 GPU parity tests: W3C L2 non-separable blend modes + `PlusDarker`/`PlusLighter`,
//! dedicated `DrawCommand::Ring`, `BackgroundImage` repeat/size/position, `TextBgClip`,
//! `text_indent`, rotated cached LCD subpixel text, and `Transform2D` perspective/3D affine.

#![cfg(feature = "gpu")]

use std::sync::Arc;

use super::{GpuBackendPreference, GpuRenderer};
use crate::ir::{
    BgAttachment, BgRepeat, BgSize, BlendMode, Color, ColorSpace, CornerRadii, Gradient,
    GradientStop, HueArc, MaskComposite, MaskMode, MaskSpec, Rect, RgbaImage, RingSpec, TextAaMode,
    TextStyle, Transform2D,
};
use crate::paint::{DisplayList, DrawCommand, rasterize_display_list};

fn px(rgba: &[u8], w: usize, x: usize, y: usize) -> [u8; 4] {
    let i = (y * w + x) * 4;
    [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
}

fn mk_layer(rect: Rect, blend_mode: BlendMode, transform: Transform2D) -> DrawCommand {
    DrawCommand::BeginLayer {
        opacity: 1.0,
        blur_radius: 0.0,
        filters: crate::ir::FilterOps::default(),
        blend_mode,
        mask: MaskSpec::None,
        mask_mode: MaskMode::Alpha,
        mask_rect: rect,
        mask_size: BgSize::Auto,
        mask_position: [0.5, 0.5],
        mask_repeat: BgRepeat::NoRepeat,
        mask_composite: MaskComposite::Add,
        drop_shadows: Vec::new(),
        clip_rect: None,
        clip_radii: None,
        transform,
    }
}

#[test]
fn gpu_non_separable_blend_modes_and_plus_lighter() {
    let _gpu_guard = super::tests_parity::gpu_test_lock();
    let Ok(mut gpu) = GpuRenderer::new_headless(GpuBackendPreference::default(), 96, 48, None)
    else {
        eprintln!("SKIP gpu_non_separable_blend_modes_and_plus_lighter");
        return;
    };
    let r1 = Rect {
        x: 8.0,
        y: 8.0,
        width: 32.0,
        height: 32.0,
    };
    let r2 = Rect {
        x: 52.0,
        y: 8.0,
        width: 32.0,
        height: 32.0,
    };
    let fill = |rect, r, g, b| DrawCommand::FillRect {
        rect,
        radii: CornerRadii::ZERO,
        color: Color::from_srgb_u8(r, g, b, 255),
        clip: None,
    };
    let dl = DisplayList {
        width: 96,
        height: 48,
        commands: vec![
            DrawCommand::Clear(Color::BLACK),
            fill(r1, 120, 0, 0),
            mk_layer(r1, BlendMode::PlusLighter, Transform2D::IDENTITY),
            fill(r1, 0, 140, 200),
            DrawCommand::EndLayer,
            fill(r2, 160, 160, 160),
            mk_layer(r2, BlendMode::Color, Transform2D::IDENTITY),
            fill(r2, 255, 0, 0),
            DrawCommand::EndLayer,
        ],
    };
    let (gr, cr) = (gpu.render_display_list_offscreen(&dl, 1.0), rasterize_display_list(&dl));
    assert!(gr.is_ok() && cr.is_ok(), "gpu={gr:?} cpu={cr:?}");
    if let (Ok(gf), Ok(cf)) = (gr, cr) {
        let p_add = px(&gf.rgba, 96, 24, 24);
        let p_col = px(&gf.rgba, 96, 68, 24);
        let c_add = px(&cf.rgba, 96, 24, 24);
        assert!(p_add[0] > 80 && p_add[1] > 100 && p_add[2] > 160, "plus={p_add:?} cpu={c_add:?}");
        assert!(p_col[0] > p_col[1] + 20 && p_col[0] > p_col[2] + 20, "color={p_col:?}");
    }
}

fn build_ring_bg_clip_dl(tile: Arc<RgbaImage>) -> DisplayList {
    let (rr, br, cr) = (
        Rect {
            x: 12.0,
            y: 12.0,
            width: 28.0,
            height: 28.0,
        },
        Rect {
            x: 56.0,
            y: 8.0,
            width: 32.0,
            height: 24.0,
        },
        Rect {
            x: 96.0,
            y: 8.0,
            width: 44.0,
            height: 28.0,
        },
    );
    DisplayList {
        width: 144,
        height: 72,
        commands: vec![
            DrawCommand::Clear(Color::BLACK),
            DrawCommand::Ring {
                rect: rr,
                radii: CornerRadii::ZERO,
                clip: None,
                ring: RingSpec {
                    width: 3.0,
                    color: Color::from_srgb_u8(0, 120, 255, 255),
                    offset_width: 3.0,
                    offset_color: Color::from_srgb_u8(255, 255, 0, 255),
                    inset: false,
                },
            },
            DrawCommand::BackgroundImage {
                rect: br,
                radii: CornerRadii::ZERO,
                origin_rect: br,
                image: tile,
                size: BgSize::Px(Some(8.0), Some(8.0)),
                position: [0.0, 0.0],
                repeat: BgRepeat::Repeat,
                attachment: BgAttachment::Scroll,
                blend_mode: BlendMode::Normal,
                clip: None,
            },
            DrawCommand::TextBgClip {
                rect: cr,
                radii: CornerRadii::ZERO,
                color: Color::TRANSPARENT,
                text_bounds: cr,
                gradients: vec![Gradient::Linear {
                    angle_deg: 90.0,
                    space: ColorSpace::Srgb,
                    hue_arc: HueArc::Shorter,
                    repeating: false,
                    stops: vec![
                        GradientStop {
                            position: 0.0,
                            color: Color::from_srgb_u8(255, 40, 40, 255),
                        },
                        GradientStop {
                            position: 1.0,
                            color: Color::from_srgb_u8(40, 40, 255, 255),
                        },
                    ],
                }],
                text: "HI".to_owned(),
                style: TextStyle {
                    font_size: 20.0,
                    font_weight: 700,
                    ..TextStyle::default()
                },
                text_indent: 0.0,
                clip: None,
            },
            DrawCommand::TextRun {
                bounds: Rect {
                    x: 8.0,
                    y: 42.0,
                    width: 120.0,
                    height: 24.0,
                },
                text: "Indent".to_owned(),
                style: TextStyle {
                    font_size: 16.0,
                    color: Color::WHITE,
                    ..TextStyle::default()
                },
                aa_mode: TextAaMode::GrayscaleStemDarkened,
                text_indent: 24.0,
                clip: None,
            },
        ],
    }
}

#[test]
fn gpu_ring_bg_image_repeat_text_bg_clip_and_indent() {
    let _gpu_guard = super::tests_parity::gpu_test_lock();
    let Ok(mut gpu) = GpuRenderer::new_headless(GpuBackendPreference::default(), 144, 72, None)
    else {
        eprintln!("SKIP gpu_ring_bg_image_repeat_text_bg_clip_and_indent");
        return;
    };
    let tile = Arc::new(RgbaImage {
        width: 2,
        height: 2,
        rgba: vec![255, 0, 0, 255, 0, 255, 0, 255, 0, 255, 0, 255, 255, 0, 0, 255],
    });
    let res = gpu.render_display_list_offscreen(&build_ring_bg_clip_dl(tile), 1.0);
    assert!(res.is_ok(), "{res:?}");
    let Ok(f) = res else {
        return;
    };
    let off = px(&f.rgba, 144, 10, 26);
    let ring = px(&f.rgba, 144, 7, 26);
    assert!(off[0] > 180 && off[1] > 180, "offset ring missing: {off:?}");
    assert!(ring[2] > 180, "outer ring missing: {ring:?}");
    let t0 = px(&f.rgba, 144, 58, 10);
    let t1 = px(&f.rgba, 144, 74, 10);
    assert!(t0[0] > 180 && t1[0] > 180, "bg repeat missing: t0={t0:?} t1={t1:?}");
    // Indented text leaves x=8..28 pure black.
    assert!(px(&f.rgba, 144, 14, 54)[0] < 10, "text_indent ignored");
    // TextBgClip leaves top-left corner black while painting colored glyphs inside bounds.
    assert!(px(&f.rgba, 144, 96, 8)[0] < 15);
    let mut colored = false;
    for y in 10..34 {
        for x in 96..138 {
            let p = px(&f.rgba, 144, x, y);
            colored |= p[0] > 80 || p[2] > 80;
        }
    }
    assert!(colored, "TextBgClip produced no glyph pixels");
}

#[test]
fn gpu_lcd_rotated_cache_and_perspective_3d_transform() {
    let _gpu_guard = super::tests_parity::gpu_test_lock();
    let Ok(mut gpu) = GpuRenderer::new_headless(GpuBackendPreference::default(), 120, 72, None)
    else {
        eprintln!("SKIP gpu_lcd_rotated_cache_and_perspective_3d_transform");
        return;
    };
    let r = Rect {
        x: 20.0,
        y: 20.0,
        width: 80.0,
        height: 24.0,
    };
    let dl = DisplayList {
        width: 120,
        height: 72,
        commands: vec![
            DrawCommand::Clear(Color::WHITE),
            mk_layer(
                r,
                BlendMode::Normal,
                Transform2D {
                    rotate_y_deg: 20.0,
                    perspective_px: 400.0,
                    translate_z: 20.0,
                    ..Transform2D::IDENTITY
                },
            ),
            DrawCommand::FillRect {
                rect: r,
                radii: CornerRadii::ZERO,
                color: Color::from_srgb_u8(20, 100, 220, 255),
                clip: None,
            },
            DrawCommand::EndLayer,
            DrawCommand::TextRun {
                bounds: Rect {
                    x: 8.0,
                    y: 46.0,
                    width: 96.0,
                    height: 22.0,
                },
                text: "LCD Cache".to_owned(),
                style: TextStyle {
                    font_size: 14.0,
                    color: Color::BLACK,
                    ..TextStyle::default()
                },
                aa_mode: TextAaMode::LcdSubpixelOpaque,
                text_indent: 0.0,
                clip: None,
            },
        ],
    };
    let f1 = gpu.render_display_list_offscreen(&dl, 1.0);
    let f2 = gpu.render_display_list_offscreen(&dl, 1.0);
    assert!(f1.is_ok() && f2.is_ok(), "f1={f1:?} f2={f2:?}");
    let cache_len = gpu.backdrop.as_ref().map_or(0, |s| s.subpixel_cache.len());
    assert_eq!(cache_len, 1, "expected cached LCD mask entry");
    if let Ok(f) = f2 {
        assert!(px(&f.rgba, 120, 60, 32)[2] > 180, "3d layer fill missing");
    }
}
