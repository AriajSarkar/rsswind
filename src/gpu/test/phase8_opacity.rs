//! Mini-pass GPU-vs-CPU parity test for CSS `filter`/`backdrop-filter: opacity(...)`.

#![cfg(feature = "gpu")]

use super::{GpuBackendPreference, GpuRenderer};
use crate::ir::{Color, CornerRadii, FilterOps, Rect};
use crate::paint::{DisplayList, DrawCommand, rasterize_display_list};

#[test]
fn gpu_backdrop_opacity_matches_cpu_alpha_scaling() {
    let _gpu_guard = super::tests_parity::gpu_test_lock();
    let Ok(mut gpu) = GpuRenderer::new_headless(GpuBackendPreference::default(), 64, 48, None)
    else {
        eprintln!("SKIP gpu_backdrop_opacity_matches_cpu_alpha_scaling");
        return;
    };
    let dl = DisplayList {
        width: 64,
        height: 48,
        commands: vec![
            DrawCommand::Clear(Color::TRANSPARENT),
            DrawCommand::FillRect {
                rect: Rect {
                    x: 8.0,
                    y: 8.0,
                    width: 48.0,
                    height: 32.0,
                },
                radii: CornerRadii::ZERO,
                color: Color::from_srgb_u8(200, 100, 50, 255),
                clip: None,
            },
            DrawCommand::BackdropBlur {
                rect: Rect {
                    x: 16.0,
                    y: 12.0,
                    width: 32.0,
                    height: 24.0,
                },
                radii: CornerRadii::ZERO,
                blur_radius: 0.0,
                filters: FilterOps {
                    opacity: 0.5,
                    ..FilterOps::default()
                },
                clip: None,
            },
        ],
    };
    let (gr, cr) = (gpu.render_display_list_offscreen(&dl, 1.0), rasterize_display_list(&dl));
    assert!(gr.is_ok() && cr.is_ok(), "gpu={gr:?} cpu={cr:?}");
    if let (Ok(gf), Ok(cf)) = (gr, cr) {
        let i = (24 * 64 + 32) * 4;
        let gp = [gf.rgba[i], gf.rgba[i + 1], gf.rgba[i + 2], gf.rgba[i + 3]];
        let cp = [cf.rgba[i], cf.rgba[i + 1], cf.rgba[i + 2], cf.rgba[i + 3]];
        assert!(gp[3] >= 120 && gp[3] <= 136, "gpu alpha={gp:?}");
        assert!(gp[3].abs_diff(cp[3]) <= 4, "gpu={gp:?} cpu={cp:?}");
        let oi = (10 * 64 + 10) * 4;
        assert!(gf.rgba[oi + 3] >= 250, "outer alpha changed: {}", gf.rgba[oi + 3]);
    }
}

#[test]
fn gpu_backdrop_opacity_respects_rounded_corners() {
    let _gpu_guard = super::tests_parity::gpu_test_lock();
    let Ok(mut gpu) = GpuRenderer::new_headless(GpuBackendPreference::default(), 64, 48, None)
    else {
        eprintln!("SKIP gpu_backdrop_opacity_respects_rounded_corners");
        return;
    };
    let dl = DisplayList {
        width: 64,
        height: 48,
        commands: vec![
            DrawCommand::Clear(Color::TRANSPARENT),
            DrawCommand::FillRect {
                rect: Rect {
                    x: 0.0,
                    y: 0.0,
                    width: 64.0,
                    height: 48.0,
                },
                radii: CornerRadii::ZERO,
                color: Color::from_srgb_u8(200, 100, 50, 255),
                clip: None,
            },
            DrawCommand::BackdropBlur {
                rect: Rect {
                    x: 16.0,
                    y: 8.0,
                    width: 32.0,
                    height: 32.0,
                },
                radii: CornerRadii::all(12.0),
                blur_radius: 0.0,
                filters: FilterOps {
                    opacity: 0.25,
                    ..FilterOps::default()
                },
                clip: None,
            },
        ],
    };
    let (gr, cr) = (gpu.render_display_list_offscreen(&dl, 1.0), rasterize_display_list(&dl));
    assert!(gr.is_ok() && cr.is_ok(), "gpu={gr:?} cpu={cr:?}");
    if let (Ok(gf), Ok(cf)) = (gr, cr) {
        let center = (24 * 64 + 32) * 4;
        let corner = (9 * 64 + 17) * 4;
        assert!(
            gf.rgba[center + 3].abs_diff(cf.rgba[center + 3]) <= 4,
            "center gpu={} cpu={}",
            gf.rgba[center + 3],
            cf.rgba[center + 3]
        );
        assert!(
            gf.rgba[center + 3] >= 56 && gf.rgba[center + 3] <= 72,
            "center alpha={}",
            gf.rgba[center + 3]
        );
        assert!(
            gf.rgba[corner + 3] >= 250,
            "rounded corner outside arc punched out: alpha={}",
            gf.rgba[corner + 3]
        );
    }
}
