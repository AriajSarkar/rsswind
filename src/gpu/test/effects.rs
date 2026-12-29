//! Live GPU tests for `DropShadow`, `MaskSpec`, `BackdropBlur`, ICD hints, and cache bounds.

use super::GpuPowerPreference;
use super::pci_power::{recommended_icd_hint_for_vendors, recommended_icd_hint_in};

#[test]
fn recommended_icd_hint_selects_igpu_glob_only_on_hybrid_nvidia_systems() {
    assert_eq!(
        recommended_icd_hint_for_vendors(GpuPowerPreference::LowPower, &[0x8086, 0x10de]),
        Some("*intel*")
    );
    assert_eq!(
        recommended_icd_hint_for_vendors(GpuPowerPreference::LowPower, &[0x1002, 0x10de]),
        Some("*radeon*")
    );
    assert_eq!(
        recommended_icd_hint_for_vendors(GpuPowerPreference::LowPower, &[0x106b, 0x10de]),
        Some("*asahi*")
    );
    assert_eq!(recommended_icd_hint_for_vendors(GpuPowerPreference::LowPower, &[0x10de]), None);
    assert_eq!(recommended_icd_hint_for_vendors(GpuPowerPreference::LowPower, &[0x8086]), None);
    assert_eq!(
        recommended_icd_hint_for_vendors(GpuPowerPreference::HighPerformance, &[0x8086, 0x10de]),
        None
    );

    let write_pci = |tag: &str, entries: &[(&str, &str, &str)]| {
        let root = std::env::temp_dir().join(format!("rsswind_icd_{tag}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for &(slot, vendor, status) in entries {
            let dir = root.join(slot).join("power");
            assert!(std::fs::create_dir_all(&dir).is_ok());
            let _ = std::fs::write(root.join(slot).join("class"), "0x030000\n");
            let _ = std::fs::write(root.join(slot).join("vendor"), vendor);
            let _ = std::fs::write(dir.join("runtime_status"), status);
        }
        root
    };
    let root = write_pci(
        "hint",
        &[("0000_00_02.0", "0x8086\n", "active\n"), ("0000_01_00.0", "0x10de\n", "suspended\n")],
    );
    assert_eq!(recommended_icd_hint_in(&root, GpuPowerPreference::LowPower), Some("*intel*"));
    assert_eq!(recommended_icd_hint_in(&root, GpuPowerPreference::Auto), Some("*intel*"));
    let _ =
        std::fs::write(root.join("0000_01_00.0").join("power").join("runtime_status"), "active\n");
    assert_eq!(recommended_icd_hint_in(&root, GpuPowerPreference::Auto), None);
    let _ = std::fs::remove_dir_all(&root);

    // AMD APU (active) + NVIDIA dGPU (suspended) in Auto mode must keep `*radeon*`.
    let amd = write_pci(
        "amd",
        &[("0000_04_00.0", "0x1002\n", "active\n"), ("0000_01_00.0", "0x10de\n", "suspended\n")],
    );
    assert_eq!(recommended_icd_hint_in(&amd, GpuPowerPreference::Auto), Some("*radeon*"));
    let _ =
        std::fs::write(amd.join("0000_01_00.0").join("power").join("runtime_status"), "active\n");
    assert_eq!(recommended_icd_hint_in(&amd, GpuPowerPreference::Auto), None);
    let _ = std::fs::remove_dir_all(&amd);
}

#[cfg(feature = "gpu")]
fn px_at(rgba: &[u8], w: usize, x: usize, y: usize) -> [u8; 4] {
    let i = (y * w + x) * 4;
    [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
}

#[cfg(feature = "gpu")]
fn layer_fill_dl(
    clear: crate::ir::Color,
    rect: crate::ir::Rect,
    fill: crate::ir::Color,
    mask: crate::ir::MaskSpec,
    drop_shadows: Vec<crate::ir::DropShadow>,
) -> crate::paint::DisplayList {
    use crate::ir::{CornerRadii, Transform2D};
    use crate::paint::{DisplayList, DrawCommand};
    DisplayList {
        width: 96,
        height: 96,
        commands: vec![
            DrawCommand::Clear(clear),
            DrawCommand::BeginLayer {
                opacity: 1.0,
                blur_radius: 0.0,
                filters: crate::ir::FilterOps::default(),
                blend_mode: crate::ir::BlendMode::Normal,
                mask,
                mask_mode: crate::ir::MaskMode::Alpha,
                mask_rect: rect,
                mask_size: crate::ir::BgSize::Auto,
                mask_position: [0.5, 0.5],
                mask_repeat: crate::ir::BgRepeat::NoRepeat,
                mask_composite: crate::ir::MaskComposite::Add,
                drop_shadows,
                clip_rect: None,
                clip_radii: None,
                transform: Transform2D::IDENTITY,
            },
            DrawCommand::FillRect {
                rect,
                radii: CornerRadii::ZERO,
                color: fill,
                clip: None,
            },
            DrawCommand::EndLayer,
        ],
    }
}

#[cfg(feature = "gpu")]
#[test]
fn gpu_layer_drop_shadow_and_mask_spec_produce_expected_pixels() {
    use super::{GpuBackendPreference, GpuRenderer};
    use crate::ir::{Color, ColorSpace, DropShadow, Gradient, GradientStop, MaskSpec, Rect};
    let _gpu_guard = super::tests_parity::gpu_test_lock();
    let Ok(mut gpu) = GpuRenderer::new_headless(GpuBackendPreference::default(), 96, 96, None)
    else {
        eprintln!("SKIP gpu_layer_drop_shadow_and_mask_spec_produce_expected_pixels");
        return;
    };

    // Drop shadow offset (+12, +10) darkens below-right while opposite corner stays clear.
    let shadow_rect = Rect {
        x: 20.0,
        y: 20.0,
        width: 32.0,
        height: 32.0,
    };
    let shadow_dl = layer_fill_dl(
        Color::from_srgb_u8(240, 240, 240, 255),
        shadow_rect,
        Color::from_srgb_u8(20, 120, 240, 255),
        MaskSpec::None,
        vec![DropShadow {
            offset_x: 12.0,
            offset_y: 10.0,
            blur: 4.0,
            color: Color::from_srgb_u8(0, 0, 0, 220),
        }],
    );
    let res = gpu.render_display_list_offscreen(&shadow_dl, 1.0);
    assert!(res.is_ok(), "drop shadow GPU render failed: {res:?}");
    if let Ok(frame) = res {
        let shadow_px = px_at(&frame.rgba, 96, 56, 56);
        let clear_px = px_at(&frame.rgba, 96, 8, 8);
        assert!(shadow_px[0] < 180, "expected darkened drop shadow pixel, got {shadow_px:?}");
        assert!(clear_px[0] > 220, "expected untouched clear pixel, got {clear_px:?}");
    }

    // Linear gradient mask (opaque left -> transparent right) fades out right side cleanly.
    let mask_rect = Rect {
        x: 16.0,
        y: 16.0,
        width: 64.0,
        height: 64.0,
    };
    let mask_grad = Gradient::Linear {
        angle_deg: 90.0,
        space: ColorSpace::Srgb,
        hue_arc: crate::ir::HueArc::Shorter,
        repeating: false,
        stops: vec![
            GradientStop {
                position: 0.0,
                color: Color::from_srgb_u8(255, 255, 255, 255),
            },
            GradientStop {
                position: 1.0,
                color: Color::from_srgb_u8(255, 255, 255, 0),
            },
        ],
    };
    let mask_dl = layer_fill_dl(
        Color::from_srgb_u8(0, 0, 0, 255),
        mask_rect,
        Color::from_srgb_u8(240, 40, 40, 255),
        MaskSpec::LinearGradient(mask_grad),
        Vec::new(),
    );
    let mask_res = gpu.render_display_list_offscreen(&mask_dl, 1.0);
    assert!(mask_res.is_ok(), "mask GPU render failed: {mask_res:?}");
    if let Ok(frame) = mask_res {
        let left = px_at(&frame.rgba, 96, 20, 48);
        let right = px_at(&frame.rgba, 96, 76, 48);
        assert!(left[0] > 180, "masked left edge should stay red, got {left:?}");
        assert!(right[0] < 60, "masked right edge should fade to black, got {right:?}");
    }
}

#[cfg(feature = "gpu")]
#[test]
fn gpu_backdrop_blur_blends_red_blue_seam_and_keeps_outer_crisp() {
    use super::{GpuBackendPreference, GpuRenderer};
    use crate::ir::{Color, CornerRadii, Rect};
    use crate::paint::{DisplayList, DrawCommand};
    let _gpu_guard = super::tests_parity::gpu_test_lock();
    let Ok(mut gpu) = GpuRenderer::new_headless(GpuBackendPreference::default(), 96, 64, None)
    else {
        eprintln!("SKIP gpu_backdrop_blur_blends_red_blue_seam_and_keeps_outer_crisp");
        return;
    };
    let dl = DisplayList {
        width: 96,
        height: 64,
        commands: vec![
            DrawCommand::Clear(Color::from_srgb_u8(0, 0, 0, 255)),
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
                color: Color::from_srgb_u8(0, 0, 255, 255),
                clip: None,
            },
            DrawCommand::BackdropBlur {
                rect: Rect {
                    x: 24.0,
                    y: 16.0,
                    width: 48.0,
                    height: 32.0,
                },
                radii: CornerRadii::ZERO,
                blur_radius: 16.0,
                filters: crate::ir::FilterOps::default(),
                clip: None,
            },
        ],
    };
    let res = gpu.render_display_list_offscreen(&dl, 1.0);
    assert!(res.is_ok(), "backdrop blur GPU render failed: {res:?}");
    if let Ok(frame) = res {
        let seam = px_at(&frame.rgba, 96, 46, 32);
        let outer_red = px_at(&frame.rgba, 96, 12, 32);
        let outer_blue = px_at(&frame.rgba, 96, 84, 32);
        assert!(seam[0] > 60 && seam[2] > 60, "expected blurred seam mix, got {seam:?}");
        assert!(outer_red[0] > 230 && outer_red[2] < 15, "outer left red bled: {outer_red:?}");
        assert!(outer_blue[2] > 230 && outer_blue[0] < 15, "outer right blue bled: {outer_blue:?}");
    }
}

#[cfg(feature = "gpu")]
#[test]
fn gpu_caches_stay_bounded_across_1000_dynamic_telemetry_frames() {
    use super::image_cache::MAX_IMAGE_CACHE_BYTES;
    use super::text_cache::MAX_TEXT_CACHE_ENTRIES;
    use super::{GpuBackendPreference, GpuRenderer};
    use crate::ir::{Color, Rect, TextAaMode, TextStyle, WhiteSpace};
    use crate::paint::{DisplayList, DrawCommand};
    let _gpu_guard = super::tests_parity::gpu_test_lock();
    let Ok(mut gpu) = GpuRenderer::new_headless(GpuBackendPreference::default(), 160, 48, None)
    else {
        eprintln!("SKIP gpu_caches_stay_bounded_across_1000_dynamic_telemetry_frames");
        return;
    };
    let style = TextStyle {
        font_size: 12.0,
        color: Color::WHITE,
        white_space: WhiteSpace::Nowrap,
        ..TextStyle::default()
    };
    for tick in 0..1000_u32 {
        let dl = DisplayList {
            width: 160,
            height: 48,
            commands: vec![
                DrawCommand::Clear(Color::from_srgb_u8(12, 14, 18, 255)),
                DrawCommand::TextRun {
                    bounds: Rect {
                        x: 4.0,
                        y: 4.0,
                        width: 150.0,
                        height: 20.0,
                    },
                    text: format!(
                        "CPU {}.{}%  RAM {}.{} MB",
                        tick / 10,
                        tick % 10,
                        100 + tick % 90,
                        tick % 10
                    ),
                    style: style.clone(),
                    aa_mode: TextAaMode::GrayscaleStemDarkened,
                    text_indent: 0.0,
                    clip: None,
                },
            ],
        };
        assert!(gpu.render_display_list_offscreen(&dl, 1.0).is_ok());
    }
    assert!(gpu.text_cache.stats().0 <= MAX_TEXT_CACHE_ENTRIES);
    assert!(gpu.image_cache.stats().1 <= MAX_IMAGE_CACHE_BYTES);
}
