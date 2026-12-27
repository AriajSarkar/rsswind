//! Optional, DoS-bounded SVG rendering and raster image decoding for `rsswind`.
//!
//! All decoded output is straight (non-premultiplied) 8-bit RGBA (`RGBA8`).
//! Both feature flags (`svg` and `raster`) are opt-in so downstream builds only
//! pay for the decoders they enable.

#[cfg(feature = "raster")]
mod data_uri;
#[cfg(feature = "raster")]
mod raster;
#[cfg(feature = "svg")]
mod svg;

#[cfg(feature = "raster")]
pub use raster::{decode_data_uri, decode_image_bytes, load_image_file};
#[cfg(feature = "svg")]
pub use svg::{SvgRenderOptions, render_svg_rgba};

/// Maximum permitted image width or height in pixels.
pub const MAX_DIMENSION: u32 = 4096;
/// Maximum permitted total pixel count (`4096 * 4096`).
pub const MAX_PIXELS: u64 = 16_777_216;
/// Maximum permitted SVG source payload in bytes (`4 MiB`).
pub const MAX_SVG_BYTES: usize = 4 * 1024 * 1024;
/// Maximum permitted raster input payload in bytes (`32 MiB`).
pub const MAX_IMAGE_BYTES: usize = 32 * 1024 * 1024;

/// Decoded straight-alpha `RGBA8` pixel buffer.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DecodedImage {
    /// Image width in pixels (`1..=MAX_DIMENSION`).
    pub width: u32,
    /// Image height in pixels (`1..=MAX_DIMENSION`).
    pub height: u32,
    /// Straight-alpha `RGBA8` pixels with length `width * height * 4`.
    pub rgba: Vec<u8>,
}

/// Errors returned by SVG rendering and raster image decoding.
#[derive(Debug, thiserror::Error)]
pub enum MediaError {
    /// Width or height is zero, exceeds [`MAX_DIMENSION`], or exceeds [`MAX_PIXELS`].
    #[error("invalid image dimensions {width}x{height}")]
    InvalidDimensions {
        /// Requested or decoded width.
        width: u32,
        /// Requested or decoded height.
        height: u32,
    },
    /// Input exceeded a configured byte limit.
    #[error("input size {bytes} bytes exceeds limit of {max_bytes} bytes")]
    InputTooLarge {
        /// Actual byte count (or lower bound that crossed the limit).
        bytes: usize,
        /// Maximum permitted bytes.
        max_bytes: usize,
    },
    /// SVG markup failed to parse or had unusable intrinsic bounds.
    #[error("invalid SVG: {0}")]
    InvalidSvg(String),
    /// An [`SvgRenderOptions`] value was invalid (for example negative or NaN `stroke_width`).
    #[error("invalid SVG render option: {0}")]
    InvalidSvgOption(String),
    /// Raster decoding failed.
    #[error("failed to decode raster image: {0}")]
    RasterDecode(String),
    /// Data URI syntax, encoding, or MIME type was invalid.
    #[error("invalid data URI: {0}")]
    InvalidDataUri(String),
    /// The input format is unknown or disabled by crate features.
    #[error("unsupported media format: {0}")]
    UnsupportedFormat(String),
    /// Filesystem I/O failed while loading a media file.
    #[error("media I/O error: {0}")]
    Io(#[from] std::io::Error),
}

#[cfg(any(feature = "svg", feature = "raster"))]
pub(crate) fn validate_dimensions(width: u32, height: u32) -> Result<(), MediaError> {
    let pixels = u64::from(width) * u64::from(height);
    if width == 0
        || height == 0
        || width > MAX_DIMENSION
        || height > MAX_DIMENSION
        || pixels > MAX_PIXELS
    {
        return Err(MediaError::InvalidDimensions {
            width,
            height,
        });
    }
    Ok(())
}
