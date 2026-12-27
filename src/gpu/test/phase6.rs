//! Phase 6 GPU parity tests: linear-light Gaussian blur (no sRGB darkening dip) and outer
//! `blur` + `drop_shadow` wrapping a nested `BackdropBlur` + color-matrix inner layer.

#![cfg(feature = "gpu")]

use super::{GpuBackendPreference, GpuRenderer};
use crate::ir::{
    BlendMode, Color, CornerRadii, DropShadow, FilterOps, MaskMode, MaskSpec, Rect, Transform2D,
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
fn gpu_linear_light_backdrop_blur_matches_cpu_without_srgb_darkening() {
    let _gpu_guard = super::tests_parity::gpu_test_lock();
    let Ok(mut gpu) = GpuRenderer::new_headless(GpuBackendPreference::default(), 96, 64, None)
    else {
        eprintln!("SKIP gpu_linear_light_backdrop_blur_matches_cpu_without_srgb_darkening");
        return;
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
                color: Color::from_srgb_u8(0, 255, 0, 255),
                clip: None,
            },
            DrawCommand::BackdropBlur {
                rect: Rect {
                    x: 20.0,
                    y: 12.0,
                    width: 56.0,
                    height: 40.0,
                },
                radii: CornerRadii::ZERO,
                blur_radius: 16.0,
                filters: FilterOps::default(),
                clip: None,
            },
        ],
    };
    let (gr, cr) = (gpu.render_display_list_offscreen(&dl, 1.0), rasterize_display_list(&dl));
    assert!(gr.is_ok() && cr.is_ok(), "gpu={gr:?} cpu={cr:?}");
    if let (Ok(gf), Ok(cf)) = (gr, cr) {
        // Linear-light 50/50 red+green is bright yellow (~[188, 188, 0]), NOT muddy sRGB [127,127,0].
        let gs = px(&gf.rgba, 96, 48, 32);
        let cs = px(&cf.rgba, 96, 48, 32);
        assert!(gs[0] > 160 && gs[1] > 160, "expected linear-light yellow, got {gs:?}");
        assert!(max_rgb_diff(gs, cs) <= 12, "gpu={gs:?} cpu={cs:?}");
    }
}

#[test]
fn gpu_outer_blur_and_drop_shadow_wrap_nested_backdrop_and_filter_layer() {
    let _gpu_guard = super::tests_parity::gpu_test_lock();
    let Ok(mut gpu) = GpuRenderer::new_headless(GpuBackendPreference::default(), 120, 88, None)
    else {
        eprintln!("SKIP gpu_outer_blur_and_drop_shadow_wrap_nested_backdrop_and_filter_layer");
        return;
    };
    let rect = Rect {
        x: 16.0,
        y: 12.0,
        width: 56.0,
        height: 40.0,
    };
    let dl = DisplayList {
        width: 120,
        height: 88,
        commands: vec![
            DrawCommand::Clear(Color::WHITE),
            DrawCommand::BeginLayer {
                opacity: 1.0,
                blur_radius: 4.0,
                filters: FilterOps {
                    grayscale: 1.0,
                    ..FilterOps::default()
                },
                blend_mode: BlendMode::Normal,
                mask: MaskSpec::None,
                mask_mode: MaskMode::Alpha,
                mask_rect: rect,
                mask_size: crate::ir::BgSize::Auto,
                mask_position: [0.5, 0.5],
                mask_repeat: crate::ir::BgRepeat::NoRepeat,
                mask_composite: crate::ir::MaskComposite::Add,
                drop_shadows: vec![
                    DropShadow {
                        offset_x: 24.0,
                        offset_y: 0.0,
                        blur: 2.0,
                        color: Color::from_srgb_u8(255, 0, 0, 255),
                    },
                    DropShadow {
                        offset_x: 0.0,
                        offset_y: 24.0,
                        blur: 2.0,
                        color: Color::from_srgb_u8(0, 0, 255, 255),
                    },
                ],
                clip_rect: None,
                clip_radii: None,
                transform: Transform2D::IDENTITY,
            },
            DrawCommand::FillRect {
                rect: Rect {
                    x: 16.0,
                    y: 12.0,
                    width: 28.0,
                    height: 40.0,
                },
                radii: CornerRadii::ZERO,
                color: Color::from_srgb_u8(255, 0, 0, 255),
                clip: None,
            },
            DrawCommand::FillRect {
                rect: Rect {
                    x: 44.0,
                    y: 12.0,
                    width: 28.0,
                    height: 40.0,
                },
                radii: CornerRadii::ZERO,
                color: Color::from_srgb_u8(0, 255, 0, 255),
                clip: None,
            },
            DrawCommand::BackdropBlur {
                rect: Rect {
                    x: 24.0,
                    y: 20.0,
                    width: 40.0,
                    height: 24.0,
                },
                radii: CornerRadii::ZERO,
                blur_radius: 10.0,
                filters: FilterOps::default(),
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
    // Center inside outer grayscale + blur + inner backdrop blur is neutral gray.
    let center = px(&f.rgba, 120, 44, 32);
    assert!(center[0].abs_diff(center[1]) <= 6 && center[1].abs_diff(center[2]) <= 6, "{center:?}");
    // Independent outer drop shadows: red at (+24, 0), blue at (0, +24), white diagonal.
    let s1 = px(&f.rgba, 120, 84, 32);
    let s2 = px(&f.rgba, 120, 44, 64);
    let diag = px(&f.rgba, 120, 88, 68);
    assert!(s1[0] > 180 && s1[2] < 40, "outer red shadow missing: {s1:?}");
    assert!(s2[2] > 180 && s2[0] < 40, "outer blue shadow missing: {s2:?}");
    assert!(diag[0] > 230 && diag[1] > 230 && diag[2] > 230, "shadows chained: {diag:?}");
}

#[test]
fn gpu_outer_blur_and_drop_shadow_without_color_matrix_preserves_layer() {
    let _gpu_guard = super::tests_parity::gpu_test_lock();
    let Ok(mut gpu) = GpuRenderer::new_headless(GpuBackendPreference::default(), 112, 64, None)
    else {
        eprintln!("SKIP gpu_outer_blur_and_drop_shadow_without_color_matrix_preserves_layer");
        return;
    };
    let rect = Rect {
        x: 16.0,
        y: 12.0,
        width: 48.0,
        height: 40.0,
    };
    let dl = DisplayList {
        width: 112,
        height: 64,
        commands: vec![
            DrawCommand::Clear(Color::WHITE),
            DrawCommand::BeginLayer {
                opacity: 1.0,
                blur_radius: 4.0,
                filters: FilterOps::default(),
                blend_mode: BlendMode::Normal,
                mask: MaskSpec::None,
                mask_mode: MaskMode::Alpha,
                mask_rect: rect,
                mask_size: crate::ir::BgSize::Auto,
                mask_position: [0.5, 0.5],
                mask_repeat: crate::ir::BgRepeat::NoRepeat,
                mask_composite: crate::ir::MaskComposite::Add,
                drop_shadows: vec![DropShadow {
                    offset_x: 24.0,
                    offset_y: 0.0,
                    blur: 2.0,
                    color: Color::from_srgb_u8(255, 0, 0, 255),
                }],
                clip_rect: None,
                clip_radii: None,
                transform: Transform2D::IDENTITY,
            },
            DrawCommand::FillRect {
                rect,
                radii: CornerRadii::ZERO,
                color: Color::from_srgb_u8(0, 200, 0, 255),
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
    let body = px(&f.rgba, 112, 40, 32);
    let shadow = px(&f.rgba, 112, 76, 32);
    assert!(body[1] > 170 && body[0] < 40, "green body clobbered by shadow: {body:?}");
    assert!(shadow[0] > 180 && shadow[1] < 40, "red shadow missing: {shadow:?}");
}
