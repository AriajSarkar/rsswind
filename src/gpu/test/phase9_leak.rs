//! Phase 9 GPU 1,000-frame steady-state `Pss + SwapPss` drift test.

#![cfg(feature = "gpu")]

use super::{GpuBackendPreference, GpuRenderer};
use crate::ir::{Color, CornerRadii, FilterOps, Rect};
use crate::paint::{DisplayList, DrawCommand};

#[test]
fn phase9_gpu_1000_frame_pss_drift_bounded() {
    let _g = super::tests_parity::gpu_test_lock();
    let Ok(mut gpu) = GpuRenderer::new_headless(GpuBackendPreference::default(), 256, 160, None)
    else {
        return;
    };
    let read_pss_kib = || -> Option<u64> {
        let s = std::fs::read_to_string("/proc/self/smaps_rollup").ok()?;
        let mut total = 0_u64;
        for line in s.lines() {
            if (line.starts_with("Pss:") || line.starts_with("SwapPss:"))
                && let Some(v) = line.split_whitespace().nth(1).and_then(|n| n.parse::<u64>().ok())
            {
                total = total.saturating_add(v);
            }
        }
        Some(total)
    };
    let frame_dl = |i: u32| DisplayList {
        width: 256,
        height: 160,
        commands: vec![
            DrawCommand::Clear(Color::from_srgb_u8(18, 20, 24, 255)),
            DrawCommand::FillRect {
                rect: Rect {
                    x: 8.0,
                    y: 8.0,
                    width: 240.0,
                    height: 32.0,
                },
                radii: CornerRadii::all(6.0),
                color: Color::from_srgb_u8(u8::try_from(i % 200).unwrap_or(0), 120, 200, 255),
                clip: None,
            },
            DrawCommand::BackdropBlur {
                rect: Rect {
                    x: 24.0,
                    y: 12.0,
                    width: 96.0,
                    height: 24.0,
                },
                radii: CornerRadii::all(4.0),
                blur_radius: 4.0,
                filters: FilterOps::default(),
                clip: None,
            },
        ],
    };
    for i in 0..50_u32 {
        assert!(gpu.render_display_list_offscreen(&frame_dl(i), 1.0).is_ok());
    }
    let Some(base_kib) = read_pss_kib() else {
        return;
    };
    for i in 50..1050_u32 {
        assert!(gpu.render_display_list_offscreen(&frame_dl(i), 1.0).is_ok());
    }
    let end_kib = read_pss_kib().unwrap_or(base_kib);
    let drift_mib = end_kib.saturating_sub(base_kib) / 1024;
    eprintln!(
        "phase9 gpu 1000-frame PSS: base={base_kib}KiB end={end_kib}KiB drift={drift_mib}MiB"
    );
    assert!(drift_mib <= 16, "GPU 1000-frame PSS drift exceeded 16 MiB: {drift_mib} MiB");
}
