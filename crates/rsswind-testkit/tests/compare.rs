#![deny(unsafe_code)]

use std::fs;

use rsswind_testkit::{CompareCategory, TestkitError, compare_rgba, load_png, write_png};

fn solid_rgba(width: u32, height: u32, color: [u8; 4]) -> Vec<u8> {
    let count = (width as usize) * (height as usize);
    color.into_iter().cycle().take(count * 4).collect()
}

#[test]
fn self_diff_reports_perfect_match() -> Result<(), TestkitError> {
    let frame = solid_rgba(32, 32, [34, 92, 168, 255]);
    for category in
        [CompareCategory::FlatGeometry, CompareCategory::Text, CompareCategory::BlurOrGradient]
    {
        let report = compare_rgba(&frame, &frame, 32, 32, category)?;
        assert!((report.ssim - 1.0).abs() < f64::EPSILON);
        assert_eq!(report.diff_pixels, 0);
        assert_eq!(report.total_pixels, 1024);
        assert!((report.diff_pct - 0.0).abs() < f64::EPSILON);
        assert!(report.passed);
    }
    Ok(())
}

#[test]
fn modified_pixels_fail_flat_geometry_threshold() -> Result<(), TestkitError> {
    let expected = solid_rgba(32, 32, [16, 24, 40, 255]);
    let mut actual = expected.clone();
    // Flip 1 pixel (1 / 1024 ~= 0.0977% > 0.05%).
    actual[0..4].copy_from_slice(&[240, 60, 60, 255]);
    let report = compare_rgba(&actual, &expected, 32, 32, CompareCategory::FlatGeometry)?;
    assert_eq!(report.diff_pixels, 1);
    assert!(report.diff_pct > 0.05);
    assert!(!report.passed);
    Ok(())
}

#[test]
fn category_thresholds_enforce_distinct_bounds() {
    assert!(CompareCategory::FlatGeometry.accepts(0.999, 0.04));
    assert!(!CompareCategory::FlatGeometry.accepts(0.999, 0.06));
    assert!(!CompareCategory::FlatGeometry.accepts(0.99, 0.0));
    assert!(CompareCategory::Text.accepts(0.975, 5.0));
    assert!(!CompareCategory::Text.accepts(0.96, 0.0));
    assert!(CompareCategory::BlurOrGradient.accepts(0.985, 5.0));
    assert!(!CompareCategory::BlurOrGradient.accepts(0.975, 0.0));
}

#[test]
fn rejects_invalid_dimensions_and_buffer_length() {
    assert!(matches!(
        compare_rgba(&[], &[], 0, 10, CompareCategory::FlatGeometry),
        Err(TestkitError::InvalidDimensions {
            width: 0,
            height: 10
        })
    ));
    assert!(matches!(
        compare_rgba(&[0; 12], &[0; 16], 2, 2, CompareCategory::FlatGeometry),
        Err(TestkitError::BufferLengthMismatch {
            role: "actual",
            expected: 16,
            actual: 12,
        })
    ));
}

#[test]
fn png_round_trip_preserves_rgba_bytes() -> Result<(), TestkitError> {
    let path =
        std::env::temp_dir().join(format!("rsswind-testkit-roundtrip-{}.png", std::process::id()));
    let original = solid_rgba(16, 8, [120, 45, 200, 190]);
    write_png(&path, &original, 16, 8)?;
    let loaded = load_png(&path);
    let _ = fs::remove_file(&path);
    let (bytes, w, h) = loaded?;
    assert_eq!((w, h), (16, 8));
    assert_eq!(bytes, original);
    Ok(())
}
