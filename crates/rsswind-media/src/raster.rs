use std::fs::File;
use std::io::{Cursor, Read};
use std::path::Path;

use image::{DynamicImage, ImageDecoder, ImageError, ImageReader, Limits};

use crate::data_uri::parse_data_uri;
use crate::{
    DecodedImage, MAX_DIMENSION, MAX_IMAGE_BYTES, MAX_PIXELS, MAX_SVG_BYTES, MediaError,
    validate_dimensions,
};

const MAX_DECODE_ALLOC_BYTES: u64 = MAX_PIXELS * 4 * 2;

/// Decodes raster image bytes (PNG, JPEG, WebP, GIF) into straight-alpha `RGBA8`.
///
/// Format detection inspects magic bytes via [`image::ImageReader::with_guessed_format`].
/// Input byte length, image dimensions, total pixel count, and decoder allocation limits
/// are enforced before allocating the output buffer.
///
/// # Errors
///
/// Returns [`MediaError::InputTooLarge`] if `bytes.len() > MAX_IMAGE_BYTES`,
/// [`MediaError::InvalidDimensions`] if decoded dimensions violate crate bounds,
/// [`MediaError::UnsupportedFormat`] if the format cannot be guessed or is disabled, or
/// [`MediaError::RasterDecode`] if decoding fails.
pub fn decode_image_bytes(bytes: &[u8]) -> Result<DecodedImage, MediaError> {
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err(MediaError::InputTooLarge {
            bytes: bytes.len(),
            max_bytes: MAX_IMAGE_BYTES,
        });
    }

    let reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|err| MediaError::RasterDecode(err.to_string()))?;
    if reader.format().is_none() {
        return Err(MediaError::UnsupportedFormat(
            "could not guess image format from bytes".to_owned(),
        ));
    }

    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_DIMENSION);
    limits.max_image_height = Some(MAX_DIMENSION);
    limits.max_alloc = Some(MAX_DECODE_ALLOC_BYTES);

    let mut reader = reader;
    reader.limits(limits.clone());

    let mut decoder = reader.into_decoder().map_err(map_image_error)?;
    let (width, height) = decoder.dimensions();
    validate_dimensions(width, height)?;

    limits.reserve(decoder.total_bytes()).map_err(map_image_error)?;
    decoder.set_limits(limits).map_err(map_image_error)?;

    let dynamic = DynamicImage::from_decoder(decoder).map_err(map_image_error)?;
    let rgba = dynamic.into_rgba8().into_raw();
    Ok(DecodedImage {
        width,
        height,
        rgba,
    })
}

/// Decodes an `image/*` `data:` URI into straight-alpha `RGBA8`.
///
/// Supports `base64`-encoded raster URIs (`png`, `jpeg`, `webp`, `gif`) and, when the
/// `svg` feature is enabled, `data:image/svg+xml,...` (both base64 and percent-encoded).
///
/// # Errors
///
/// Returns [`MediaError::InvalidDataUri`] for malformed URIs,
/// [`MediaError::UnsupportedFormat`] for non-image MIME types or SVGs without the `svg` feature,
/// [`MediaError::InputTooLarge`] if size caps are exceeded, or decode/SVG errors.
pub fn decode_data_uri(uri: &str) -> Result<DecodedImage, MediaError> {
    let (mime, bytes) = parse_data_uri(uri)?;
    if mime == "image/svg+xml" {
        return decode_svg_bytes(&bytes);
    }
    decode_image_bytes(&bytes)
}

/// Loads and decodes an image file from disk into straight-alpha `RGBA8`.
///
/// Rejects non-regular files and inputs exceeding [`MAX_IMAGE_BYTES`] (or
/// [`MAX_SVG_BYTES`] for `.svg` files) using both metadata and bounded reads.
///
/// # Errors
///
/// Returns [`MediaError::Io`] on filesystem errors, [`MediaError::InputTooLarge`] if the file
/// exceeds crate limits, [`MediaError::UnsupportedFormat`] for `.svg` without the `svg` feature
/// or unsupported formats, or decode/SVG errors.
pub fn load_image_file(path: &Path) -> Result<DecodedImage, MediaError> {
    let is_svg = path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("svg"));
    let max_bytes = if is_svg {
        MAX_SVG_BYTES
    } else {
        MAX_IMAGE_BYTES
    };

    let meta = std::fs::metadata(path)?;
    if !meta.is_file() {
        return Err(MediaError::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "image path is not a regular file",
        )));
    }
    if meta.len() > max_bytes as u64 {
        let bytes = usize::try_from(meta.len()).unwrap_or(usize::MAX);
        return Err(MediaError::InputTooLarge {
            bytes,
            max_bytes,
        });
    }

    let bytes = read_bounded(path, max_bytes)?;
    if is_svg {
        return decode_svg_bytes(&bytes);
    }
    decode_image_bytes(&bytes)
}

fn read_bounded(path: &Path, max_bytes: usize) -> Result<Vec<u8>, MediaError> {
    let file = File::open(path)?;
    let limit = (max_bytes as u64).saturating_add(1);
    let mut bytes = Vec::new();
    file.take(limit).read_to_end(&mut bytes)?;
    if bytes.len() > max_bytes {
        return Err(MediaError::InputTooLarge {
            bytes: bytes.len(),
            max_bytes,
        });
    }
    Ok(bytes)
}

#[cfg(feature = "svg")]
fn decode_svg_bytes(bytes: &[u8]) -> Result<DecodedImage, MediaError> {
    if bytes.len() > MAX_SVG_BYTES {
        return Err(MediaError::InputTooLarge {
            bytes: bytes.len(),
            max_bytes: MAX_SVG_BYTES,
        });
    }
    let markup = std::str::from_utf8(bytes)
        .map_err(|err| MediaError::InvalidSvg(format!("SVG is not valid UTF-8: {err}")))?;
    crate::svg::render_svg_intrinsic_rgba(markup, &crate::SvgRenderOptions::default())
}

#[cfg(not(feature = "svg"))]
fn decode_svg_bytes(_bytes: &[u8]) -> Result<DecodedImage, MediaError> {
    Err(MediaError::UnsupportedFormat("SVG decoding requires the `svg` feature".to_owned()))
}

fn map_image_error(err: ImageError) -> MediaError {
    match err {
        ImageError::Unsupported(info) => MediaError::UnsupportedFormat(info.to_string()),
        ImageError::Limits(info) => MediaError::RasterDecode(format!("limit exceeded: {info}")),
        other => MediaError::RasterDecode(other.to_string()),
    }
}
