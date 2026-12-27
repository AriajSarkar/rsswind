//! Phase 7 GPU parity tests: square `outline` corners with offset, 4-corner rotated backdrop
//! bounds, `LineStyle::{Double, Wavy}`, LCD subpixel shadows/decorations inside clip layers,
//! scrollbar `active`/hover/corner dead-zone, and linear-light text/asymmetric box shadows.

#![cfg(feature = "gpu")]

use super::rt_pool::compute_backdrop_bounds;
use super::{GpuBackendPreference, GpuRenderer};
use crate::ir::{
    BlendMode, BoxShadow, Color, CornerRadii, LineStyle, MaskMode, MaskSpec, Outline, Rect,
    ScrollbarStyle, ScrollbarWidth, TEXT_DECO_UNDERLINE, TextAaMode, TextShadow, TextStyle,
    Transform2D,
};
use crate::paint::{DisplayList, DrawCommand};

fn px(rgba: &[u8], w: usize, x: usize, y: usize) -> [u8; 4] {
    let i = (y * w + x) * 4;
    [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
}

#[test]
fn gpu_outline_keeps_square_corners_and_backdrop_bounds_use_all_four_corners() {
    let rot = vello_gpu::kurbo::Affine::rotate(std::f64::consts::FRAC_PI_4);
    let r = Rect {
        x: 20.0,
        y: 0.0,
        width: 40.0,
        height: 40.0,
    };
    let (x0, y0, x1, y1, _pad) = compute_backdrop_bounds(r, rot, 0.0, 1.0, 200, 200);
    // Rotated corner (20, 40) -> x = (20 - 40)/sqrt(2) ~= -14 -> clamped 0; (60, 0) -> x ~= 42.
    assert!(x0 == 0 && x1 >= 42 && y0 <= 15 && y1 >= 70, "bounds=({x0},{y0},{x1},{y1})");

    let _gpu_guard = super::tests_parity::gpu_test_lock();
    let Ok(mut gpu) = GpuRenderer::new_headless(GpuBackendPreference::default(), 64, 64, None)
    else {
        eprintln!("SKIP gpu_outline_keeps_square_corners_and_backdrop_bounds_use_all_four_corners");
        return;
    };
    let dl = DisplayList {
        width: 64,
        height: 64,
        commands: vec![
            DrawCommand::Clear(Color::BLACK),
            DrawCommand::Outline {
                rect: Rect {
                    x: 20.0,
                    y: 20.0,
                    width: 24.0,
                    height: 24.0,
                },
                radii: CornerRadii::ZERO,
                outline: Outline {
                    width: 2.0,
                    offset: 6.0,
                    color: Color::from_srgb_u8(255, 0, 0, 255),
                    style: LineStyle::Solid,
                },
                clip: None,
            },
        ],
    };
    let res = gpu.render_display_list_offscreen(&dl, 1.0);
    assert!(res.is_ok(), "{res:?}");
    let Ok(f) = res else {
        return;
    };
    // Square corner of offset outline sits at (13, 13); rounded outline would miss this pixel!
    let corner = px(&f.rgba, 64, 13, 13);
    assert!(corner[0] > 180, "expected sharp square outline corner, got {corner:?}");
}

#[test]
fn gpu_double_border_wavy_decoration_and_scrollbar_active_corner_reserve() {
    let _gpu_guard = super::tests_parity::gpu_test_lock();
    let Ok(mut gpu) = GpuRenderer::new_headless(GpuBackendPreference::default(), 140, 88, None)
    else {
        eprintln!("SKIP gpu_double_border_wavy_decoration_and_scrollbar_active_corner_reserve");
        return;
    };
    let style = ScrollbarStyle {
        width: ScrollbarWidth::Auto,
        thumb_color: Some(Color::from_srgb_u8(80, 120, 160, 180)),
        track_color: Some(Color::from_srgb_u8(40, 40, 40, 120)),
        hover_thumb_color: Some(Color::from_srgb_u8(0, 255, 120, 255)),
        gutter_stable: false,
    };
    let side = crate::ir::BorderSide {
        width: 6.0,
        color: Color::from_srgb_u8(255, 255, 255, 255),
        style: LineStyle::Double,
    };
    let dl = DisplayList {
        width: 140,
        height: 88,
        commands: vec![
            DrawCommand::Clear(Color::BLACK),
            DrawCommand::Border {
                rect: Rect {
                    x: 8.0,
                    y: 8.0,
                    width: 60.0,
                    height: 28.0,
                },
                radii: CornerRadii::ZERO,
                borders: crate::ir::Borders {
                    top: side,
                    right: side,
                    bottom: side,
                    left: side,
                },
                clip: None,
            },
            DrawCommand::TextRun {
                bounds: Rect {
                    x: 8.0,
                    y: 42.0,
                    width: 84.0,
                    height: 34.0,
                },
                text: "Wavy".to_owned(),
                style: TextStyle {
                    font_size: 16.0,
                    color: Color::WHITE,
                    decoration_line: TEXT_DECO_UNDERLINE,
                    decoration_style: LineStyle::Wavy,
                    decoration_color: Some(Color::from_srgb_u8(255, 40, 40, 255)),
                    decoration_thickness: Some(1.5),
                    decoration_offset: Some(3.0),
                    ..TextStyle::default()
                },
                aa_mode: TextAaMode::GrayscaleStemDarkened,
                text_indent: 0.0,
                clip: None,
            },
            DrawCommand::OverlayScrollbar {
                viewport: Rect {
                    x: 100.0,
                    y: 4.0,
                    width: 36.0,
                    height: 80.0,
                },
                content_height: 300.0,
                scroll_y: 0.0,
                style,
                hovered: true,
                active: true,
                reserve_corner: 14.0,
                clip: None,
            },
        ],
    };
    let res = gpu.render_display_list_offscreen(&dl, 1.0);
    assert!(res.is_ok(), "{res:?}");
    let Ok(f) = res else {
        return;
    };
    // Double border gap stays dark between top outer (y=9) and inner (y=13) strokes.
    assert!(px(&f.rgba, 140, 38, 9)[0] > 180 && px(&f.rgba, 140, 38, 11)[0] < 40);
    // Wavy red underline paints non-flat y pixels beneath text.
    let mut ys = std::collections::BTreeSet::new();
    for y in 50..76 {
        for x in 8..88 {
            let p = px(&f.rgba, 140, x, y);
            if p[0] > 160 && p[1] < 80 && p[2] < 80 {
                ys.insert(y);
            }
        }
    }
    assert!(ys.len() >= 3, "expected wavy underline variation across y rows, got {ys:?}");
    // Hover/active thumb uses hover_thumb_color; bottom corner reserved clear (black).
    let thumb = px(&f.rgba, 140, 128, 10);
    let corner = px(&f.rgba, 140, 128, 80);
    assert!(thumb[1] > 200 && thumb[0] < 40, "expected hover thumb green, got {thumb:?}");
    assert!(corner[0] < 10 && corner[1] < 10 && corner[2] < 10, "corner overlapped: {corner:?}");
}

fn build_lcd_shadow_clip_dl(clip: Rect) -> DisplayList {
    DisplayList {
        width: 140,
        height: 72,
        commands: vec![
            DrawCommand::Clear(Color::WHITE),
            DrawCommand::BoxShadow {
                rect: Rect {
                    x: 12.0,
                    y: 10.0,
                    width: 32.0,
                    height: 22.0,
                },
                radii: CornerRadii {
                    top_left: 10.0,
                    top_right: 0.0,
                    bottom_right: 0.0,
                    bottom_left: 0.0,
                },
                shadow: BoxShadow {
                    offset_x: 16.0,
                    offset_y: 8.0,
                    blur: 6.0,
                    spread: 0.0,
                    color: Color::from_srgb_u8(0, 0, 255, 220),
                    inset: false,
                },
                clip: None,
            },
            DrawCommand::BeginLayer {
                opacity: 1.0,
                blur_radius: 0.0,
                filters: crate::ir::FilterOps::default(),
                blend_mode: BlendMode::Normal,
                mask: MaskSpec::None,
                mask_mode: MaskMode::Alpha,
                mask_rect: clip,
                mask_size: crate::ir::BgSize::Auto,
                mask_position: [0.5, 0.5],
                mask_repeat: crate::ir::BgRepeat::NoRepeat,
                mask_composite: crate::ir::MaskComposite::Add,
                drop_shadows: Vec::new(),
                clip_rect: Some(clip),
                clip_radii: None,
                transform: Transform2D::IDENTITY,
            },
            DrawCommand::TextRun {
                bounds: Rect {
                    x: 10.0,
                    y: 38.0,
                    width: 120.0,
                    height: 28.0,
                },
                text: "Subpixel".to_owned(),
                style: TextStyle {
                    font_size: 16.0,
                    color: Color::BLACK,
                    decoration_line: TEXT_DECO_UNDERLINE,
                    decoration_color: Some(Color::from_srgb_u8(220, 0, 0, 255)),
                    shadows: vec![TextShadow {
                        offset_x: 2.0,
                        offset_y: 2.0,
                        blur: 3.0,
                        color: Color::from_srgb_u8(0, 180, 0, 255),
                    }],
                    ..TextStyle::default()
                },
                aa_mode: TextAaMode::LcdSubpixelOpaque,
                text_indent: 0.0,
                clip: None,
            },
            DrawCommand::EndLayer,
        ],
    }
}

#[test]
fn gpu_lcd_subpixel_and_asymmetric_shadows_inside_clip_layer() {
    let _gpu_guard = super::tests_parity::gpu_test_lock();
    let Ok(mut gpu) = GpuRenderer::new_headless(GpuBackendPreference::default(), 140, 72, None)
    else {
        eprintln!("SKIP gpu_lcd_subpixel_and_asymmetric_shadows_inside_clip_layer");
        return;
    };
    let clip = Rect {
        x: 4.0,
        y: 4.0,
        width: 132.0,
        height: 64.0,
    };
    let res = gpu.render_display_list_offscreen(&build_lcd_shadow_clip_dl(clip), 1.0);
    assert!(res.is_ok(), "{res:?}");
    let Ok(f) = res else {
        return;
    };
    // Asymmetric blurred box shadow tints blue right-below.
    let sh = px(&f.rgba, 140, 44, 30);
    assert!(sh[2] > sh[0].saturating_add(40), "expected blue asymmetric shadow, got {sh:?}");
    // LCD text inside clip-only layer draws green shadow AND red underline.
    let (mut saw_green, mut saw_red) = (false, false);
    for y in 38..66 {
        for x in 10..120 {
            let p = px(&f.rgba, 140, x, y);
            saw_green |= p[1] > p[0].saturating_add(15) && p[1] > p[2].saturating_add(15);
            saw_red |= p[0] > 180 && p[1] < 90 && p[2] < 90;
        }
    }
    assert!(saw_green && saw_red, "saw_green={saw_green} saw_red={saw_red}");
}
