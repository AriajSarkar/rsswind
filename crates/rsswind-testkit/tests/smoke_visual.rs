#![deny(unsafe_code)]

use std::error::Error;
use std::fs;

use rsswind::css::parse_stylesheet;
use rsswind::layout::{FlexTextBox, LayoutRect};
use rsswind::paint::{PaintBox, RenderedFrame, RgbaColor, render_boxes};
use rsswind_testkit::{CompareCategory, compare_rgba, load_png, write_png};

const CANVAS_WIDTH: u32 = 160;
const CANVAS_HEIGHT: u32 = 80;
const BG_COLOR: RgbaColor = RgbaColor::rgb(15, 23, 42);
const CARD_COLOR: RgbaColor = RgbaColor::rgb(59, 130, 246);
const TEXT_BOX_COLOR: RgbaColor = RgbaColor::rgb(241, 245, 249);

fn render_smoke_scene() -> Result<RenderedFrame, Box<dyn Error>> {
    let css = r"
        @layer theme, utilities;
        @theme {
            --color-card: oklch(0.62 0.21 255);
            --color-ink: color-mix(in oklab, white 92%, black);
        }
        @layer utilities {
            .card {
                background-color: var(--color-card);
                border-radius: 10px;
                padding: 10px;
            }
        }
    ";
    let sheet = parse_stylesheet(css)?;
    assert_eq!(sheet.theme_token("--color-card"), Some("oklch(0.62 0.21 255)"));
    assert_eq!(sheet.theme_token("--color-ink"), Some("color-mix(in oklab, white 92%, black)"));
    assert_eq!(sheet.rules.len(), 1);

    let layout = FlexTextBox::new("rsswind")
        .container_size(120.0, 48.0)
        .padding(10.0)
        .font_size(14.0)
        .compute()?;
    assert!(layout.text.x >= 10.0);
    assert!(layout.text.y >= 10.0);

    let offset_x = 20.0;
    let offset_y = 16.0;
    let card_box = PaintBox::new(
        LayoutRect {
            x: layout.container.x + offset_x,
            y: layout.container.y + offset_y,
            width: layout.container.width,
            height: layout.container.height,
        },
        CARD_COLOR,
    )
    .with_radius(10.0);
    let text_box = PaintBox::new(
        LayoutRect {
            x: layout.text.x + offset_x,
            y: layout.text.y + offset_y,
            width: layout.text.width.max(4.0),
            height: layout.text.height.max(4.0),
        },
        TEXT_BOX_COLOR,
    );

    Ok(render_boxes(CANVAS_WIDTH, CANVAS_HEIGHT, BG_COLOR, &[card_box, text_box])?)
}

fn is_non_blank(frame: &RenderedFrame, background: RgbaColor) -> bool {
    let bg = [background.r, background.g, background.b, background.a];
    frame.rgba.as_chunks::<4>().0.iter().any(|px| px != &bg)
}

#[test]
fn end_to_end_pipeline_is_deterministic_non_blank_and_matches_self() -> Result<(), Box<dyn Error>> {
    let frame_a = render_smoke_scene()?;
    let frame_b = render_smoke_scene()?;

    assert_eq!(frame_a.width, CANVAS_WIDTH);
    assert_eq!(frame_a.height, CANVAS_HEIGHT);
    assert_eq!(frame_a, frame_b);
    assert!(is_non_blank(&frame_a, BG_COLOR));

    let self_report = compare_rgba(
        &frame_a.rgba,
        &frame_b.rgba,
        CANVAS_WIDTH,
        CANVAS_HEIGHT,
        CompareCategory::FlatGeometry,
    )?;
    assert!((self_report.ssim - 1.0).abs() < f64::EPSILON);
    assert_eq!(self_report.diff_pixels, 0);
    assert!((self_report.diff_pct - 0.0).abs() < f64::EPSILON);
    assert!(self_report.passed);

    let golden_path =
        std::env::temp_dir().join(format!("rsswind-smoke-visual-{}.png", std::process::id()));
    write_png(&golden_path, &frame_a.rgba, CANVAS_WIDTH, CANVAS_HEIGHT)?;
    let loaded = load_png(&golden_path);
    let _ = fs::remove_file(&golden_path);
    let (png_rgba, w, h) = loaded?;
    assert_eq!((w, h), (CANVAS_WIDTH, CANVAS_HEIGHT));
    let roundtrip = compare_rgba(
        &png_rgba,
        &frame_a.rgba,
        CANVAS_WIDTH,
        CANVAS_HEIGHT,
        CompareCategory::FlatGeometry,
    )?;
    assert!(roundtrip.passed);
    assert_eq!(roundtrip.diff_pixels, 0);
    Ok(())
}

#[test]
fn modified_frame_fails_flat_geometry_threshold() -> Result<(), Box<dyn Error>> {
    let expected = render_smoke_scene()?;
    let mut actual = expected.rgba.clone();
    let stride = (CANVAS_WIDTH as usize) * 4;
    for y in 0..4_usize {
        for x in 0..4_usize {
            let idx = y * stride + x * 4;
            actual[idx..idx + 4].copy_from_slice(&[239, 68, 68, 255]);
        }
    }

    let report = compare_rgba(
        &actual,
        &expected.rgba,
        CANVAS_WIDTH,
        CANVAS_HEIGHT,
        CompareCategory::FlatGeometry,
    )?;
    assert_eq!(report.diff_pixels, 16);
    assert!(report.diff_pct > 0.05);
    assert!(report.ssim < 1.0);
    assert!(!report.passed);
    Ok(())
}
