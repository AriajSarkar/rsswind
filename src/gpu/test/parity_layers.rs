//! Live GPU parity tests for multi-`DropShadow`, masks, blend modes, transforms, and backdrops.

#![cfg(feature = "gpu")]

use std::sync::Arc;

use super::{GpuBackendPreference, GpuRenderer};
use crate::ir::{
    BlendMode, Color, ColorSpace, CornerRadii, DropShadow, FilterOps, Gradient, GradientStop,
    HueArc, MaskSpec, ObjectFit, Rect, RgbaImage, Transform2D,
};
use crate::paint::{DisplayList, DrawCommand};

fn px(rgba: &[u8], w: usize, x: usize, y: usize) -> [u8; 4] {
    let i = (y * w + x) * 4;
    [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
}

fn layer(
    rect: Rect,
    mask: MaskSpec,
    blend_mode: BlendMode,
    drop_shadows: Vec<DropShadow>,
    transform: Transform2D,
    clip_rect: Option<Rect>,
    filters: FilterOps,
) -> DrawCommand {
    DrawCommand::BeginLayer {
        opacity: 1.0,
        blur_radius: 0.0,
        filters,
        blend_mode,
        mask,
        mask_mode: crate::ir::MaskMode::Alpha,
        mask_rect: rect,
        mask_size: crate::ir::BgSize::Auto,
        mask_position: [0.5, 0.5],
        mask_repeat: crate::ir::BgRepeat::NoRepeat,
        mask_composite: crate::ir::MaskComposite::Add,
        drop_shadows,
        clip_rect,
        clip_radii: None,
        transform,
    }
}

#[test]
fn gpu_multi_drop_shadow_replays_independently_without_chaining() {
    let _gpu_guard = super::tests_parity::gpu_test_lock();
    let Ok(mut gpu) = GpuRenderer::new_headless(GpuBackendPreference::default(), 96, 96, None)
    else {
        eprintln!("SKIP gpu_multi_drop_shadow_replays_independently_without_chaining");
        return;
    };
    let rect = Rect {
        x: 16.0,
        y: 16.0,
        width: 24.0,
        height: 24.0,
    };
    let dl = DisplayList {
        width: 96,
        height: 96,
        commands: vec![
            DrawCommand::Clear(Color::WHITE),
            layer(
                rect,
                MaskSpec::None,
                BlendMode::Normal,
                vec![
                    DropShadow {
                        offset_x: 32.0,
                        offset_y: 0.0,
                        blur: 0.0,
                        color: Color::from_srgb_u8(255, 0, 0, 255),
                    },
                    DropShadow {
                        offset_x: 0.0,
                        offset_y: 32.0,
                        blur: 0.0,
                        color: Color::from_srgb_u8(0, 0, 255, 255),
                    },
                ],
                Transform2D::IDENTITY,
                None,
                FilterOps {
                    brightness: 1.5,
                    ..FilterOps::default()
                },
            ),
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
    // Source is green, shadow #1 is red at (+32, 0), shadow #2 is blue at (0, +32),
    // and diagonal (+32, +32) stays white (proves shadow #2 did NOT chain off shadow #1).
    let src = px(&f.rgba, 96, 28, 28);
    let s1 = px(&f.rgba, 96, 60, 28);
    let s2 = px(&f.rgba, 96, 28, 60);
    let diag = px(&f.rgba, 96, 60, 60);
    assert!(src[1] > 180 && src[0] < 30, "src={src:?}");
    assert!(s1[0] > 200 && s1[2] < 30, "s1={s1:?}");
    assert!(s2[2] > 200 && s2[0] < 30, "s2={s2:?}");
    assert!(diag[0] > 230 && diag[1] > 230 && diag[2] > 230, "diag chained={diag:?}");
}

fn build_masks_blend_skew_dl() -> DisplayList {
    let stops = vec![
        GradientStop {
            position: 0.0,
            color: Color::WHITE,
        },
        GradientStop {
            position: 1.0,
            color: Color::TRANSPARENT,
        },
    ];
    let rad_mask = MaskSpec::RadialGradient(Gradient::Radial {
        center: [0.5, 0.5],
        radius: 0.5,
        radial_circle: false,
        space: ColorSpace::Srgb,
        hue_arc: HueArc::Shorter,
        repeating: false,
        stops: stops.clone(),
    });
    let conic_mask = MaskSpec::ConicGradient(Gradient::Conic {
        from_angle_deg: 0.0,
        center: [0.5, 0.5],
        space: ColorSpace::Srgb,
        hue_arc: HueArc::Shorter,
        repeating: false,
        stops,
    });
    let mk_rect = |x, y, width, height| Rect {
        x,
        y,
        width,
        height,
    };
    let (r_mask, c_mask, blend_r, xf_r) = (
        mk_rect(4.0, 4.0, 40.0, 40.0),
        mk_rect(52.0, 4.0, 40.0, 40.0),
        mk_rect(100.0, 4.0, 40.0, 40.0),
        mk_rect(16.0, 52.0, 40.0, 24.0),
    );
    let fill = |rect, color| DrawCommand::FillRect {
        rect,
        radii: CornerRadii::ZERO,
        color,
        clip: None,
    };
    let red = Color::from_srgb_u8(255, 0, 0, 255);
    let icon = Arc::new(RgbaImage {
        width: 4,
        height: 4,
        rgba: [0, 255, 0, 255].repeat(16),
    });
    let skew = Transform2D {
        origin_x: 0.0,
        origin_y: 0.0,
        skew_x_deg: 35.0,
        ..Transform2D::IDENTITY
    };
    let f = FilterOps::default();
    DisplayList {
        width: 160,
        height: 96,
        commands: vec![
            DrawCommand::Clear(Color::BLACK),
            layer(r_mask, rad_mask, BlendMode::Normal, vec![], Transform2D::IDENTITY, None, f),
            fill(r_mask, red),
            DrawCommand::EndLayer,
            layer(c_mask, conic_mask, BlendMode::Normal, vec![], Transform2D::IDENTITY, None, f),
            fill(c_mask, red),
            DrawCommand::EndLayer,
            fill(blend_r, Color::from_srgb_u8(0, 0, 255, 255)),
            layer(
                blend_r,
                MaskSpec::None,
                BlendMode::Multiply,
                vec![],
                Transform2D::IDENTITY,
                None,
                f,
            ),
            fill(blend_r, red),
            DrawCommand::EndLayer,
            layer(xf_r, MaskSpec::None, BlendMode::Normal, vec![], skew, None, f),
            fill(xf_r, red),
            DrawCommand::EndLayer,
            DrawCommand::Image {
                rect: mk_rect(84.0, 52.0, 64.0, 16.0),
                radii: CornerRadii::ZERO,
                image: icon,
                object_fit: ObjectFit::Contain,
                object_position: [1.0, 0.5],
                clip: None,
            },
        ],
    }
}

#[test]
fn gpu_masks_blend_mode_origin_skew_and_object_position() {
    let _gpu_guard = super::tests_parity::gpu_test_lock();
    let Ok(mut gpu) = GpuRenderer::new_headless(GpuBackendPreference::default(), 160, 96, None)
    else {
        eprintln!("SKIP gpu_masks_blend_mode_origin_skew_and_object_position");
        return;
    };
    let res = gpu.render_display_list_offscreen(&build_masks_blend_skew_dl(), 1.0);
    assert!(res.is_ok(), "{res:?}");
    let Ok(f) = res else {
        return;
    };
    // Radial mask: opaque center, faded corner.
    assert!(px(&f.rgba, 160, 24, 24)[0] > 200 && px(&f.rgba, 160, 6, 6)[0] < 30);
    // Conic mask: 12 o'clock opaque, just counter-clockwise of 12 o'clock faded.
    assert!(px(&f.rgba, 160, 74, 8)[0] > 180 && px(&f.rgba, 160, 69, 8)[0] < 40);
    // Multiply red over blue yields dark (~0, 0, 0).
    let mult = px(&f.rgba, 160, 120, 24);
    assert!(mult[0] < 20 && mult[2] < 20, "mult={mult:?}");
    // Skew shifts bottom edge right past x=56 while top-left stays anchored at (16, 52).
    assert!(px(&f.rgba, 160, 18, 53)[0] > 200 && px(&f.rgba, 160, 62, 74)[0] > 200);
    // ObjectPosition right-aligned icon hits x=140 and leaves x=92 empty.
    assert!(px(&f.rgba, 160, 140, 60)[1] > 200 && px(&f.rgba, 160, 92, 60)[1] < 20);
}
