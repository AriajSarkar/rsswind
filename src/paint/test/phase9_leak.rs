//! 1,000-frame CPU steady-state `Pss` drift test for [`crate::paint::CpuRasterizer`].

#[cfg(target_os = "linux")]
use crate::ir::{
    BgRepeat, BgSize, BlendMode, Color, CornerRadii, FilterOps, MaskComposite, MaskMode, MaskSpec,
    Rect, TextAaMode, TextStyle, Transform2D,
};
#[cfg(target_os = "linux")]
use crate::paint::{CpuRasterizer, DisplayList, DrawCommand, RasterOptions};

#[cfg(target_os = "linux")]
fn read_process_pss_kib() -> Option<u64> {
    let text = std::fs::read_to_string("/proc/self/smaps_rollup").ok()?;
    text.lines().find_map(|line| {
        line.strip_prefix("Pss:")
            .and_then(|rest| rest.split_whitespace().next())
            .and_then(|num| num.parse::<u64>().ok())
    })
}

#[cfg(target_os = "linux")]
#[test]
fn thousand_frame_cpu_steady_state_pss_drift_stays_bounded() {
    // Serialize against concurrent GPU tests so process-wide `smaps_rollup` `Pss` excludes
    // parallel `VkDevice`/atlas allocations.
    #[cfg(feature = "gpu")]
    let _gpu_guard = crate::gpu::gpu_test_lock();
    let mut cpu = CpuRasterizer::new();
    let style = TextStyle {
        font_size: 14.0,
        ..TextStyle::default()
    };
    let make_dl = |frame: u32| {
        let (w, h) = if frame.is_multiple_of(2) {
            (320_u32, 180_u32)
        } else {
            (336_u32, 192_u32)
        };
        let mut cmds = vec![
            DrawCommand::Clear(Color::from_srgb_u8(15, 23, 42, 255)),
            DrawCommand::FillRect {
                rect: Rect {
                    x: 16.0,
                    y: 16.0,
                    width: 240.0,
                    height: 32.0,
                },
                radii: CornerRadii::all(6.0),
                color: Color::from_srgb_u8(30, 41, 59, 255),
                clip: None,
            },
            DrawCommand::TextRun {
                bounds: Rect {
                    x: 24.0,
                    y: 22.0,
                    width: 220.0,
                    height: 20.0,
                },
                text: format!("Tick {:04} CPU {:02}%", frame, frame % 99),
                style: style.clone(),
                aa_mode: TextAaMode::GrayscaleStemDarkened,
                text_indent: 0.0,
                clip: None,
            },
        ];
        if frame % 10 < 5 {
            cmds.push(DrawCommand::BeginLayer {
                opacity: 0.85,
                blur_radius: 0.0,
                filters: FilterOps::default(),
                blend_mode: BlendMode::Normal,
                mask: MaskSpec::None,
                mask_mode: MaskMode::Alpha,
                mask_rect: Rect {
                    x: 20.0,
                    y: 60.0,
                    width: 120.0,
                    height: 40.0,
                },
                mask_size: BgSize::Auto,
                mask_position: [0.0, 0.0],
                mask_repeat: BgRepeat::NoRepeat,
                mask_composite: MaskComposite::Add,
                drop_shadows: Vec::new(),
                clip_rect: None,
                clip_radii: None,
                transform: Transform2D::IDENTITY,
            });
            cmds.push(DrawCommand::FillRect {
                rect: Rect {
                    x: 20.0,
                    y: 60.0,
                    width: 120.0,
                    height: 40.0,
                },
                radii: CornerRadii::all(8.0),
                color: Color::from_srgb_u8(59, 130, 246, 255),
                clip: None,
            });
            cmds.push(DrawCommand::EndLayer);
        }
        DisplayList {
            width: w,
            height: h,
            commands: cmds,
        }
    };
    for f in 0_u32..200 {
        let _ = cpu.rasterize(&make_dl(f), &RasterOptions::default());
    }
    let Some(pss_200) = read_process_pss_kib() else {
        return;
    };
    for f in 200_u32..1_000 {
        let _ = cpu.rasterize(&make_dl(f), &RasterOptions::default());
    }
    let Some(pss_1000) = read_process_pss_kib() else {
        return;
    };
    let drift_kib = pss_1000.saturating_sub(pss_200);
    println!("cpu_1000_frame_pss: f200={pss_200}KiB f1000={pss_1000}KiB drift={drift_kib}KiB");
    assert!(
        drift_kib <= 8 * 1024,
        "CPU steady-state Pss drift exceeded 8 MiB: {drift_kib} KiB (f200={pss_200}, f1000={pss_1000})"
    );
}
