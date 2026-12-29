//! Phase 5 GPU parity tests: nested transformed `BackdropBlur` / color-filter layers,
//! `mask-mode: luminance`, RT pool depth capping, and real 3× horizontal RGB subpixel text.

#![cfg(feature = "gpu")]

use super::{GpuBackendPreference, GpuRenderer};
use crate::ir::{
    BlendMode, Color, ColorSpace, CornerRadii, FilterOps, Gradient, GradientStop, HueArc, MaskMode,
    MaskSpec, Rect, TextAaMode, TextStyle, Transform2D,
};
use crate::paint::{DisplayList, DrawCommand, rasterize_display_list};

fn px(rgba: &[u8], w: usize, x: usize, y: usize) -> [u8; 4] {
    let i = (y * w + x) * 4;
    [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
}

#[test]
fn gpu_rt_pool_caps_depth_and_reuses_slots() {
    let _gpu_guard = super::tests_parity::gpu_test_lock();
    let Ok(gpu) = GpuRenderer::new_headless(GpuBackendPreference::default(), 32, 32, None) else {
        eprintln!("SKIP gpu_rt_pool_caps_depth_and_reuses_slots");
        return;
    };
    let mut pool = super::rt_pool::RenderTargetPool::new(32, 32, wgpu::TextureFormat::Rgba8Unorm);
    assert!(pool.ensure_slot(&gpu.device, 0, 1).is_some());
    assert!(pool.ensure_slot(&gpu.device, 2, 1).is_some());
    assert_eq!(pool.allocated_len(), 3);
    assert!(pool.ensure_slot(&gpu.device, 1, 2).is_some());
    assert_eq!(pool.allocated_len(), 3);
    assert!(pool.ensure_slot(&gpu.device, super::rt_pool::MAX_RT_POOL_DEPTH, 2).is_none());
}

#[test]
fn gpu_nested_transformed_backdrop_blur_and_color_filter_layer() {
    let _gpu_guard = super::tests_parity::gpu_test_lock();
    let Ok(mut gpu) = GpuRenderer::new_headless(GpuBackendPreference::default(), 120, 80, None)
    else {
        eprintln!("SKIP gpu_nested_transformed_backdrop_blur_and_color_filter_layer");
        return;
    };
    let outer = Rect {
        x: 0.0,
        y: 0.0,
        width: 100.0,
        height: 60.0,
    };
    let inner = Rect {
        x: 20.0,
        y: 12.0,
        width: 48.0,
        height: 36.0,
    };
    let fill = |x, width, r, b| DrawCommand::FillRect {
        rect: Rect {
            x,
            y: 0.0,
            width,
            height: 60.0,
        },
        radii: CornerRadii::ZERO,
        color: Color::from_srgb_u8(r, 0, b, 255),
        clip: None,
    };
    let dl = DisplayList {
        width: 120,
        height: 80,
        commands: vec![
            DrawCommand::Clear(Color::BLACK),
            DrawCommand::BeginLayer {
                opacity: 1.0,
                blur_radius: 0.0,
                filters: FilterOps {
                    grayscale: 1.0,
                    ..FilterOps::default()
                },
                blend_mode: BlendMode::Normal,
                mask: MaskSpec::None,
                mask_mode: MaskMode::Alpha,
                mask_rect: outer,
                mask_size: crate::ir::BgSize::Auto,
                mask_position: [0.5, 0.5],
                mask_repeat: crate::ir::BgRepeat::NoRepeat,
                mask_composite: crate::ir::MaskComposite::Add,
                drop_shadows: Vec::new(),
                clip_rect: None,
                clip_radii: None,
                transform: Transform2D {
                    translate_x: 16.0,
                    translate_y: 8.0,
                    ..Transform2D::IDENTITY
                },
            },
            fill(0.0, 44.0, 255, 0),
            fill(44.0, 44.0, 0, 255),
            DrawCommand::BackdropBlur {
                rect: inner,
                radii: CornerRadii::ZERO,
                blur_radius: 12.0,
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
    // Translated seam sits at x = 16 + 44 = 60, y = 8 + 30 = 38.
    let left_edge = px(&f.rgba, 120, 26, 38);
    let right_edge = px(&f.rgba, 120, 96, 38);
    let seam = px(&f.rgba, 120, 58, 38);
    let seam_r = px(&f.rgba, 120, 62, 38);
    // `vello_gpu`'s `FilterFunction::Blur` blurs in sRGB (`red [255,0,0]` + `blue [0,0,255]`
    // mixes below pure red/blue in linear-light grayscale); compare blurred seam against unblurred
    // row y=10 (still inside translated rect y=8..68, outside blur rect y=20..56).
    let unblurred_l = px(&f.rgba, 120, 58, 12);
    let unblurred_r = px(&f.rgba, 120, 62, 12);
    assert!(left_edge[0].abs_diff(left_edge[2]) <= 6, "left not gray: {left_edge:?}");
    assert!(right_edge[0].abs_diff(right_edge[2]) <= 6, "right not gray: {right_edge:?}");
    assert!(
        seam != unblurred_l && seam_r != unblurred_r,
        "seam unchanged vs unblurred row: blur=({seam:?},{seam_r:?}) raw=({unblurred_l:?},{unblurred_r:?})"
    );
    assert!(
        seam[0] > 40 && seam[0] < left_edge[0] && seam_r[0] > 40 && seam_r[0] < left_edge[0],
        "expected softened grayscale seam: left={left_edge:?} seam={seam:?} seam_r={seam_r:?} right={right_edge:?}"
    );
    assert!(px(&f.rgba, 120, 4, 4)[0] < 10, "origin should remain black");
}

#[test]
fn gpu_luminance_mask_matches_cpu_rec709() {
    let _gpu_guard = super::tests_parity::gpu_test_lock();
    let Ok(mut gpu) = GpuRenderer::new_headless(GpuBackendPreference::default(), 96, 64, None)
    else {
        eprintln!("SKIP gpu_luminance_mask_matches_cpu_rec709");
        return;
    };
    let rect = Rect {
        x: 16.0,
        y: 12.0,
        width: 64.0,
        height: 40.0,
    };
    // Left half opaque white (lum=1.0), right half opaque black (lum=0.0).
    let mask = MaskSpec::LinearGradient(Gradient::Linear {
        angle_deg: 90.0,
        space: ColorSpace::Srgb,
        hue_arc: HueArc::Shorter,
        repeating: false,
        stops: vec![
            GradientStop {
                position: 0.0,
                color: Color::WHITE,
            },
            GradientStop {
                position: 1.0,
                color: Color::BLACK,
            },
        ],
    });
    let dl = DisplayList {
        width: 96,
        height: 64,
        commands: vec![
            DrawCommand::Clear(Color::from_srgb_u8(0, 0, 0, 255)),
            DrawCommand::BeginLayer {
                opacity: 1.0,
                blur_radius: 0.0,
                filters: FilterOps::default(),
                blend_mode: BlendMode::Normal,
                mask,
                mask_mode: MaskMode::Luminance,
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
                color: Color::from_srgb_u8(255, 0, 0, 255),
                clip: None,
            },
            DrawCommand::EndLayer,
        ],
    };
    let (gr, cr) = (gpu.render_display_list_offscreen(&dl, 1.0), rasterize_display_list(&dl));
    assert!(gr.is_ok() && cr.is_ok(), "gpu={gr:?} cpu={cr:?}");
    if let (Ok(gf), Ok(cf)) = (gr, cr) {
        let gl = px(&gf.rgba, 96, 20, 32);
        let gr_px = px(&gf.rgba, 96, 76, 32);
        let cl = px(&cf.rgba, 96, 20, 32);
        let cr_px = px(&cf.rgba, 96, 76, 32);
        assert!(gl[0] > 200 && cl[0] > 200, "white luma keeps red: gpu={gl:?} cpu={cl:?}");
        assert!(
            gr_px[0] < 45 && cr_px[0] < 45,
            "black luma masks out: gpu={gr_px:?} cpu={cr_px:?}"
        );
    }
}

#[test]
fn gpu_lcd_subpixel_text_produces_rgb_fringe_channels() {
    let _gpu_guard = super::tests_parity::gpu_test_lock();
    let Ok(mut gpu) = GpuRenderer::new_headless(GpuBackendPreference::default(), 96, 40, None)
    else {
        eprintln!("SKIP gpu_lcd_subpixel_text_produces_rgb_fringe_channels");
        return;
    };
    let dl = DisplayList {
        width: 96,
        height: 40,
        commands: vec![
            DrawCommand::Clear(Color::WHITE),
            DrawCommand::TextRun {
                bounds: Rect {
                    x: 8.0,
                    y: 8.0,
                    width: 80.0,
                    height: 24.0,
                },
                text: "Hello!".to_owned(),
                style: TextStyle {
                    font_size: 16.0,
                    color: Color::BLACK,
                    ..TextStyle::default()
                },
                aa_mode: TextAaMode::LcdSubpixelOpaque,
                text_indent: 0.0,
                clip: None,
            },
        ],
    };
    let (gr, cr) = (gpu.render_display_list_offscreen(&dl, 1.0), rasterize_display_list(&dl));
    assert!(gr.is_ok() && cr.is_ok(), "gpu={gr:?} cpu={cr:?}");
    if let (Ok(gf), Ok(cf)) = (gr, cr) {
        let has_rgb_fringe =
            |rgba: &[u8]| rgba.as_chunks::<4>().0.iter().any(|p| p[0].abs_diff(p[2]) > 8);
        assert!(has_rgb_fringe(&gf.rgba), "expected real 3x RGB subpixel fringe on GPU");
        assert!(has_rgb_fringe(&cf.rgba), "expected real 3x RGB subpixel fringe on CPU");
    }
}
