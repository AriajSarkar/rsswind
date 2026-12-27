use std::fmt::Write as _;

use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg;

use crate::{DecodedImage, MAX_SVG_BYTES, MediaError, validate_dimensions};

/// Presentation overrides injected on the root `<svg>` element when rendering.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SvgRenderOptions {
    /// Overrides CSS `color` on the root `<svg>`, driving `currentColor`.
    pub current_color: Option<[u8; 4]>,
    /// Overrides root `<svg>` `fill` presentation paint.
    pub fill: Option<[u8; 4]>,
    /// Overrides root `<svg>` `stroke` presentation paint.
    pub stroke: Option<[u8; 4]>,
    /// Overrides root `<svg>` `stroke-width` in SVG user units (`>= 0.0`, finite).
    pub stroke_width: Option<f32>,
}

/// Renders inline SVG markup to a straight-alpha `RGBA8` buffer of size `width` x `height`.
///
/// The SVG is scaled uniformly to fit inside `(width, height)` and centered.
/// Optional root presentation overrides in `opts` are injected via a validated
/// `svg { ... !important; }` stylesheet so untrusted XML markup is never spliced.
/// External file references and nested sub-SVG data URIs are disabled.
///
/// # Errors
///
/// Returns [`MediaError::InputTooLarge`] if `svg.len() > MAX_SVG_BYTES`,
/// [`MediaError::InvalidDimensions`] if `width`/`height` are zero or exceed crate limits,
/// [`MediaError::InvalidSvgOption`] if `opts.stroke_width` is negative or non-finite, or
/// [`MediaError::InvalidSvg`] if parsing or surface allocation fails.
pub fn render_svg_rgba(
    svg: &str,
    width: u32,
    height: u32,
    opts: &SvgRenderOptions,
) -> Result<DecodedImage, MediaError> {
    if svg.len() > MAX_SVG_BYTES {
        return Err(MediaError::InputTooLarge {
            bytes: svg.len(),
            max_bytes: MAX_SVG_BYTES,
        });
    }
    validate_dimensions(width, height)?;
    let tree = parse_svg_tree(svg, opts)?;
    render_tree_rgba(&tree, width, height)
}

#[cfg(feature = "raster")]
pub(crate) fn render_svg_intrinsic_rgba(
    svg: &str,
    opts: &SvgRenderOptions,
) -> Result<DecodedImage, MediaError> {
    if svg.len() > MAX_SVG_BYTES {
        return Err(MediaError::InputTooLarge {
            bytes: svg.len(),
            max_bytes: MAX_SVG_BYTES,
        });
    }
    let tree = parse_svg_tree(svg, opts)?;
    let size = tree.size();
    let width = float_dim_to_u32(size.width())?;
    let height = float_dim_to_u32(size.height())?;
    validate_dimensions(width, height)?;
    render_tree_rgba(&tree, width, height)
}

fn parse_svg_tree(svg: &str, opts: &SvgRenderOptions) -> Result<usvg::Tree, MediaError> {
    let style_sheet = build_root_stylesheet(opts)?;
    let options = usvg::Options {
        style_sheet,
        image_href_resolver: safe_href_resolver(),
        ..usvg::Options::default()
    };
    usvg::Tree::from_str(svg, &options).map_err(|err| MediaError::InvalidSvg(err.to_string()))
}

fn render_tree_rgba(
    tree: &usvg::Tree,
    width: u32,
    height: u32,
) -> Result<DecodedImage, MediaError> {
    let src = tree.size();
    let src_w = src.width();
    let src_h = src.height();
    if !src_w.is_finite() || !src_h.is_finite() || src_w <= 0.0 || src_h <= 0.0 {
        return Err(MediaError::InvalidSvg(
            "SVG intrinsic dimensions must be finite and positive".to_owned(),
        ));
    }

    let mut pixmap = Pixmap::new(width, height).ok_or(MediaError::InvalidDimensions {
        width,
        height,
    })?;

    let dst_w = f32_from_u32(width);
    let dst_h = f32_from_u32(height);
    let scale = (dst_w / src_w).min(dst_h / src_h);
    if !scale.is_finite() || scale <= 0.0 {
        return Err(MediaError::InvalidSvg(
            "SVG scale transform is non-finite or non-positive".to_owned(),
        ));
    }
    let tx = (dst_w - src_w * scale) * 0.5;
    let ty = (dst_h - src_h * scale) * 0.5;
    let transform = Transform::from_scale(scale, scale).post_translate(tx, ty);

    resvg::render(tree, transform, &mut pixmap.as_mut());
    let mut rgba = pixmap.take();
    unpremultiply_rgba_in_place(&mut rgba);
    Ok(DecodedImage {
        width,
        height,
        rgba,
    })
}

fn safe_href_resolver() -> usvg::ImageHrefResolver<'static> {
    usvg::ImageHrefResolver {
        resolve_string: Box::new(|_, _| None),
        resolve_data: Box::new(|mime, data, opts| {
            if data.len() > MAX_SVG_BYTES {
                return None;
            }
            // Reject nested SVG and text/plain fallback to avoid recursive expansion bombs.
            if mime.eq_ignore_ascii_case("image/svg+xml") || mime.eq_ignore_ascii_case("text/plain")
            {
                return None;
            }
            let default_resolver = usvg::ImageHrefResolver::default_data_resolver();
            default_resolver(mime, data, opts)
        }),
    }
}

fn build_root_stylesheet(opts: &SvgRenderOptions) -> Result<Option<String>, MediaError> {
    if opts.current_color.is_none()
        && opts.fill.is_none()
        && opts.stroke.is_none()
        && opts.stroke_width.is_none()
    {
        return Ok(None);
    }

    let mut css = String::from("svg {");
    if let Some(color) = opts.current_color {
        push_css_color(&mut css, "color", color);
    }
    if let Some(fill) = opts.fill {
        push_css_color(&mut css, "fill", fill);
    }
    if let Some(stroke) = opts.stroke {
        push_css_color(&mut css, "stroke", stroke);
    }
    if let Some(stroke_width) = opts.stroke_width {
        if !stroke_width.is_finite() || stroke_width < 0.0 {
            return Err(MediaError::InvalidSvgOption(format!(
                "stroke_width must be finite and non-negative, got {stroke_width}"
            )));
        }
        let _ = write!(css, " stroke-width: {stroke_width} !important;");
    }
    css.push_str(" }");
    Ok(Some(css))
}

fn push_css_color(out: &mut String, prop: &str, rgba: [u8; 4]) {
    let [r, g, b, a] = rgba;
    if a == u8::MAX {
        let _ = write!(out, " {prop}: #{r:02x}{g:02x}{b:02x} !important;");
    } else {
        let alpha = f64::from(a) / 255.0;
        let _ = write!(out, " {prop}: rgba({r},{g},{b},{alpha:.6}) !important;");
    }
}

fn unpremultiply_rgba_in_place(rgba: &mut [u8]) {
    let (pixels, _) = rgba.as_chunks_mut::<4>();
    for px in pixels {
        let alpha = px[3];
        if alpha == 0 {
            px[0] = 0;
            px[1] = 0;
            px[2] = 0;
        } else if alpha < u8::MAX {
            px[0] = unpremultiply_channel(px[0], alpha);
            px[1] = unpremultiply_channel(px[1], alpha);
            px[2] = unpremultiply_channel(px[2], alpha);
        }
    }
}

#[inline]
fn unpremultiply_channel(channel: u8, alpha: u8) -> u8 {
    let a_u32 = u32::from(alpha);
    let rounded = (u32::from(channel) * 255 + a_u32 / 2) / a_u32;
    u8::try_from(rounded.min(255)).unwrap_or(u8::MAX)
}

#[inline]
fn f32_from_u32(value: u32) -> f32 {
    f32::from(u16::try_from(value).unwrap_or(u16::MAX))
}

#[cfg(feature = "raster")]
fn float_dim_to_u32(value: f32) -> Result<u32, MediaError> {
    if !value.is_finite() || value <= 0.0 {
        return Err(MediaError::InvalidSvg(
            "SVG intrinsic dimensions must be finite and positive".to_owned(),
        ));
    }
    let rounded = value.round().max(1.0);
    if rounded > f32::from(u16::MAX) {
        return Err(MediaError::InvalidDimensions {
            width: u32::MAX,
            height: 0,
        });
    }
    let text = format!("{rounded:.0}");
    text.parse::<u32>()
        .map_err(|_| MediaError::InvalidSvg("failed to convert SVG intrinsic dimension".to_owned()))
}
