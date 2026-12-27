#[cfg(any(feature = "svg", feature = "raster"))]
use rsswind_media::{DecodedImage, MediaError};
#[cfg(feature = "raster")]
use rsswind_media::{MAX_IMAGE_BYTES, decode_data_uri, decode_image_bytes, load_image_file};
#[cfg(feature = "svg")]
use rsswind_media::{MAX_SVG_BYTES, SvgRenderOptions, render_svg_rgba};

#[cfg(any(feature = "svg", feature = "raster"))]
fn pixel_at(img: &DecodedImage, x: u32, y: u32) -> [u8; 4] {
    let idx = ((y * img.width + x) * 4) as usize;
    [img.rgba[idx], img.rgba[idx + 1], img.rgba[idx + 2], img.rgba[idx + 3]]
}

#[cfg(feature = "svg")]
#[test]
fn svg_current_color_overrides_root_and_child() -> Result<(), MediaError> {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16" color="#0000ff"><rect width="16" height="16" fill="currentColor"/></svg>"##;
    let opts = SvgRenderOptions {
        current_color: Some([255, 0, 0, 255]),
        ..SvgRenderOptions::default()
    };
    let img = render_svg_rgba(svg, 16, 16, &opts)?;
    assert_eq!(img.width, 16);
    assert_eq!(img.height, 16);
    assert_eq!(pixel_at(&img, 8, 8), [255, 0, 0, 255]);

    let translucent_svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8" viewBox="0 0 8 8" fill="currentColor"><rect width="8" height="8"/></svg>"#;
    let translucent_opts = SvgRenderOptions {
        current_color: Some([200, 100, 50, 128]),
        ..SvgRenderOptions::default()
    };
    let t_img = render_svg_rgba(translucent_svg, 8, 8, &translucent_opts)?;
    let px = pixel_at(&t_img, 4, 4);
    assert!((126..=129).contains(&px[3]), "unexpected alpha: {px:?}");
    assert!((195..=205).contains(&px[0]), "unexpected red: {px:?}");
    assert!((95..=105).contains(&px[1]), "unexpected green: {px:?}");
    assert!((45..=55).contains(&px[2]), "unexpected blue: {px:?}");
    Ok(())
}

#[cfg(feature = "svg")]
#[test]
fn svg_fill_stroke_and_stroke_width_overrides() -> Result<(), MediaError> {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1"><rect x="4" y="4" width="16" height="16"/></svg>"##;
    let opts = SvgRenderOptions {
        fill: Some([0, 200, 50, 255]),
        stroke: Some([10, 20, 240, 255]),
        stroke_width: Some(4.0),
        ..SvgRenderOptions::default()
    };
    let img = render_svg_rgba(svg, 24, 24, &opts)?;
    // Center is filled green; border at x=4,y=12 is stroked blue (width 4 spans x=2..6).
    assert_eq!(pixel_at(&img, 12, 12), [0, 200, 50, 255]);
    assert_eq!(pixel_at(&img, 4, 12), [10, 20, 240, 255]);
    assert_eq!(pixel_at(&img, 2, 12), [10, 20, 240, 255]);
    Ok(())
}

#[cfg(feature = "svg")]
#[test]
fn svg_unpremultiplies_alpha_output() -> Result<(), MediaError> {
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8" viewBox="0 0 8 8"><rect width="8" height="8" fill="rgb(200,100,50)" fill-opacity="0.5"/></svg>"#;
    let img = render_svg_rgba(svg, 8, 8, &SvgRenderOptions::default())?;
    let px = pixel_at(&img, 4, 4);
    assert!((126..=129).contains(&px[3]), "unexpected alpha: {px:?}");
    // Straight RGBA must remain near (200, 100, 50), not premultiplied (100, 50, 25).
    assert!((195..=205).contains(&px[0]), "unexpected red: {px:?}");
    assert!((95..=105).contains(&px[1]), "unexpected green: {px:?}");
    assert!((45..=55).contains(&px[2]), "unexpected blue: {px:?}");
    Ok(())
}

#[cfg(feature = "svg")]
#[test]
fn svg_guards_reject_invalid_sizes_options_and_oversized_markup() {
    let minimal = r#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4"/>"#;
    let default_opts = SvgRenderOptions::default();

    assert!(matches!(
        render_svg_rgba(minimal, 0, 16, &default_opts),
        Err(MediaError::InvalidDimensions {
            width: 0,
            height: 16
        })
    ));
    assert!(matches!(
        render_svg_rgba(minimal, 4097, 16, &default_opts),
        Err(MediaError::InvalidDimensions {
            width: 4097,
            height: 16
        })
    ));
    let bad_opts = SvgRenderOptions {
        stroke_width: Some(-1.0),
        ..SvgRenderOptions::default()
    };
    assert!(matches!(
        render_svg_rgba(minimal, 16, 16, &bad_opts),
        Err(MediaError::InvalidSvgOption(_))
    ));
    let nan_opts = SvgRenderOptions {
        stroke_width: Some(f32::NAN),
        ..SvgRenderOptions::default()
    };
    assert!(matches!(
        render_svg_rgba(minimal, 16, 16, &nan_opts),
        Err(MediaError::InvalidSvgOption(_))
    ));
    let huge = " ".repeat(MAX_SVG_BYTES + 1);
    assert!(matches!(
        render_svg_rgba(&huge, 8, 8, &default_opts),
        Err(MediaError::InputTooLarge { .. })
    ));
}

#[cfg(feature = "raster")]
fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xffff_ffff_u32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if (crc & 1) != 0 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

#[cfg(feature = "raster")]
fn adler32(bytes: &[u8]) -> u32 {
    let mut s1 = 1_u32;
    let mut s2 = 0_u32;
    for &byte in bytes {
        s1 = (s1 + u32::from(byte)) % 65_521;
        s2 = (s2 + s1) % 65_521;
    }
    (s2 << 16) | s1
}

#[cfg(feature = "raster")]
fn push_png_chunk(out: &mut Vec<u8>, kind: [u8; 4], data: &[u8]) -> Result<(), MediaError> {
    let len = u32::try_from(data.len())
        .map_err(|_| MediaError::RasterDecode("test PNG chunk too large".to_owned()))?;
    out.extend_from_slice(&len.to_be_bytes());
    let crc_start = out.len();
    out.extend_from_slice(&kind);
    out.extend_from_slice(data);
    let crc = crc32(&out[crc_start..]);
    out.extend_from_slice(&crc.to_be_bytes());
    Ok(())
}

#[cfg(feature = "raster")]
fn encode_rgba_png(width: u32, height: u32, pixels: &[u8]) -> Result<Vec<u8>, MediaError> {
    let mut out = Vec::from(&b"\x89PNG\r\n\x1a\n"[..]);
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    push_png_chunk(&mut out, *b"IHDR", &ihdr)?;

    let stride = (width * 4) as usize;
    let mut scanlines = Vec::with_capacity((stride + 1) * height as usize);
    for row in pixels.chunks_exact(stride) {
        scanlines.push(0);
        scanlines.extend_from_slice(row);
    }

    let raw_len = u16::try_from(scanlines.len())
        .map_err(|_| MediaError::RasterDecode("test PNG payload too large".to_owned()))?;
    let mut zlib = Vec::with_capacity(scanlines.len() + 11);
    zlib.extend_from_slice(&[0x78, 0x01, 0x01]);
    zlib.extend_from_slice(&raw_len.to_le_bytes());
    zlib.extend_from_slice(&(!raw_len).to_le_bytes());
    zlib.extend_from_slice(&scanlines);
    zlib.extend_from_slice(&adler32(&scanlines).to_be_bytes());
    push_png_chunk(&mut out, *b"IDAT", &zlib)?;
    push_png_chunk(&mut out, *b"IEND", &[])?;
    Ok(out)
}

#[cfg(feature = "raster")]
fn encode_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = u32::from(chunk.get(1).copied().unwrap_or(0));
        let b2 = u32::from(chunk.get(2).copied().unwrap_or(0));
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(char::from(TABLE[((triple >> 18) & 0x3f) as usize]));
        out.push(char::from(TABLE[((triple >> 12) & 0x3f) as usize]));
        out.push(if chunk.len() > 1 {
            char::from(TABLE[((triple >> 6) & 0x3f) as usize])
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            char::from(TABLE[(triple & 0x3f) as usize])
        } else {
            '='
        });
    }
    out
}

#[cfg(feature = "raster")]
#[test]
fn raster_decode_bytes_and_base64_data_uri() -> Result<(), MediaError> {
    let pixels = [
        255, 0, 0, 255, 0, 255, 0, 128, // row 0
        0, 0, 255, 255, 10, 20, 30, 0, // row 1
    ];
    let png = encode_rgba_png(2, 2, &pixels)?;
    let decoded = decode_image_bytes(&png)?;
    assert_eq!(decoded.width, 2);
    assert_eq!(decoded.height, 2);
    assert_eq!(pixel_at(&decoded, 0, 0), [255, 0, 0, 255]);
    assert_eq!(pixel_at(&decoded, 1, 0), [0, 255, 0, 128]);
    assert_eq!(pixel_at(&decoded, 0, 1), [0, 0, 255, 255]);

    let uri = format!("data:image/png;base64,{}", encode_base64(&png));
    let from_uri = decode_data_uri(&uri)?;
    assert_eq!(from_uri, decoded);

    let path =
        std::env::temp_dir().join(format!("rsswind_media_raster_{}.png", std::process::id()));
    std::fs::write(&path, &png)?;
    let from_file = load_image_file(&path);
    let _ = std::fs::remove_file(&path);
    assert_eq!(from_file?, decoded);
    Ok(())
}

#[cfg(feature = "raster")]
#[test]
fn raster_guards_reject_oversized_and_invalid_inputs() {
    let too_large = vec![0_u8; MAX_IMAGE_BYTES + 1];
    assert!(matches!(decode_image_bytes(&too_large), Err(MediaError::InputTooLarge { .. })));
    assert!(matches!(
        decode_data_uri("https://example.com/a.png"),
        Err(MediaError::InvalidDataUri(_))
    ));
    assert!(matches!(
        decode_data_uri("data:text/plain;base64,SGVsbG8="),
        Err(MediaError::UnsupportedFormat(_))
    ));
    assert!(matches!(
        decode_data_uri("data:image/png;base64,***"),
        Err(MediaError::InvalidDataUri(_))
    ));
    assert!(matches!(decode_image_bytes(b"not an image"), Err(MediaError::UnsupportedFormat(_))));
}

#[cfg(all(feature = "svg", feature = "raster"))]
#[test]
fn svg_data_uri_and_file_loading() -> Result<(), MediaError> {
    let uri = "data:image/svg+xml;utf8,%3Csvg%20xmlns%3D%22http%3A%2F%2Fwww.w3.org%2F2000%2Fsvg%22%20width%3D%228%22%20height%3D%228%22%3E%3Crect%20width%3D%228%22%20height%3D%228%22%20fill%3D%22%23112233%22%2F%3E%3C%2Fsvg%3E";
    let decoded = decode_data_uri(uri)?;
    assert_eq!(decoded.width, 8);
    assert_eq!(decoded.height, 8);
    assert_eq!(pixel_at(&decoded, 4, 4), [0x11, 0x22, 0x33, 0xff]);

    let temp_dir = std::env::temp_dir();
    let pid = std::process::id();
    let svg_path = temp_dir.join(format!("rsswind_media_test_{pid}.svg"));
    let png_path = temp_dir.join(format!("rsswind_media_test_{pid}.png"));

    let svg_markup = r##"<svg xmlns="http://www.w3.org/2000/svg" width="6" height="6"><rect width="6" height="6" fill="#445566"/></svg>"##;
    std::fs::write(&svg_path, svg_markup)?;
    let svg_img = load_image_file(&svg_path);
    let _ = std::fs::remove_file(&svg_path);
    let svg_img = svg_img?;
    assert_eq!(pixel_at(&svg_img, 3, 3), [0x44, 0x55, 0x66, 0xff]);

    let png = encode_rgba_png(1, 1, &[9, 8, 7, 255])?;
    std::fs::write(&png_path, png)?;
    let png_img = load_image_file(&png_path);
    let _ = std::fs::remove_file(&png_path);
    let png_img = png_img?;
    assert_eq!(pixel_at(&png_img, 0, 0), [9, 8, 7, 255]);
    Ok(())
}
