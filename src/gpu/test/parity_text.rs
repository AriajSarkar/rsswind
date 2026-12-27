//! Live GPU parity tests for box shadows, scrollbars, text decorations/shadows, and backdrops.

#![cfg(feature = "gpu")]

use super::{GpuBackendPreference, GpuRenderer};
use crate::ir::{
    BlendMode, BoxShadow, Color, CornerRadii, FilterOps, LineStyle, MaskSpec, Rect, ScrollbarStyle,
    ScrollbarWidth, TEXT_DECO_LINE_THROUGH, TEXT_DECO_OVERLINE, TEXT_DECO_UNDERLINE, TextAaMode,
    TextShadow, TextStyle, Transform2D,
};
use crate::paint::{DisplayList, DrawCommand};

fn px(rgba: &[u8], w: usize, x: usize, y: usize) -> [u8; 4] {
    let i = (y * w + x) * 4;
    [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
}

fn build_shadow_scrollbar_text_dl() -> DisplayList {
    let asym = CornerRadii {
        top_left: 22.0,
        top_right: 0.0,
        bottom_right: 0.0,
        bottom_left: 0.0,
    };
    let mk_rect = |x, y, width, height| Rect {
        x,
        y,
        width,
        height,
    };
    let box_sh = |blur, color, inset| BoxShadow {
        offset_x: 0.0,
        offset_y: 0.0,
        blur,
        spread: 0.0,
        color,
        inset,
    };
    DisplayList {
        width: 160,
        height: 110,
        commands: vec![
            DrawCommand::Clear(Color::WHITE),
            DrawCommand::BoxShadow {
                rect: mk_rect(12.0, 12.0, 48.0, 44.0),
                radii: asym,
                shadow: box_sh(2.0, Color::BLACK, false),
                clip: None,
            },
            DrawCommand::BoxShadow {
                rect: mk_rect(76.0, 12.0, 48.0, 44.0),
                radii: CornerRadii::ZERO,
                shadow: box_sh(8.0, Color::from_srgb_u8(20, 40, 200, 255), true),
                clip: None,
            },
            DrawCommand::OverlayScrollbar {
                viewport: mk_rect(132.0, 8.0, 24.0, 92.0),
                content_height: 300.0,
                scroll_y: 0.0,
                style: ScrollbarStyle {
                    width: ScrollbarWidth::Auto,
                    thumb_color: Some(Color::from_srgb_u8(0, 220, 80, 255)),
                    track_color: Some(Color::from_srgb_u8(240, 0, 240, 255)),
                    hover_thumb_color: None,
                    gutter_stable: false,
                },
                hovered: false,
                active: false,
                reserve_corner: 0.0,
                clip: None,
            },
            DrawCommand::TextRun {
                bounds: mk_rect(12.0, 66.0, 110.0, 36.0),
                text: "Hello".to_owned(),
                style: TextStyle {
                    font_size: 16.0,
                    color: Color::BLACK,
                    decoration_line: TEXT_DECO_UNDERLINE
                        | TEXT_DECO_LINE_THROUGH
                        | TEXT_DECO_OVERLINE,
                    decoration_color: Some(Color::from_srgb_u8(255, 0, 0, 255)),
                    decoration_style: LineStyle::Dashed,
                    decoration_thickness: Some(2.0),
                    shadows: vec![TextShadow {
                        offset_x: 4.0,
                        offset_y: 4.0,
                        blur: 2.0,
                        color: Color::from_srgb_u8(0, 120, 255, 255),
                    }],
                    ..TextStyle::default()
                },
                aa_mode: TextAaMode::GrayscaleStemDarkened,
                text_indent: 0.0,
                clip: None,
            },
        ],
    }
}

#[test]
fn gpu_asymmetric_box_shadow_inset_scrollbar_and_text_decorations() {
    let _gpu_guard = super::tests_parity::gpu_test_lock();
    let Ok(mut gpu) = GpuRenderer::new_headless(GpuBackendPreference::default(), 160, 110, None)
    else {
        eprintln!("SKIP gpu_asymmetric_box_shadow_inset_scrollbar_and_text_decorations");
        return;
    };
    let res = gpu.render_display_list_offscreen(&build_shadow_scrollbar_text_dl(), 1.0);
    assert!(res.is_ok(), "{res:?}");
    let Ok(f) = res else {
        return;
    };
    // Asymmetric shadow keeps top-left corner white while sharp bottom-right is black.
    assert!(px(&f.rgba, 160, 13, 13)[0] > 230 && px(&f.rgba, 160, 58, 54)[0] < 40);
    // Inset shadow tints inner edge blue while center stays white.
    let inner_edge = px(&f.rgba, 160, 77, 34);
    let inner_center = px(&f.rgba, 160, 100, 34);
    assert!(
        inner_edge[2] > inner_edge[0] + 40 && inner_center[0] > inner_edge[0] + 40,
        "edge={inner_edge:?} center={inner_center:?}"
    );
    // Scrollbar renders both track (magenta at bottom) and thumb (green at top).
    let thumb = px(&f.rgba, 160, 150, 18);
    let track = px(&f.rgba, 160, 150, 92);
    assert!(thumb[1] > 180 && track[0] > 180 && track[1] < 40);
    // Text shadow (blue) and dashed red decoration lines both appear inside text bounds.
    let (mut saw_red, mut saw_blue) = (false, false);
    for y in 66..102 {
        for x in 12..120 {
            let p = px(&f.rgba, 160, x, y);
            saw_red |= p[0] > 200 && p[1] < 80 && p[2] < 80;
            saw_blue |= p[2] > 180 && p[0] < 120;
        }
    }
    assert!(saw_red && saw_blue, "saw_red={saw_red} saw_blue={saw_blue}");
}

#[test]
fn gpu_backdrop_blur_in_clip_only_layer_and_format_reuse() {
    let _gpu_guard = super::tests_parity::gpu_test_lock();
    let Ok(mut gpu) = GpuRenderer::new_headless(GpuBackendPreference::default(), 96, 64, None)
    else {
        eprintln!("SKIP gpu_backdrop_blur_in_clip_only_layer_and_format_reuse");
        return;
    };
    let clip = Rect {
        x: 16.0,
        y: 8.0,
        width: 64.0,
        height: 48.0,
    };
    let dl = DisplayList {
        width: 96,
        height: 64,
        commands: vec![
            DrawCommand::Clear(Color::BLACK),
            DrawCommand::FillRect {
                rect: Rect {
                    x: 0.0,
                    y: 0.0,
                    width: 48.0,
                    height: 64.0,
                },
                radii: CornerRadii::ZERO,
                color: Color::from_srgb_u8(255, 0, 0, 255),
                clip: None,
            },
            DrawCommand::FillRect {
                rect: Rect {
                    x: 48.0,
                    y: 0.0,
                    width: 48.0,
                    height: 64.0,
                },
                radii: CornerRadii::ZERO,
                color: Color::from_srgb_u8(0, 0, 255, 255),
                clip: None,
            },
            DrawCommand::BeginLayer {
                opacity: 1.0,
                blur_radius: 0.0,
                filters: FilterOps::default(),
                blend_mode: BlendMode::Normal,
                mask: MaskSpec::None,
                mask_mode: crate::ir::MaskMode::Alpha,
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
            DrawCommand::BackdropBlur {
                rect: Rect {
                    x: 24.0,
                    y: 16.0,
                    width: 48.0,
                    height: 32.0,
                },
                radii: CornerRadii::ZERO,
                blur_radius: 16.0,
                filters: FilterOps {
                    contrast: 1.2,
                    ..FilterOps::default()
                },
                clip: None,
            },
            DrawCommand::EndLayer,
        ],
    };
    let res = gpu.render_display_list_offscreen(&dl, 1.0);
    assert!(res.is_ok(), "{res:?}");
    let Ok(f) = res else {
        return;
    };
    let seam = px(&f.rgba, 96, 46, 32);
    assert!(seam[0] > 60 && seam[2] > 60, "expected blurred seam inside clip-only layer: {seam:?}");
    assert_eq!(gpu.backdrop.as_ref().map(|s| s.format), Some(wgpu::TextureFormat::Rgba8Unorm));
}
