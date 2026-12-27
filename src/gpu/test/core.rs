//! Unit tests for backend preference ordering, adapter ranking, pipeline cache, and GPU parity.

use super::adapter::{
    AdapterCandidate, AdapterKind, classify_adapter, default_preference_for_os, rank_candidates,
};
use super::*;

#[test]
fn ordered_candidates_deduplicates() {
    let pref = GpuBackendPreference::default()
        .with_primary(GpuBackend::Vulkan)
        .with_fallback(GpuBackend::Vulkan)
        .allow_cpu_fallback(true);
    assert_eq!(pref.ordered_candidates(), vec![GpuBackend::Vulkan, GpuBackend::CpuFallback]);
}

#[test]
fn adapter_preference_ordering_by_os() {
    let linux = default_preference_for_os("linux");
    assert_eq!(linux.primary, GpuBackend::Vulkan);
    assert_eq!(linux.fallback, GpuBackend::CpuFallback);

    let windows = default_preference_for_os("windows");
    assert_eq!(windows.primary, GpuBackend::Vulkan);
    assert_eq!(windows.fallback, GpuBackend::Dx12);

    let macos = default_preference_for_os("macos");
    assert_eq!(macos.primary, GpuBackend::Metal);
    assert_eq!(macos.fallback, GpuBackend::CpuFallback);

    let candidates = vec![
        AdapterCandidate {
            name: "llvmpipe".to_owned(),
            vendor: 0x10005,
            device: 0,
            driver: "lavapipe".to_owned(),
            driver_info: "Mesa".to_owned(),
            backend: GpuBackend::Vulkan,
            kind: classify_adapter("llvmpipe", "lavapipe", "Mesa", true, false, false),
        },
        AdapterCandidate {
            name: "DX12 Discrete".to_owned(),
            vendor: 0x1002,
            device: 0x73bf,
            driver: "amd".to_owned(),
            driver_info: "24.1".to_owned(),
            backend: GpuBackend::Dx12,
            kind: AdapterKind::HardwareDiscrete,
        },
        AdapterCandidate {
            name: "Vulkan Integrated".to_owned(),
            vendor: 0x8086,
            device: 0x46a6,
            driver: "radv".to_owned(),
            driver_info: "24.1".to_owned(),
            backend: GpuBackend::Vulkan,
            kind: AdapterKind::HardwareIntegrated,
        },
    ];

    assert_eq!(candidates[0].kind, AdapterKind::SoftwareCpu);
    // Backend order takes priority: Vulkan software beats DX12 hardware when Vulkan is primary.
    assert_eq!(rank_candidates(&candidates, windows), Some(2));
    assert_eq!(rank_candidates(&candidates[..2], windows), Some(0));
    assert_eq!(rank_candidates(&candidates[..1], linux), Some(0));
}

#[cfg(feature = "gpu")]
#[test]
fn readback_layout_rejects_overflow_and_replace_file_overwrites() {
    use super::pipeline_cache::replace_file;
    use super::readback::checked_readback_layout;

    assert!(checked_readback_layout(u32::MAX, 1).is_err());
    assert!(checked_readback_layout(0x4000_0001, 1).is_err());
    let ok = checked_readback_layout(10, 4);
    assert!(ok.is_ok());
    if let Ok((row_bytes, bpr, buf_size)) = ok {
        assert_eq!(row_bytes, 40);
        assert_eq!(bpr, wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        assert_eq!(buf_size, u64::from(bpr) * 4);
    }

    let dir = std::env::temp_dir().join(format!("rsswind_replace_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let tmp = dir.join("cache.bin.tmp");
    let dst = dir.join("cache.bin");
    let _ = std::fs::write(&dst, b"old");
    let _ = std::fs::write(&tmp, b"new");
    let res = replace_file(&tmp, &dst);
    let contents = std::fs::read(&dst).ok();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(res.is_ok());
    assert_eq!(contents.as_deref(), Some(b"new".as_slice()));
}

#[cfg(feature = "gpu")]
#[test]
fn supported_wgpu_backends_preserves_cpu_fallback() {
    let supported = supported_wgpu_backends(GpuBackendPreference::default());
    assert!(supported.contains(&GpuBackend::CpuFallback));
}

#[cfg(feature = "gpu")]
#[test]
fn pipeline_cache_rejects_corrupt_header_and_fingerprint_mismatch() {
    let fp = CacheFingerprint {
        vendor: 0x8086,
        device: 0x46a6,
        driver: "mesa".to_owned(),
        driver_info: "24.3".to_owned(),
    };
    let blob = encode_cache_blob(&fp, b"sample-vk-pipeline-bytes");
    assert!(blob.is_ok());
    let Ok(blob) = blob else {
        return;
    };
    assert_eq!(
        decode_cache_blob(&blob, &fp).ok().as_deref(),
        Some(b"sample-vk-pipeline-bytes".as_slice())
    );

    let mut corrupt = blob.clone();
    corrupt[0] = b'X';
    assert!(decode_cache_blob(&corrupt, &fp).is_err());

    let mut bitflip = blob.clone();
    if let Some(last) = bitflip.last_mut() {
        *last ^= 0xFF;
    }
    assert!(decode_cache_blob(&bitflip, &fp).is_err());

    let other_driver = CacheFingerprint {
        driver_info: "25.0".to_owned(),
        ..fp
    };
    assert!(decode_cache_blob(&blob, &other_driver).is_err());
    assert!(decode_cache_blob(&[0_u8; 8], &other_driver).is_err());
}

#[cfg(feature = "gpu")]
#[test]
fn headless_vello_gpu_or_cpu_smoke() {
    use crate::layout::LayoutRect;
    use crate::paint::{PaintBox, RgbaColor};

    let boxes = [PaintBox::new(
        LayoutRect {
            x: 8.0,
            y: 8.0,
            width: 32.0,
            height: 32.0,
        },
        RgbaColor::rgb(59, 130, 246),
    )
    .with_radius(6.0)];
    let bg = RgbaColor::rgb(15, 23, 42);
    let _gpu_guard = super::tests_parity::gpu_test_lock();
    match GpuRenderer::new_headless(GpuBackendPreference::default(), 48, 48, None) {
        Ok(mut renderer) => {
            let result = renderer.render_boxes_offscreen(bg, &boxes);
            assert!(result.is_ok(), "vello_gpu offscreen render failed: {result:?}");
            if let Ok(frame) = result {
                assert_eq!(frame.rgba.len(), 48 * 48 * 4);
                let center = (24 * 48 + 24) * 4;
                assert_eq!(&frame.rgba[center..center + 4], &[59, 130, 246, 255]);
            }
        }
        Err(err) => {
            eprintln!("SKIP headless_vello_gpu_or_cpu_smoke: no Vulkan/Metal adapter ({err})");
            let fallback =
                render_scene_gpu_or_cpu(48, 48, bg, &boxes, GpuBackendPreference::default());
            assert!(fallback.is_ok());
            if let Ok(output) = fallback {
                assert_eq!(output.path, RenderPath::CpuFallback);
            }
        }
    }
}

#[cfg(feature = "gpu")]
fn sample_gpu_display_list() -> crate::paint::DisplayList {
    use crate::ir::{
        BorderSide, Borders, Color, CornerRadii, LineStyle, MaskSpec, ObjectFit, Rect, RgbaImage,
        TextAaMode, TextStyle, Transform2D,
    };
    use crate::paint::{DisplayList, DrawCommand};
    use std::sync::Arc;

    let icon = Arc::new(RgbaImage {
        width: 2,
        height: 2,
        rgba: [0, 255, 0, 255].repeat(4),
    });
    let red = Color::from_srgb_u8(220, 40, 40, 255);
    let box_rect = Rect {
        x: 8.0,
        y: 8.0,
        width: 20.0,
        height: 20.0,
    };
    DisplayList {
        width: 96,
        height: 64,
        commands: vec![
            DrawCommand::Clear(Color::from_srgb_u8(16, 20, 28, 255)),
            DrawCommand::BeginLayer {
                opacity: 1.0,
                blur_radius: 0.0,
                filters: crate::ir::FilterOps::default(),
                blend_mode: crate::ir::BlendMode::Normal,
                mask: MaskSpec::None,
                mask_mode: crate::ir::MaskMode::Alpha,
                mask_rect: box_rect,
                mask_size: crate::ir::BgSize::Auto,
                mask_position: [0.5, 0.5],
                mask_repeat: crate::ir::BgRepeat::NoRepeat,
                mask_composite: crate::ir::MaskComposite::Add,
                drop_shadows: Vec::new(),
                clip_rect: None,
                clip_radii: None,
                transform: Transform2D {
                    translate_x: 32.0,
                    ..Transform2D::IDENTITY
                },
            },
            DrawCommand::FillRect {
                rect: box_rect,
                radii: CornerRadii::all(4.0),
                color: red,
                clip: None,
            },
            DrawCommand::EndLayer,
            DrawCommand::Border {
                rect: Rect {
                    x: 4.0,
                    y: 4.0,
                    width: 88.0,
                    height: 56.0,
                },
                radii: CornerRadii::ZERO,
                borders: Borders {
                    top: BorderSide {
                        width: 1.0,
                        color: Color::WHITE,
                        style: LineStyle::Solid,
                    },
                    ..Borders::default()
                },
                clip: None,
            },
            DrawCommand::Image {
                rect: Rect {
                    x: 8.0,
                    y: 36.0,
                    width: 16.0,
                    height: 16.0,
                },
                radii: CornerRadii::ZERO,
                image: icon,
                object_fit: ObjectFit::Contain,
                object_position: [0.5, 0.5],
                clip: None,
            },
            DrawCommand::TextRun {
                bounds: Rect {
                    x: 32.0,
                    y: 36.0,
                    width: 56.0,
                    height: 20.0,
                },
                text: "GPU".to_owned(),
                style: TextStyle {
                    font_size: 13.0,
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
fn gpu_render_display_list_supports_rect_border_text_image_and_transform() {
    let _gpu_guard = super::tests_parity::gpu_test_lock();
    let Ok(mut gpu) = GpuRenderer::new_headless(GpuBackendPreference::default(), 96, 64, None)
    else {
        eprintln!("SKIP gpu_render_display_list_supports_rect_border_text_image_and_transform");
        return;
    };
    let dl = sample_gpu_display_list();
    let res = gpu.render_display_list_offscreen(&dl, 1.0);
    assert!(res.is_ok(), "display list GPU render failed: {res:?}");
    if let Ok(frame) = res {
        let (moved, orig, icon_px) = ((18 * 96 + 50) * 4, (18 * 96 + 18) * 4, (44 * 96 + 16) * 4);
        assert!(frame.rgba[moved] > 200, "got {:?}", &frame.rgba[moved..moved + 4]);
        assert!(frame.rgba[orig] < 40, "got {:?}", &frame.rgba[orig..orig + 4]);
        assert!(frame.rgba[icon_px + 1] > 200, "got {:?}", &frame.rgba[icon_px..icon_px + 4]);
    }
}
