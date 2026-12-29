//! Phase 9 hardcore GPU tests: tight-bbox scratch sizing, idle eviction, strict byte budgets,
//! `PipelineCache` cold-vs-warm persistence, `0x0`/`1x1`/`4096x4096` bounds, and multi-ICD runs.

#![cfg(feature = "gpu")]

use std::sync::Arc;
use std::time::Instant;

use super::image_cache::MAX_IMAGE_CACHE_BYTES;
use super::subpixel_cache::{MAX_SUBPIXEL_CACHE_BYTES, MAX_SUBPIXEL_ENTRY_BYTES, SubpixelCacheKey};
use super::text_cache::{GpuTextCache, MAX_TEXT_CACHE_BYTES, MAX_TEXT_CACHE_ENTRIES};
use super::{GpuBackendPreference, GpuRenderer};
use crate::ir::{Color, CornerRadii, FilterOps, ObjectFit, Rect, RgbaImage, TextAaMode, TextStyle};
use crate::paint::{DisplayList, DrawCommand};

fn tiny_blur_dl(w: u32, h: u32) -> DisplayList {
    DisplayList {
        width: w,
        height: h,
        commands: vec![
            DrawCommand::Clear(Color::from_srgb_u8(24, 28, 36, 255)),
            DrawCommand::FillRect {
                rect: Rect {
                    x: 40.0,
                    y: 20.0,
                    width: 240.0,
                    height: 80.0,
                },
                radii: CornerRadii::all(8.0),
                color: Color::from_srgb_u8(220, 80, 40, 255),
                clip: None,
            },
            DrawCommand::BackdropBlur {
                rect: Rect {
                    x: 80.0,
                    y: 30.0,
                    width: 120.0,
                    height: 40.0,
                },
                radii: CornerRadii::all(6.0),
                blur_radius: 4.0,
                filters: FilterOps {
                    opacity: 0.75,
                    ..FilterOps::default()
                },
                clip: None,
            },
        ],
    }
}

#[test]
fn phase9_tight_bbox_scratch_and_idle_eviction() {
    let _gpu_guard = super::tests_parity::gpu_test_lock();
    let Ok(mut gpu) = GpuRenderer::new_headless(GpuBackendPreference::default(), 1920, 1080, None)
    else {
        eprintln!("SKIP phase9_tight_bbox_scratch_and_idle_eviction");
        return;
    };
    let dl = tiny_blur_dl(1920, 1080);
    assert!(gpu.render_display_list_offscreen(&dl, 1.0).is_ok());
    let scratch_after_blur = gpu
        .backdrop
        .as_ref()
        .map_or(0, super::backdrop_scratch::BackdropScratch::scratch_bytes);
    let full_1080p_old = 1920usize * 1080 * 4 * 6;
    assert!(
        scratch_after_blur > 0 && scratch_after_blur < full_1080p_old / 2,
        "expected tight bbox scratch << old full-screen ({full_1080p_old}), got {scratch_after_blur}"
    );
    let blur_bytes = gpu
        .backdrop
        .as_ref()
        .and_then(|s| s.linear_blur.as_ref())
        .map_or(usize::MAX, super::blur_gpu::LinearBlurPass::scratch_bytes);
    assert!(blur_bytes < 2 * 1024 * 1024, "tiny blur allocated {blur_bytes} B");

    gpu.frame_gen = gpu.frame_gen.saturating_add(301);
    gpu.trim_idle();
    assert!(gpu.backdrop.as_ref().is_some_and(|s| s.linear_blur.is_none()));
    assert!(gpu.backdrop.as_ref().is_some_and(|s| s.color_filter.is_none()));
    assert!(gpu.backdrop.as_ref().is_some_and(|s| s.bd_replace.is_none()));
    gpu.reset_and_shrink();
    assert!(gpu.backdrop.is_none());
}

#[test]
fn phase9_cache_byte_budgets_reject_overshoot_and_bound_subpixel_text() {
    let _gpu_guard = super::tests_parity::gpu_test_lock();
    let Ok(mut gpu) = GpuRenderer::new_headless(GpuBackendPreference::default(), 512, 256, None)
    else {
        eprintln!("SKIP phase9_cache_byte_budgets_reject_overshoot_and_bound_subpixel_text");
        return;
    };
    let huge = Arc::new(RgbaImage {
        width: 2048,
        height: 2048 + 16,
        rgba: vec![255_u8; 2048 * (2048 + 16) * 4],
    });
    let dl_img = DisplayList {
        width: 64,
        height: 64,
        commands: vec![DrawCommand::Image {
            rect: Rect {
                x: 0.0,
                y: 0.0,
                width: 64.0,
                height: 64.0,
            },
            radii: CornerRadii::ZERO,
            image: huge,
            object_fit: ObjectFit::Contain,
            object_position: [0.5, 0.5],
            clip: None,
        }],
    };
    assert!(gpu.render_display_list_offscreen(&dl_img, 1.0).is_ok());
    assert!(
        gpu.image_cache.stats().1 <= MAX_IMAGE_CACHE_BYTES,
        "oversized image bypassed cache cap: {}",
        gpu.image_cache.stats().1
    );

    let dl_lcd = DisplayList {
        width: 512,
        height: 256,
        commands: vec![
            DrawCommand::Clear(Color::WHITE),
            DrawCommand::TextRun {
                bounds: Rect {
                    x: 8.0,
                    y: 8.0,
                    width: 480.0,
                    height: 120.0,
                },
                text: "LCD subpixel budget check".to_owned(),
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
    assert!(gpu.render_display_list_offscreen(&dl_lcd, 1.0).is_ok());
    let sp_bytes = gpu.backdrop.as_ref().map_or(0, |s| s.subpixel_cache.total_bytes());
    assert!(sp_bytes <= MAX_SUBPIXEL_ENTRY_BYTES);
    assert!(sp_bytes <= MAX_SUBPIXEL_CACHE_BYTES);
    let (s0, r0) = (
        TextStyle::default(),
        Rect {
            x: 0.0,
            y: 0.0,
            width: 32.0,
            height: 16.0,
        },
    );
    assert_ne!(
        SubpixelCacheKey::new("probe", &s0, r0, 1.0),
        SubpixelCacheKey::new("probe2", &s0, r0, 1.0)
    );

    let mut tc = GpuTextCache::default();
    let style = TextStyle::default();
    let b = Rect {
        x: 0.0,
        y: 0.0,
        width: 240.0,
        height: 40.0,
    };
    for i in 0..(MAX_TEXT_CACHE_ENTRIES + 120) {
        let s = format!("row-{i}-telemetry-0123456789abcdef");
        let _ = tc.get_or_shape(&mut gpu.font_ctx, &mut gpu.layout_ctx, &s, &style, b, 1.0);
    }
    assert!(tc.stats().0 <= MAX_TEXT_CACHE_ENTRIES);
    assert!(tc.total_bytes() <= MAX_TEXT_CACHE_BYTES);
}

#[test]
fn phase9_pipeline_cache_cold_warm_and_canvas_boundaries() {
    let _gpu_guard = super::tests_parity::gpu_test_lock();
    let dir = std::env::temp_dir().join(format!("rsswind-p9-cache-{}", std::process::id()));
    let path = dir.join("vulkan.bin");
    let _ = std::fs::remove_dir_all(&dir);
    let dl = tiny_blur_dl(64, 64);

    let t0 = Instant::now();
    let Ok(mut cold) =
        GpuRenderer::new_headless(GpuBackendPreference::default(), 64, 64, Some(path.clone()))
    else {
        eprintln!("SKIP phase9_pipeline_cache_cold_warm_and_canvas_boundaries");
        return;
    };
    assert!(cold.render_display_list_offscreen(&dl, 1.0).is_ok());
    assert!(cold.flush_pipeline_cache_if_dirty().is_ok());
    let cold_ms = t0.elapsed().as_secs_f64() * 1000.0;
    drop(cold);

    let t1 = Instant::now();
    let Ok(mut warm) =
        GpuRenderer::new_headless(GpuBackendPreference::default(), 64, 64, Some(path.clone()))
    else {
        let _ = std::fs::remove_dir_all(&dir);
        return;
    };
    assert!(warm.render_display_list_offscreen(&dl, 1.0).is_ok());
    let warm_ms = t1.elapsed().as_secs_f64() * 1000.0;
    eprintln!(
        "phase9 pipeline_cache adapter={} cold={cold_ms:.2}ms warm={warm_ms:.2}ms",
        warm.adapter_info().name
    );

    assert!(
        warm.render_display_list_offscreen(
            &DisplayList {
                width: 0,
                height: 0,
                commands: Vec::new(),
            },
            1.0
        )
        .is_err()
    );
    assert!(
        warm.render_display_list_offscreen(
            &DisplayList {
                width: 1,
                height: 1,
                commands: vec![DrawCommand::Clear(Color::from_srgb_u8(12, 34, 56, 255))],
            },
            1.0
        )
        .is_ok()
    );
    assert!(
        warm.render_display_list_offscreen(
            &DisplayList {
                width: 4096,
                height: 4096,
                commands: vec![DrawCommand::Clear(Color::from_srgb_u8(8, 16, 24, 255))],
            },
            1.0
        )
        .is_ok()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn phase9_subpixel_shifted_origin_preserves_backdrop() {
    let _gpu_guard = super::tests_parity::gpu_test_lock();
    let Ok(mut gpu) = GpuRenderer::new_headless(GpuBackendPreference::default(), 200, 100, None)
    else {
        eprintln!("SKIP phase9_subpixel_shifted_origin_preserves_backdrop");
        return;
    };
    let dl = DisplayList {
        width: 200,
        height: 100,
        commands: vec![
            DrawCommand::Clear(Color::from_srgb_u8(20, 40, 200, 255)),
            DrawCommand::TextRun {
                bounds: Rect {
                    x: 96.0,
                    y: 44.0,
                    width: 88.0,
                    height: 28.0,
                },
                text: "Hi".to_owned(),
                style: TextStyle {
                    font_size: 16.0,
                    color: Color::WHITE,
                    ..TextStyle::default()
                },
                aa_mode: TextAaMode::LcdSubpixelOpaque,
                text_indent: 0.0,
                clip: None,
            },
        ],
    };
    let res = gpu.render_display_list_offscreen(&dl, 1.0);
    assert!(res.is_ok(), "shifted subpixel render failed: {res:?}");
    let Ok(frame) = res else {
        return;
    };
    let i = (45 * 200 + 97) * 4;
    let p = [frame.rgba[i], frame.rgba[i + 1], frame.rgba[i + 2], frame.rgba[i + 3]];
    assert!(p[2] > 180 && p[0] < 60, "backdrop shifted wrong: {p:?}");
}
