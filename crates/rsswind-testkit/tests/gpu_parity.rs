#![deny(unsafe_code)]

use std::error::Error;

use rsswind::gpu::{GpuBackendPreference, GpuRenderer, RenderPath};
use rsswind::layout::LayoutRect;
use rsswind::paint::{PaintBox, RgbaColor, render_boxes};
use rsswind_testkit::{CompareCategory, compare_rgba};

#[test]
fn vello_cpu_matches_vello_gpu_when_adapter_available() -> Result<(), Box<dyn Error>> {
    let width = 160_u32;
    let height = 96_u32;
    let bg = RgbaColor::rgb(15, 23, 42);
    let boxes = [
        PaintBox::new(
            LayoutRect {
                x: 12.0,
                y: 12.0,
                width: 64.0,
                height: 48.0,
            },
            RgbaColor::rgb(59, 130, 246),
        )
        .with_radius(8.0),
        PaintBox::new(
            LayoutRect {
                x: 92.0,
                y: 20.0,
                width: 52.0,
                height: 52.0,
            },
            RgbaColor::new(16, 185, 129, 220),
        )
        .with_radius(12.0),
    ];

    let cpu_frame = render_boxes(width, height, bg, &boxes)?;
    let pref = GpuBackendPreference::default().allow_cpu_fallback(false);
    let mut gpu = match GpuRenderer::new_headless(pref, width, height, None) {
        Ok(renderer) => renderer,
        Err(err) => {
            println!("gpu_parity: SKIP (no Vulkan/Metal/DX12 adapter available: {err})");
            return Ok(());
        }
    };

    let path = gpu.render_path();
    assert!(matches!(path, RenderPath::GpuHardware | RenderPath::GpuSoftware));
    let gpu_frame = gpu.render_boxes_offscreen(bg, &boxes)?;
    let report = compare_rgba(
        &gpu_frame.rgba,
        &cpu_frame.rgba,
        width,
        height,
        CompareCategory::FlatGeometry,
    )?;
    println!(
        "gpu_parity: path={path:?} adapter='{}' ssim={:.6} diff_pct={:.4}%",
        gpu.adapter_info().name,
        report.ssim,
        report.diff_pct
    );
    assert!(
        report.ssim >= 0.995,
        "GPU/CPU SSIM too low: {:.6} (diff_pct={:.4}%)",
        report.ssim,
        report.diff_pct
    );
    Ok(())
}
