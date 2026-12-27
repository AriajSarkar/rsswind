//! Live GPU parity tests for borders, outlines, gradients, box shadows, scrollbars, and text.

#![cfg(feature = "gpu")]

use super::{GpuBackendPreference, GpuRenderer};
use crate::ir::{
    BorderSide, Borders, Color, ColorSpace, CornerRadii, Gradient, GradientStop, HueArc, LineStyle,
    Outline, Rect,
};
use crate::paint::{DisplayList, DrawCommand, HueArc as PaintHueArc};

fn px(rgba: &[u8], w: usize, x: usize, y: usize) -> [u8; 4] {
    let i = (y * w + x) * 4;
    [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
}

fn dl_of(w: u32, h: u32, clear: Color, cmds: Vec<DrawCommand>) -> DisplayList {
    let mut commands = Vec::with_capacity(cmds.len() + 1);
    commands.push(DrawCommand::Clear(clear));
    commands.extend(cmds);
    DisplayList {
        width: w,
        height: h,
        commands,
    }
}

fn stop(position: f32, r: u8, g: u8, b: u8) -> GradientStop {
    GradientStop {
        position,
        color: Color::from_srgb_u8(r, g, b, 255),
    }
}

#[test]
fn gpu_dashed_dotted_non_uniform_borders_and_outline() {
    let _gpu_guard = super::tests_parity::gpu_test_lock();
    let Ok(mut gpu) = GpuRenderer::new_headless(GpuBackendPreference::default(), 120, 96, None)
    else {
        eprintln!("SKIP gpu_dashed_dotted_non_uniform_borders_and_outline");
        return;
    };
    let white = Color::WHITE;
    let red = Color::from_srgb_u8(255, 0, 0, 255);
    let blue = Color::from_srgb_u8(0, 0, 255, 255);
    let mk_uni = |y: f32, style: LineStyle| {
        let side = BorderSide {
            width: 4.0,
            color: white,
            style,
        };
        DrawCommand::Border {
            rect: Rect {
                x: 10.0,
                y,
                width: 100.0,
                height: 20.0,
            },
            radii: CornerRadii::ZERO,
            borders: Borders {
                top: side,
                right: side,
                bottom: side,
                left: side,
            },
            clip: None,
        }
    };
    let dl = dl_of(
        120,
        96,
        Color::BLACK,
        vec![
            mk_uni(8.0, LineStyle::Dashed),
            mk_uni(34.0, LineStyle::Dotted),
            DrawCommand::Border {
                rect: Rect {
                    x: 10.0,
                    y: 62.0,
                    width: 40.0,
                    height: 24.0,
                },
                radii: CornerRadii::all(10.0),
                borders: Borders {
                    top: BorderSide {
                        width: 4.0,
                        color: red,
                        style: LineStyle::Solid,
                    },
                    left: BorderSide {
                        width: 4.0,
                        color: blue,
                        style: LineStyle::Solid,
                    },
                    ..Borders::default()
                },
                clip: None,
            },
            DrawCommand::Outline {
                rect: Rect {
                    x: 68.0,
                    y: 66.0,
                    width: 36.0,
                    height: 16.0,
                },
                radii: CornerRadii::ZERO,
                outline: Outline {
                    width: 3.0,
                    offset: 2.0,
                    color: red,
                    style: LineStyle::Dashed,
                },
                clip: None,
            },
        ],
    );
    let frame = gpu.render_display_list_offscreen(&dl, 1.0);
    assert!(frame.is_ok(), "{frame:?}");
    let Ok(f) = frame else {
        return;
    };
    // Dashed and dotted top edges must alternate bright strokes and dark gaps.
    let dash_vals: Vec<u8> = (14..104).map(|x| px(&f.rgba, 120, x, 10)[0]).collect();
    assert!(dash_vals.iter().any(|&v| v > 200) && dash_vals.iter().any(|&v| v < 30));
    let dot_vals: Vec<u8> = (14..104).map(|x| px(&f.rgba, 120, x, 36)[0]).collect();
    assert!(dot_vals.iter().any(|&v| v > 200) && dot_vals.iter().any(|&v| v < 30));
    // Rounded non-uniform corner stays clipped black; dashed outline alternates red and black.
    assert!(px(&f.rgba, 120, 10, 62)[0] < 20 && px(&f.rgba, 120, 10, 62)[2] < 20);
    let out_vals: Vec<u8> = (66..106).map(|x| px(&f.rgba, 120, x, 62)[0]).collect();
    assert!(out_vals.iter().any(|&v| v > 180) && out_vals.iter().any(|&v| v < 30));
}

#[test]
fn gpu_gradients_match_css_directions_circle_repeat_and_hue_arc() {
    let _gpu_guard = super::tests_parity::gpu_test_lock();
    let Ok(mut gpu) = GpuRenderer::new_headless(GpuBackendPreference::default(), 160, 120, None)
    else {
        eprintln!("SKIP gpu_gradients_match_css_directions_circle_repeat_and_hue_arc");
        return;
    };
    let fill = |x: f32, y: f32, w: f32, h: f32, gradient: Gradient| DrawCommand::FillGradient {
        rect: Rect {
            x,
            y,
            width: w,
            height: h,
        },
        radii: CornerRadii::ZERO,
        gradient,
        arc: PaintHueArc::Shorter,
        blend_mode: crate::ir::BlendMode::Normal,
        clip: None,
    };
    let lin = |angle_deg: f32, repeating: bool, stops: Vec<GradientStop>| Gradient::Linear {
        angle_deg,
        space: ColorSpace::Srgb,
        hue_arc: HueArc::Shorter,
        repeating,
        stops,
    };
    let rad = |radial_circle: bool| Gradient::Radial {
        center: [0.5, 0.5],
        radius: 0.5,
        radial_circle,
        space: ColorSpace::Srgb,
        hue_arc: HueArc::Shorter,
        repeating: false,
        stops: vec![stop(0.0, 255, 255, 255), stop(1.0, 0, 0, 0)],
    };
    let hue = |hue_arc: HueArc| Gradient::Linear {
        angle_deg: 90.0,
        space: ColorSpace::Oklch,
        hue_arc,
        repeating: false,
        stops: vec![stop(0.0, 255, 0, 0), stop(1.0, 255, 255, 0)],
    };
    let dl = dl_of(
        160,
        120,
        Color::BLACK,
        vec![
            // Linear 0deg (bottom->top), unsorted stops, repeating linear, elliptical vs circle radial.
            fill(
                0.0,
                0.0,
                80.0,
                30.0,
                lin(0.0, false, vec![stop(1.0, 0, 0, 255), stop(0.0, 255, 0, 0)]),
            ),
            fill(
                80.0,
                0.0,
                80.0,
                30.0,
                lin(90.0, true, vec![stop(0.0, 255, 0, 0), stop(0.25, 0, 255, 0)]),
            ),
            fill(0.0, 30.0, 80.0, 30.0, rad(false)),
            fill(80.0, 30.0, 80.0, 30.0, rad(true)),
            // Conic 0deg starts at 12 o'clock (-Y): red -> blue.
            fill(
                0.0,
                60.0,
                60.0,
                60.0,
                Gradient::Conic {
                    from_angle_deg: 0.0,
                    center: [0.5, 0.5],
                    space: ColorSpace::Srgb,
                    hue_arc: HueArc::Shorter,
                    repeating: false,
                    stops: vec![stop(0.0, 255, 0, 0), stop(0.5, 0, 0, 255), stop(1.0, 0, 0, 255)],
                },
            ),
            fill(60.0, 60.0, 100.0, 30.0, hue(HueArc::Shorter)),
            fill(60.0, 90.0, 100.0, 30.0, hue(HueArc::Longer)),
        ],
    );
    let res = gpu.render_display_list_offscreen(&dl, 1.0);
    assert!(res.is_ok(), "{res:?}");
    let Ok(f) = res else {
        return;
    };
    assert!(px(&f.rgba, 160, 40, 2)[2] > 200 && px(&f.rgba, 160, 40, 27)[0] > 200);
    // Repeating 90deg linear wraps red->green multiple times across 80px.
    let rep: Vec<bool> = (82..158)
        .map(|x| px(&f.rgba, 160, x, 15)[0] > px(&f.rgba, 160, x, 15)[1])
        .collect();
    assert!(rep.windows(2).filter(|w| w[0] != w[1]).count() >= 4, "expected repeat transitions");
    // Elliptical radial stays brighter than circular radial at (20, 45) vs (100, 45).
    assert!(px(&f.rgba, 160, 20, 45)[0] > px(&f.rgba, 160, 100, 45)[0] + 40);
    // Conic 0deg: 12 o'clock is red, 6 o'clock is blue.
    assert!(px(&f.rgba, 160, 31, 64)[0] > 180 && px(&f.rgba, 160, 30, 115)[2] > 180);
    // Oklch Shorter vs Longer hue arc yields different midpoint hue.
    assert_ne!(px(&f.rgba, 160, 110, 75), px(&f.rgba, 160, 110, 105));
}
