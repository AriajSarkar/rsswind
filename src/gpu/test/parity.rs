//! Multi-frame GPU-vs-CPU parity tests for `ObjectFit::Contain`, `Scene::reset()`, and eviction.

#[cfg(feature = "gpu")]
pub(super) fn gpu_test_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[cfg(feature = "gpu")]
fn px_at(rgba: &[u8], w: usize, x: usize, y: usize) -> [u8; 4] {
    let i = (y * w + x) * 4;
    [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
}

#[cfg(feature = "gpu")]
#[test]
fn gpu_multi_frame_contain_no_pad_smear_and_eviction_stays_clean() {
    use super::{GpuBackendPreference, GpuRenderer};
    use crate::ir::{Color, CornerRadii, ObjectFit, Rect, RgbaImage, TextAaMode, TextStyle};
    use crate::paint::{DisplayList, DrawCommand, rasterize_display_list};
    use std::sync::Arc;

    let _gpu_guard = gpu_test_lock();
    let Ok(mut gpu) = GpuRenderer::new_headless(GpuBackendPreference::default(), 160, 64, None)
    else {
        eprintln!("SKIP gpu_multi_frame_contain_no_pad_smear_and_eviction_stays_clean");
        return;
    };
    let make_edge_icon = |rgb: [u8; 3]| {
        Arc::new(RgbaImage {
            width: 4,
            height: 4,
            rgba: [rgb[0], rgb[1], rgb[2], 255].repeat(16),
        })
    };
    let build_dl = |icon: &Arc<RgbaImage>, extra: Option<&Arc<RgbaImage>>, bg: Color| {
        let mut commands = vec![
            DrawCommand::Clear(bg),
            DrawCommand::Image {
                rect: Rect {
                    x: 10.0,
                    y: 8.0,
                    width: 120.0,
                    height: 20.0,
                },
                radii: CornerRadii::ZERO,
                image: Arc::clone(icon),
                object_fit: ObjectFit::Contain,
                object_position: [0.5, 0.5],
                clip: None,
            },
            DrawCommand::TextRun {
                bounds: Rect {
                    x: 10.0,
                    y: 36.0,
                    width: 120.0,
                    height: 20.0,
                },
                text: "Row".to_owned(),
                style: TextStyle {
                    font_size: 12.0,
                    color: Color::WHITE,
                    ..TextStyle::default()
                },
                aa_mode: TextAaMode::GrayscaleStemDarkened,
                text_indent: 0.0,
                clip: None,
            },
        ];
        if let Some(ex) = extra {
            commands.push(DrawCommand::Image {
                rect: Rect {
                    x: 136.0,
                    y: 8.0,
                    width: 16.0,
                    height: 16.0,
                },
                radii: CornerRadii::ZERO,
                image: Arc::clone(ex),
                object_fit: ObjectFit::Contain,
                object_position: [0.5, 0.5],
                clip: None,
            });
        }
        DisplayList {
            width: 160,
            height: 64,
            commands,
        }
    };
    let blue = make_edge_icon([35, 169, 242]);
    let green = make_edge_icon([30, 210, 90]);
    let dark = Color::from_srgb_u8(20, 22, 26, 255);
    // Frame 1 (collapsed), Frame 2 (expanded with 2nd icon), Frame 3 (drop 2nd icon),
    // Frame 4 (hover clear + Scene::reset() after eviction).
    let f1 = gpu.render_display_list_offscreen(&build_dl(&blue, None, dark), 1.0);
    let _ = gpu.render_display_list_offscreen(&build_dl(&blue, Some(&green), dark), 1.0);
    drop(green);
    let _ = gpu.render_display_list_offscreen(&build_dl(&blue, None, dark), 1.0);
    let dl4 = build_dl(&blue, None, Color::from_srgb_u8(28, 32, 40, 255));
    let f4 = gpu.render_display_list_offscreen(&dl4, 1.0);
    let cpu4 = rasterize_display_list(&dl4);
    assert!(f1.is_ok() && f4.is_ok() && cpu4.is_ok());
    if let (Ok(gf), Ok(cf)) = (f4, cpu4) {
        // Center (70, 18) is icon blue; margins (20, 18) and (120, 18) stay clear (no pad smear).
        for (x, y, expect_blue) in [(70, 18, true), (20, 18, false), (120, 18, false)] {
            let (gp, cp) = (px_at(&gf.rgba, 160, x, y), px_at(&cf.rgba, 160, x, y));
            if expect_blue {
                assert!(gp[2] > 200 && cp[2] > 200, "center ({x},{y}) gpu={gp:?} cpu={cp:?}");
            } else {
                assert!(gp[2] < 60 && cp[2] < 60, "margin smear ({x},{y}) gpu={gp:?} cpu={cp:?}");
            }
        }
        // Evicted 2nd icon slot (144, 16) must stay dark after Scene::reset().
        assert!(px_at(&gf.rgba, 160, 144, 16)[1] < 50);
    }
}
