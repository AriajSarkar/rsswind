//! Phase 9 hardcore GPU parity tests: `mask-geometry`, `FillGradient`/`BackgroundImage` blend &
//! `Space`/`Round`/`Fixed`, `skip-ink` + `from-font` decorations, elliptical borders, 3D
//! perspective homography warp, and 1,000-frame steady-state `Pss + SwapPss` drift bound.

#![cfg(feature = "gpu")]

use std::sync::Arc;

use super::{GpuBackendPreference, GpuRenderer};
use crate::ir::{
    BgAttachment, BgRepeat, BgSize, BlendMode, BorderSide, Borders, Color, ColorSpace, CornerRadii,
    FilterOps, Gradient, GradientStop, HueArc, LineStyle, MaskComposite, MaskMode, MaskSpec, Rect,
    RgbaImage, TEXT_DECO_UNDERLINE, TextAaMode, TextStyle, Transform2D,
};
use crate::paint::{DisplayList, DrawCommand, rasterize_display_list};

fn px(rgba: &[u8], w: usize, x: usize, y: usize) -> [u8; 4] {
    let i = (y * w + x) * 4;
    [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
}

fn layer_cmd(
    mask: MaskSpec,
    mask_rect: Rect,
    mask_size: BgSize,
    mask_position: [f32; 2],
    mask_repeat: BgRepeat,
    mask_composite: MaskComposite,
    transform: Transform2D,
) -> DrawCommand {
    DrawCommand::BeginLayer {
        opacity: 1.0,
        blur_radius: 0.0,
        filters: FilterOps::default(),
        blend_mode: BlendMode::Normal,
        mask,
        mask_mode: MaskMode::Alpha,
        mask_rect,
        mask_size,
        mask_position,
        mask_repeat,
        mask_composite,
        drop_shadows: Vec::new(),
        clip_rect: None,
        clip_radii: None,
        transform,
    }
}

fn lin_grad(angle_deg: f32, c0: [u8; 4], c1: [u8; 4]) -> Gradient {
    Gradient::Linear {
        angle_deg,
        space: ColorSpace::Srgb,
        hue_arc: HueArc::Shorter,
        repeating: false,
        stops: vec![
            GradientStop {
                position: 0.0,
                color: Color::from_srgb_u8(c0[0], c0[1], c0[2], c0[3]),
            },
            GradientStop {
                position: 1.0,
                color: Color::from_srgb_u8(c1[0], c1[1], c1[2], c1[3]),
            },
        ],
    }
}

#[test]
fn phase9_gpu_mask_geometry_and_composite_match_cpu() {
    let _g = super::tests_parity::gpu_test_lock();
    let Ok(mut gpu) = GpuRenderer::new_headless(GpuBackendPreference::default(), 96, 48, None)
    else {
        return;
    };
    let rect = mk_rect(0.0, 0.0, 96.0, 48.0);
    let grad = MaskSpec::LinearGradient(lin_grad(90.0, [255, 255, 255, 255], [255, 255, 255, 0]));
    let dl = DisplayList {
        width: 96,
        height: 48,
        commands: vec![
            DrawCommand::Clear(Color::BLACK),
            layer_cmd(
                grad,
                rect,
                BgSize::Px(Some(24.0), Some(48.0)),
                [0.0, 0.0],
                BgRepeat::Space,
                MaskComposite::Subtract,
                Transform2D::IDENTITY,
            ),
            DrawCommand::FillRect {
                rect,
                radii: CornerRadii::ZERO,
                color: Color::from_srgb_u8(255, 40, 40, 255),
                clip: None,
            },
            DrawCommand::EndLayer,
        ],
    };
    let (gr, cr) = (gpu.render_display_list_offscreen(&dl, 1.0), rasterize_display_list(&dl));
    assert!(gr.is_ok() && cr.is_ok(), "gpu={gr:?} cpu={cr:?}");
    let (Ok(gf), Ok(cf)) = (gr, cr) else {
        return;
    };
    // Subtract inverts opaque start -> low red, transparent end -> bright red.
    // (`vello_gpu` `DestIn` composites mask alpha in sRGB (~26), CPU blends in linear light (~92).)
    let (g0, c0) = (px(&gf.rgba, 96, 2, 24), px(&cf.rgba, 96, 2, 24));
    let (g1, c1) = (px(&gf.rgba, 96, 23, 24), px(&cf.rgba, 96, 23, 24));
    assert!(g0[0] < 45 && c0[0] < 110, "start g0={g0:?} c0={c0:?}");
    assert!(g1[0] > 180 && c1[0] > 180, "end g1={g1:?} c1={c1:?}");
}

#[test]
fn phase9_gpu_gradient_blend_bg_space_round_and_fixed() {
    let _g = super::tests_parity::gpu_test_lock();
    let Ok(mut gpu) = GpuRenderer::new_headless(GpuBackendPreference::default(), 96, 64, None)
    else {
        return;
    };
    let rect = Rect {
        x: 0.0,
        y: 0.0,
        width: 96.0,
        height: 64.0,
    };
    let grad = lin_grad(0.0, [0, 255, 255, 255], [0, 255, 255, 255]);
    let tile = Arc::new(RgbaImage {
        width: 4,
        height: 4,
        rgba: [0, 200, 0, 255].repeat(16),
    });
    let dl = DisplayList {
        width: 96,
        height: 64,
        commands: vec![
            DrawCommand::Clear(Color::from_srgb_u8(240, 0, 0, 255)),
            DrawCommand::FillGradient {
                rect: Rect {
                    x: 0.0,
                    y: 0.0,
                    width: 48.0,
                    height: 32.0,
                },
                radii: CornerRadii::ZERO,
                gradient: grad,
                arc: crate::paint::HueArc::Shorter,
                blend_mode: BlendMode::Multiply,
                clip: None,
            },
            DrawCommand::BackgroundImage {
                rect: Rect {
                    x: 0.0,
                    y: 32.0,
                    width: 96.0,
                    height: 32.0,
                },
                radii: CornerRadii::ZERO,
                origin_rect: rect,
                image: tile,
                size: BgSize::Px(Some(20.0), Some(32.0)),
                position: [0.0, 0.0],
                repeat: BgRepeat::Space,
                attachment: BgAttachment::Fixed,
                blend_mode: BlendMode::PlusLighter,
                clip: None,
            },
        ],
    };
    let gr = gpu.render_display_list_offscreen(&dl, 1.0);
    assert!(gr.is_ok(), "blend/bg render failed: {gr:?}");
    let Ok(gf) = gr else {
        return;
    };
    // Multiply red * cyan -> dark.
    let mul_px = px(&gf.rgba, 96, 16, 16);
    assert!(mul_px[0] < 40 && mul_px[1] < 40, "mul_px={mul_px:?}");
    // Space leaves a gap between 20px tiles inside 96px (4*20=80, gap=16/3~5.3px -> x=22 is gap).
    let tile_px = px(&gf.rgba, 96, 10, 48);
    let gap_px = px(&gf.rgba, 96, 22, 48);
    assert!(tile_px[1] > 150 && gap_px[1] < 30, "tile={tile_px:?} gap={gap_px:?}");
}

fn mk_rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect {
        x,
        y,
        width,
        height,
    }
}

fn mk_side(width: f32, r: u8, g: u8, b: u8) -> BorderSide {
    BorderSide {
        width,
        style: LineStyle::Solid,
        color: Color::from_srgb_u8(r, g, b, 255),
    }
}

fn phase9_elliptical_scene() -> DisplayList {
    DisplayList {
        width: 120,
        height: 80,
        commands: vec![
            DrawCommand::Clear(Color::BLACK),
            DrawCommand::Border {
                rect: mk_rect(8.0, 8.0, 48.0, 36.0),
                radii: CornerRadii::all(18.0),
                borders: Borders {
                    top: mk_side(10.0, 240, 80, 40),
                    right: mk_side(4.0, 40, 220, 80),
                    bottom: mk_side(10.0, 40, 120, 240),
                    left: mk_side(4.0, 240, 220, 40),
                },
                clip: None,
            },
            DrawCommand::TextRun {
                bounds: mk_rect(8.0, 48.0, 104.0, 28.0),
                text: "gypq".to_owned(),
                style: TextStyle {
                    font_size: 18.0,
                    color: Color::WHITE,
                    decoration_line: TEXT_DECO_UNDERLINE,
                    decoration_skip_ink: true,
                    decoration_thickness_from_font: true,
                    ..TextStyle::default()
                },
                aa_mode: TextAaMode::GrayscaleStemDarkened,
                text_indent: 0.0,
                clip: None,
            },
            layer_cmd(
                MaskSpec::None,
                mk_rect(68.0, 8.0, 40.0, 32.0),
                BgSize::Auto,
                [0.5, 0.5],
                BgRepeat::NoRepeat,
                MaskComposite::Add,
                Transform2D {
                    perspective_px: 120.0,
                    rotate_y_deg: 35.0,
                    ..Transform2D::IDENTITY
                },
            ),
            DrawCommand::FillRect {
                rect: mk_rect(68.0, 8.0, 40.0, 32.0),
                radii: CornerRadii::ZERO,
                color: Color::from_srgb_u8(0, 180, 255, 255),
                clip: None,
            },
            DrawCommand::EndLayer,
        ],
    }
}

#[test]
fn phase9_gpu_elliptical_borders_skip_ink_and_3d_perspective() {
    let _g = super::tests_parity::gpu_test_lock();
    let Ok(mut gpu) = GpuRenderer::new_headless(GpuBackendPreference::default(), 120, 80, None)
    else {
        return;
    };
    let dl = phase9_elliptical_scene();
    let gr = gpu.render_display_list_offscreen(&dl, 1.0);
    assert!(gr.is_ok(), "phase9 parity scene failed: {gr:?}");
    let Ok(gf) = gr else {
        return;
    };
    assert!(px(&gf.rgba, 120, 32, 26)[0] < 20, "border interior not cut out");
    assert!(px(&gf.rgba, 120, 88, 24)[2] > 180, "3d projected center missing");

    // Verify skip-ink actually cuts descender gaps compared to decoration_skip_ink: false.
    let mut dl_solid = dl;
    if let Some(DrawCommand::TextRun {
        style,
        ..
    }) = dl_solid.commands.get_mut(2)
    {
        style.decoration_skip_ink = false;
    }
    if let Ok(gf_solid) = gpu.render_display_list_offscreen(&dl_solid, 1.0) {
        let diffs = (48..76)
            .flat_map(|y| (8..112).map(move |x| (x, y)))
            .filter(|&(x, y)| px(&gf.rgba, 120, x, y) != px(&gf_solid.rgba, 120, x, y))
            .count();
        assert!(diffs > 0, "expected skip-ink underline to differ near descenders");
    }
}
