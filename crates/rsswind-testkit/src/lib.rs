#![deny(unsafe_code)]
//! Visual comparison and PNG golden helpers for `rsswind` tests.

use std::error::Error;
use std::fmt;
use std::fs;
use std::path::Path;

use image::{ImageFormat, RgbaImage};

/// Visual comparison tolerance category for rendered snapshots.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompareCategory {
    /// Solid fills, borders, radii, and crisp rectangles (`<= 0.05%` pixel diff).
    FlatGeometry,
    /// Glyph rasterization and anti-aliased text runs.
    Text,
    /// Gradients, shadows, and blur passes.
    BlurOrGradient,
}

impl CompareCategory {
    /// Maximum allowed fraction of changed pixels as a percentage (`0.0..=100.0`).
    #[must_use]
    pub const fn max_diff_pct(self) -> Option<f64> {
        match self {
            Self::FlatGeometry => Some(0.05),
            Self::Text | Self::BlurOrGradient => None,
        }
    }

    /// Minimum allowed hybrid SSIM score (`-1.0..=1.0`, where `1.0` is identical).
    #[must_use]
    pub const fn min_ssim(self) -> f64 {
        match self {
            Self::FlatGeometry => 0.995,
            Self::Text => 0.97,
            Self::BlurOrGradient => 0.98,
        }
    }

    /// Evaluates whether a similarity score and pixel diff percentage pass this category.
    #[must_use]
    pub fn accepts(self, ssim: f64, diff_pct: f64) -> bool {
        let ssim_ok = ssim >= self.min_ssim();
        match self.max_diff_pct() {
            Some(max_pct) => ssim_ok && diff_pct <= max_pct,
            None => ssim_ok,
        }
    }
}

/// Summary metrics produced by [`compare_rgba`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CompareReport {
    /// Hybrid RGBA SSIM score from `image-compare` (`1.0` is identical).
    pub ssim: f64,
    /// Number of pixels whose RGBA bytes differ between actual and expected.
    pub diff_pixels: usize,
    /// Total pixel count (`width * height`).
    pub total_pixels: usize,
    /// Percentage of pixels that differ (`0.0..=100.0`).
    pub diff_pct: f64,
    /// Whether the comparison satisfied the selected [`CompareCategory`] thresholds.
    pub passed: bool,
}

/// Error type returned by testkit comparison and PNG helpers.
#[derive(Debug)]
pub enum TestkitError {
    /// Image width or height was zero or overflowed byte-length calculation.
    InvalidDimensions {
        width: u32,
        height: u32,
    },
    /// Input RGBA buffer did not match `width * height * 4` bytes.
    BufferLengthMismatch {
        role: &'static str,
        expected: usize,
        actual: usize,
    },
    /// `image-compare` failed to score the images.
    CompareFailed(String),
    /// PNG decoding or encoding failed.
    Image(image::ImageError),
    /// Filesystem I/O failed while preparing or accessing a golden image.
    Io(std::io::Error),
}

impl fmt::Display for TestkitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidDimensions {
                width,
                height,
            } => {
                write!(f, "invalid image dimensions: {width}x{height}")
            }
            Self::BufferLengthMismatch {
                role,
                expected,
                actual,
            } => write!(
                f,
                "{role} RGBA buffer length mismatch: expected {expected} bytes, got {actual}"
            ),
            Self::CompareFailed(msg) => write!(f, "image comparison failed: {msg}"),
            Self::Image(err) => write!(f, "image error: {err}"),
            Self::Io(err) => write!(f, "I/O error: {err}"),
        }
    }
}

impl Error for TestkitError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Image(err) => Some(err),
            Self::Io(err) => Some(err),
            Self::InvalidDimensions {
                ..
            }
            | Self::BufferLengthMismatch {
                ..
            }
            | Self::CompareFailed(_) => None,
        }
    }
}

impl From<image::ImageError> for TestkitError {
    fn from(err: image::ImageError) -> Self {
        Self::Image(err)
    }
}

impl From<std::io::Error> for TestkitError {
    fn from(err: std::io::Error) -> Self {
        Self::Io(err)
    }
}

fn to_rgba_image(
    bytes: &[u8],
    width: u32,
    height: u32,
    role: &'static str,
) -> Result<(RgbaImage, usize), TestkitError> {
    if width == 0 || height == 0 {
        return Err(TestkitError::InvalidDimensions {
            width,
            height,
        });
    }
    let total_pixels =
        (width as usize)
            .checked_mul(height as usize)
            .ok_or(TestkitError::InvalidDimensions {
                width,
                height,
            })?;
    let expected_len = total_pixels.checked_mul(4).ok_or(TestkitError::InvalidDimensions {
        width,
        height,
    })?;
    if bytes.len() != expected_len {
        return Err(TestkitError::BufferLengthMismatch {
            role,
            expected: expected_len,
            actual: bytes.len(),
        });
    }
    let image = RgbaImage::from_raw(width, height, bytes.to_vec()).ok_or(
        TestkitError::BufferLengthMismatch {
            role,
            expected: expected_len,
            actual: bytes.len(),
        },
    )?;
    Ok((image, total_pixels))
}

#[allow(clippy::cast_precision_loss)]
fn pixel_diff_pct(diff_pixels: usize, total_pixels: usize) -> f64 {
    (diff_pixels as f64) * 100.0 / (total_pixels as f64)
}

/// Compares two tightly packed RGBA8 buffers using `image-compare` hybrid SSIM and exact pixel
/// delta counting.
///
/// # Errors
///
/// Returns [`TestkitError`] if dimensions are zero/overflow, either buffer length does not match
/// `width * height * 4`, or the underlying comparison algorithm fails.
pub fn compare_rgba(
    actual: &[u8],
    expected: &[u8],
    width: u32,
    height: u32,
    category: CompareCategory,
) -> Result<CompareReport, TestkitError> {
    let (actual_img, total_pixels) = to_rgba_image(actual, width, height, "actual")?;
    let (expected_img, _) = to_rgba_image(expected, width, height, "expected")?;
    let diff_pixels = actual
        .as_chunks::<4>()
        .0
        .iter()
        .zip(expected.as_chunks::<4>().0.iter())
        .filter(|(a, b)| a != b)
        .count();
    let diff_pct = pixel_diff_pct(diff_pixels, total_pixels);
    let similarity = image_compare::rgba_hybrid_compare(&actual_img, &expected_img)
        .map_err(|err| TestkitError::CompareFailed(err.to_string()))?;
    let ssim = similarity.score;

    Ok(CompareReport {
        ssim,
        diff_pixels,
        total_pixels,
        diff_pct,
        passed: category.accepts(ssim, diff_pct),
    })
}

/// Writes a tightly packed RGBA8 buffer as a PNG file, creating missing parent directories.
///
/// # Errors
///
/// Returns [`TestkitError`] if dimensions are zero/overflow, the buffer length does not match
/// `width * height * 4`, directory creation fails, or PNG encoding fails.
pub fn write_png(path: &Path, rgba: &[u8], width: u32, height: u32) -> Result<(), TestkitError> {
    let (img, _) = to_rgba_image(rgba, width, height, "rgba")?;
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    img.save_with_format(path, ImageFormat::Png)?;
    Ok(())
}

/// Loads a PNG file and returns tightly packed RGBA8 bytes along with `(width, height)`.
///
/// # Errors
///
/// Returns [`TestkitError`] if opening or decoding the PNG file fails.
pub fn load_png(path: &Path) -> Result<(Vec<u8>, u32, u32), TestkitError> {
    let img = image::open(path)?.into_rgba8();
    let (width, height) = img.dimensions();
    Ok((img.into_raw(), width, height))
}
