//! Unit tests for GPU power preference, env parsing, PCI sysfs detection, caching, and `HiDPI`.

use super::adapter::{
    AdapterCandidate, AdapterKind, default_preference_for_os, rank_candidates,
    rank_candidates_with_active,
};
use super::pci_power::is_pci_gpu_active_in;
use super::{GpuBackend, GpuBackendPreference, GpuPowerPreference};

fn candidate(
    name: &str,
    vendor: u32,
    device: u32,
    backend: GpuBackend,
    kind: AdapterKind,
) -> AdapterCandidate {
    AdapterCandidate {
        name: name.to_owned(),
        vendor,
        device,
        driver: String::new(),
        driver_info: String::new(),
        backend,
        kind,
    }
}

#[test]
fn power_preference_ranks_low_power_high_perf_and_auto() {
    let linux = default_preference_for_os("linux");
    assert_eq!(linux.power_preference, GpuPowerPreference::LowPower);

    let hybrid = vec![
        candidate("dGPU", 0x10de, 0x25e2, GpuBackend::Vulkan, AdapterKind::HardwareDiscrete),
        candidate("iGPU", 0x8086, 0x46a6, GpuBackend::Vulkan, AdapterKind::HardwareIntegrated),
        candidate("Software Vulkan", 0x10005, 0, GpuBackend::Vulkan, AdapterKind::SoftwareCpu),
        candidate("Discrete DX12", 0x1002, 0x73bf, GpuBackend::Dx12, AdapterKind::HardwareDiscrete),
    ];

    // Default LowPower picks integrated hardware GPU over discrete even if discrete appears first.
    assert_eq!(rank_candidates(&hybrid, linux), Some(1));
    // Desktop with only discrete + software still picks discrete under LowPower.
    let desktop = [&hybrid[0], &hybrid[2]].map(Clone::clone);
    assert_eq!(rank_candidates(&desktop, linux), Some(0));
    // HighPerformance picks discrete hardware GPU.
    let high = linux.with_power_preference(GpuPowerPreference::HighPerformance);
    assert_eq!(rank_candidates(&hybrid, high), Some(0));
    // Auto picks integrated when dGPU is not confirmed active, and discrete when active.
    let auto = linux.with_power_preference(GpuPowerPreference::Auto);
    assert_eq!(rank_candidates(&hybrid, auto), Some(1));
    assert_eq!(rank_candidates_with_active(&hybrid, auto, &[false, false, false, false]), Some(1));
    assert_eq!(rank_candidates_with_active(&hybrid, auto, &[true, false, false, false]), Some(0));
    // Backend order always takes priority over adapter kind.
    let windows = default_preference_for_os("windows");
    assert_eq!(rank_candidates(&hybrid[2..4], windows), Some(0));
}

#[test]
fn from_env_value_parses_all_overrides() {
    let default = GpuBackendPreference::default();
    assert_eq!(GpuBackendPreference::from_env_value(None), default);
    assert_eq!(GpuBackendPreference::from_env_value(Some("")), default);
    assert_eq!(GpuBackendPreference::from_env_value(Some("unknown")), default);
    for (raw, expected) in [
        ("integrated", GpuPowerPreference::LowPower),
        (" LOW ", GpuPowerPreference::LowPower),
        ("discrete", GpuPowerPreference::HighPerformance),
        ("HIGH", GpuPowerPreference::HighPerformance),
        ("auto", GpuPowerPreference::Auto),
    ] {
        assert_eq!(GpuBackendPreference::from_env_value(Some(raw)).power_preference, expected);
    }
    for raw in ["software", "cpu"] {
        let pref = GpuBackendPreference::from_env_value(Some(raw));
        assert_eq!(pref.primary, GpuBackend::CpuFallback);
        assert_eq!(pref.fallback, GpuBackend::CpuFallback);
        assert!(pref.allow_cpu_fallback);
        assert_eq!(pref.ordered_candidates(), vec![GpuBackend::CpuFallback]);
    }
}

#[test]
fn pci_sysfs_runtime_status_detects_active_and_suspended_without_waking() {
    let root = std::env::temp_dir().join(format!("rsswind_pci_power_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    for (slot, class, vendor, device, status) in [
        ("0000_00_02.0", "0x030000\n", "0x8086\n", "0x46a6\n", "active\n"),
        ("0000_01_00.0", "0x030000\n", "0x10de\n", "0x25e2\n", "suspended\n"),
        ("0000_02_00.0", "0x010802\n", "0x10de\n", "0x25e2\n", "active\n"),
    ] {
        let dir = root.join(slot).join("power");
        assert!(std::fs::create_dir_all(&dir).is_ok());
        let _ = std::fs::write(root.join(slot).join("class"), class);
        let _ = std::fs::write(root.join(slot).join("vendor"), vendor);
        let _ = std::fs::write(root.join(slot).join("device"), device);
        let _ = std::fs::write(dir.join("runtime_status"), status);
    }

    assert!(is_pci_gpu_active_in(&root, 0x8086, 0x46a6, "0000_00_02.0"));
    assert!(!is_pci_gpu_active_in(&root, 0x10de, 0x25e2, "0000_01_00.0"));
    // Non-display class sharing vendor/device must be ignored during fallback scan.
    assert!(!is_pci_gpu_active_in(&root, 0x10de, 0x25e2, ""));
    // Traversal slot falls back safely instead of escaping sysfs_root.
    assert!(!is_pci_gpu_active_in(&root, 0x10de, 0x25e2, "../0000_00_02.0"));
    assert!(!is_pci_gpu_active_in(&root.join("missing"), 0x8086, 0x46a6, ""));
    let _ = std::fs::remove_dir_all(&root);
}

#[cfg(feature = "gpu")]
#[test]
fn gpu_text_cache_reuses_entries_and_bounds_size() {
    use super::text_cache::{GpuTextCache, MAX_TEXT_CACHE_ENTRIES};
    use crate::ir::{Rect, TextOverflow, TextStyle, WhiteSpace};
    use parley::{FontContext, LayoutContext};

    let mut font_ctx = FontContext::new();
    let mut layout_ctx = LayoutContext::new();
    let mut cache = GpuTextCache::default();
    let style = TextStyle {
        font_size: 13.0,
        white_space: WhiteSpace::Nowrap,
        text_overflow: TextOverflow::Clip,
        ..TextStyle::default()
    };
    let bounds = Rect {
        x: 0.0,
        y: 0.0,
        width: 120.0,
        height: 24.0,
    };

    let _ = cache.get_or_shape(&mut font_ctx, &mut layout_ctx, "CPU 12%", &style, bounds, 1.0);
    let _ = cache.get_or_shape(&mut font_ctx, &mut layout_ctx, "CPU 12%", &style, bounds, 1.0);
    assert_eq!(cache.stats(), (1, 1, 1));

    // Nowrap without ellipsis ignores bounds.width so layout is reused across resizes.
    let wider = Rect {
        width: 240.0,
        ..bounds
    };
    let _ = cache.get_or_shape(&mut font_ctx, &mut layout_ctx, "CPU 12%", &style, wider, 1.0);
    assert_eq!(cache.stats(), (1, 2, 1));

    // Fractional and extreme scales produce distinct cached entries matching parley's scale.
    for scale in [0.75_f32, 1.25, 1.5, 2.0, 2.5] {
        let entry =
            cache.get_or_shape(&mut font_ctx, &mut layout_ctx, "CPU 12%", &style, bounds, scale);
        assert!(entry.is_some());
        if let Some(entry) = entry {
            assert!(
                (entry.eff_scale - scale).abs() < 1e-4,
                "scale {scale} got {}",
                entry.eff_scale
            );
        }
    }
    assert_eq!(cache.stats().0, 6);

    // Cache stays bounded under churn.
    for i in 0..(MAX_TEXT_CACHE_ENTRIES + 40) {
        let label = format!("row-{i}");
        let _ = cache.get_or_shape(&mut font_ctx, &mut layout_ctx, &label, &style, bounds, 1.0);
    }
    assert!(cache.stats().0 <= MAX_TEXT_CACHE_ENTRIES);
    cache.clear();
    assert_eq!(cache.stats().0, 0);
}

#[cfg(feature = "gpu")]
fn sample_dl(
    width: u32,
    height: u32,
    text_w: f32,
    primary: crate::paint::DrawCommand,
) -> crate::paint::DisplayList {
    use crate::ir::{Color, Rect, TextAaMode, TextStyle};
    use crate::paint::{DisplayList, DrawCommand};
    DisplayList {
        width,
        height,
        commands: vec![
            DrawCommand::Clear(Color::from_srgb_u8(10, 12, 16, 255)),
            primary,
            DrawCommand::TextRun {
                bounds: Rect {
                    x: 20.0,
                    y: 40.0,
                    width: text_w,
                    height: 16.0,
                },
                text: "DPI".to_owned(),
                style: TextStyle {
                    font_size: 12.0,
                    color: Color::WHITE,
                    ..TextStyle::default()
                },
                aa_mode: TextAaMode::GrayscaleStemDarkened,
                text_indent: 0.0,
                clip: None,
            },
        ],
    }
}

#[cfg(feature = "gpu")]
#[test]
fn gpu_display_list_hidpi_scale_consistency_and_image_cache_eviction() {
    use super::image_cache::MAX_IMAGE_CACHE_BYTES;
    use super::{GpuRenderer, RenderPath};
    use crate::ir::{Color, CornerRadii, ObjectFit, Rect, RgbaImage};
    use crate::paint::DrawCommand;
    use std::sync::Arc;

    assert_eq!(MAX_IMAGE_CACHE_BYTES, 16 * 1024 * 1024);
    let _gpu_guard = super::tests_parity::gpu_test_lock();
    let Ok(mut gpu) = GpuRenderer::new_headless(GpuBackendPreference::default(), 200, 160, None)
    else {
        eprintln!("SKIP gpu_display_list_hidpi_scale_consistency_and_image_cache_eviction");
        return;
    };
    let _ = matches!(gpu.render_path(), RenderPath::GpuHardware | RenderPath::GpuSoftware);

    let dl = sample_dl(
        200,
        160,
        48.0,
        DrawCommand::FillRect {
            rect: Rect {
                x: 20.0,
                y: 16.0,
                width: 24.0,
                height: 20.0,
            },
            radii: CornerRadii::ZERO,
            color: Color::from_srgb_u8(20, 200, 80, 255),
            clip: None,
        },
    );
    for scale in [0.75_f32, 1.0, 1.25, 1.5, 2.0, 2.5] {
        let frame = gpu.render_display_list_offscreen(&dl, scale);
        assert!(frame.is_ok(), "scale {scale} render failed: {frame:?}");
        if let Ok(frame) = frame {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let (cx, cy) = ((32.0 * scale) as usize, (26.0 * scale) as usize);
            let px = (cy * 200 + cx) * 4;
            assert!(frame.rgba[px + 1] > 180, "scale {scale} missing rect at ({cx},{cy})");
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let (ox, oy) = ((10.0 * scale) as usize, (8.0 * scale) as usize);
            let opx = (oy * 200 + ox) * 4;
            assert!(frame.rgba[opx + 1] < 40, "scale {scale} rect bled to ({ox},{oy})");
        }
    }

    let before = gpu.text_cache.stats();
    let mk_img = |r: u8, b: u8| {
        Arc::new(RgbaImage {
            width: 4,
            height: 4,
            rgba: [r, 0, b, 255].repeat(16),
        })
    };
    let img_cmd = |img: &Arc<RgbaImage>| {
        sample_dl(
            64,
            64,
            40.0,
            DrawCommand::Image {
                rect: Rect {
                    x: 4.0,
                    y: 4.0,
                    width: 16.0,
                    height: 16.0,
                },
                radii: CornerRadii::ZERO,
                image: Arc::clone(img),
                object_fit: ObjectFit::Contain,
                object_position: [0.5, 0.5],
                clip: None,
            },
        )
    };
    let (img_a, img_b) = (mk_img(255, 0), mk_img(0, 255));
    let _ = gpu.render_display_list_offscreen(&img_cmd(&img_a), 1.0);
    let _ = gpu.render_display_list_offscreen(&img_cmd(&img_a), 1.0);
    // First call at width=40 misses (different wrap width from 48 above); second hits.
    assert_eq!(gpu.text_cache.stats().1, before.1 + 1);
    assert_eq!(gpu.image_cache.stats(), (1, 64));
    drop(img_a);
    let _ = gpu.render_display_list_offscreen(&img_cmd(&img_b), 1.0);
    assert_eq!(gpu.text_cache.stats().1, before.1 + 2);
    assert_eq!(gpu.image_cache.stats(), (1, 64));
}
