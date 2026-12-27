//! Phase 2B GPU parity tests for WGSL `FilterOps` color matrices and `OverlayScrollbarH`.

#![cfg(feature = "gpu")]

use super::{GpuBackendPreference, GpuRenderer};
use crate::ir::{
    BlendMode, Color, CornerRadii, FilterOps, MaskSpec, Rect, ScrollbarStyle, ScrollbarWidth,
    Transform2D,
};
use crate::paint::{DisplayList, DrawCommand, rasterize_display_list};

fn px(rgba: &[u8], w: usize, x: usize, y: usize) -> [u8; 4] {
    let i = (y * w + x) * 4;
    [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
}

fn max_rgb_diff(a: [u8; 4], b: [u8; 4]) -> u8 {
    a[0].abs_diff(b[0]).max(a[1].abs_diff(b[1])).max(a[2].abs_diff(b[2]))
}

#[test]
fn gpu_layer_color_filters_match_cpu_reference() {
    let _gpu_guard = super::tests_parity::gpu_test_lock();
    let Ok(mut gpu) = GpuRenderer::new_headless(GpuBackendPreference::default(), 96, 64, None)
    else {
        eprintln!("SKIP gpu_layer_color_filters_match_cpu_reference");
        return;
    };
    let rect = Rect {
        x: 16.0,
        y: 12.0,
        width: 64.0,
        height: 40.0,
    };
    let cases = [
        FilterOps {
            grayscale: 1.0,
            ..FilterOps::default()
        },
        FilterOps {
            invert: 1.0,
            ..FilterOps::default()
        },
        FilterOps {
            sepia: 1.0,
            ..FilterOps::default()
        },
        FilterOps {
            brightness: 0.5,
            contrast: 1.4,
            saturate: 0.6,
            hue_rotate_deg: 90.0,
            ..FilterOps::default()
        },
    ];
    for filters in cases {
        let dl = DisplayList {
            width: 96,
            height: 64,
            commands: vec![
                DrawCommand::Clear(Color::from_srgb_u8(16, 16, 16, 255)),
                DrawCommand::BeginLayer {
                    opacity: 1.0,
                    blur_radius: 0.0,
                    filters,
                    blend_mode: BlendMode::Normal,
                    mask: MaskSpec::None,
                    mask_mode: crate::ir::MaskMode::Alpha,
                    mask_rect: rect,
                    mask_size: crate::ir::BgSize::Auto,
                    mask_position: [0.5, 0.5],
                    mask_repeat: crate::ir::BgRepeat::NoRepeat,
                    mask_composite: crate::ir::MaskComposite::Add,
                    drop_shadows: Vec::new(),
                    clip_rect: None,
                    clip_radii: None,
                    transform: Transform2D::IDENTITY,
                },
                DrawCommand::FillRect {
                    rect,
                    radii: CornerRadii::ZERO,
                    color: Color::from_srgb_u8(210, 80, 40, 255),
                    clip: None,
                },
                DrawCommand::EndLayer,
            ],
        };
        let (gr, cr) = (gpu.render_display_list_offscreen(&dl, 1.0), rasterize_display_list(&dl));
        assert!(gr.is_ok() && cr.is_ok(), "gpu={gr:?} cpu={cr:?}");
        if let (Ok(gf), Ok(cf)) = (gr, cr) {
            let gp = px(&gf.rgba, 96, 48, 32);
            let cp = px(&cf.rgba, 96, 48, 32);
            let outer = px(&gf.rgba, 96, 4, 4);
            assert!(max_rgb_diff(gp, cp) <= 4, "filters={filters:?} gpu={gp:?} cpu={cp:?}");
            assert!(max_rgb_diff(outer, [16, 16, 16, 255]) <= 2, "outer bled: {outer:?}");
        }
    }
}

#[test]
fn gpu_backdrop_color_filter_and_horizontal_scrollbar() {
    let _gpu_guard = super::tests_parity::gpu_test_lock();
    let Ok(mut gpu) = GpuRenderer::new_headless(GpuBackendPreference::default(), 120, 64, None)
    else {
        eprintln!("SKIP gpu_backdrop_color_filter_and_horizontal_scrollbar");
        return;
    };
    let bd_rect = Rect {
        x: 16.0,
        y: 8.0,
        width: 40.0,
        height: 28.0,
    };
    let dl = DisplayList {
        width: 120,
        height: 64,
        commands: vec![
            DrawCommand::Clear(Color::from_srgb_u8(20, 20, 20, 255)),
            DrawCommand::FillRect {
                rect: Rect {
                    x: 0.0,
                    y: 0.0,
                    width: 120.0,
                    height: 40.0,
                },
                radii: CornerRadii::ZERO,
                color: Color::from_srgb_u8(240, 40, 40, 255),
                clip: None,
            },
            // Color-matrix-only backdrop filter (no blur) inverts red -> cyan.
            DrawCommand::BackdropBlur {
                rect: bd_rect,
                radii: CornerRadii::ZERO,
                blur_radius: 0.0,
                filters: FilterOps {
                    invert: 1.0,
                    ..FilterOps::default()
                },
                clip: None,
            },
            // Combined blur + grayscale backdrop turns red neutral gray.
            DrawCommand::BackdropBlur {
                rect: Rect {
                    x: 64.0,
                    y: 8.0,
                    width: 40.0,
                    height: 28.0,
                },
                radii: CornerRadii::ZERO,
                blur_radius: 6.0,
                filters: FilterOps {
                    grayscale: 1.0,
                    ..FilterOps::default()
                },
                clip: None,
            },
            DrawCommand::OverlayScrollbarH {
                viewport: Rect {
                    x: 8.0,
                    y: 42.0,
                    width: 104.0,
                    height: 18.0,
                },
                content_width: 312.0,
                scroll_x: 0.0,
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
        ],
    };
    let (res, cpu_res) = (gpu.render_display_list_offscreen(&dl, 1.0), rasterize_display_list(&dl));
    assert!(res.is_ok() && cpu_res.is_ok(), "gpu={res:?} cpu={cpu_res:?}");
    let (Ok(f), Ok(cf)) = (res, cpu_res) else {
        return;
    };
    let (inv, inv_cpu) = (px(&f.rgba, 120, 36, 22), px(&cf.rgba, 120, 36, 22));
    let gray = px(&f.rgba, 120, 84, 22);
    assert!(max_rgb_diff(inv, inv_cpu) <= 4, "invert gpu={inv:?} cpu={inv_cpu:?}");
    assert!(gray[0].abs_diff(gray[1]) <= 6 && gray[1].abs_diff(gray[2]) <= 6, "gray={gray:?}");
    // Horizontal scrollbar renders green thumb on left and magenta track on right.
    let thumb = px(&f.rgba, 120, 20, 53);
    let track = px(&f.rgba, 120, 100, 53);
    assert!(thumb[1] > 180 && track[0] > 180 && track[1] < 40, "thumb={thumb:?} track={track:?}");
}
