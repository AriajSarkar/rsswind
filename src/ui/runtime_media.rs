//! Optional cached SVG rendering (`media-svg`) and `background-image` decoding (`media-raster`).

#[cfg(any(feature = "media-svg", feature = "media-raster"))]
use std::collections::HashMap;
#[cfg(any(feature = "media-svg", feature = "media-raster"))]
use std::sync::Arc;

#[cfg(any(feature = "media-svg", feature = "media-raster"))]
use crate::ir::RgbaImage;
#[cfg(feature = "media-raster")]
use crate::ir::{BackgroundClip, ComputedStyle, EdgeSizes, Rect};
#[cfg(all(feature = "media-svg", not(feature = "media-raster")))]
use crate::ir::{ComputedStyle, Rect};
#[cfg(feature = "media-raster")]
use crate::paint::{DisplayList, DrawCommand};

#[cfg(feature = "media-svg")]
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct SvgCacheKey {
    markup: String,
    width: u32,
    height: u32,
    current_color: Option<[u8; 4]>,
    fill: Option<[u8; 4]>,
    stroke: Option<[u8; 4]>,
    stroke_width_bits: Option<u32>,
}

/// Caches rendered inline `<svg>` buffers and decoded `background-image` URLs.
#[cfg(any(feature = "media-svg", feature = "media-raster"))]
#[derive(Debug, Default)]
pub(super) struct MediaCache {
    #[cfg(feature = "media-svg")]
    svg: HashMap<SvgCacheKey, Option<Arc<RgbaImage>>>,
    #[cfg(feature = "media-raster")]
    raster: HashMap<String, Option<Arc<RgbaImage>>>,
}

#[cfg(any(feature = "media-svg", feature = "media-raster"))]
impl MediaCache {
    #[cfg(feature = "media-svg")]
    pub(super) fn resolve_svg(
        &mut self,
        markup: &str,
        style: &ComputedStyle,
        prev_rect: Rect,
        dpi_scale: f32,
    ) -> Option<Arc<RgbaImage>> {
        let lw = style.width.unwrap_or(prev_rect.width);
        let lh = style.height.unwrap_or(prev_rect.height);
        let eff_w = if lw > 0.0 {
            lw
        } else {
            24.0
        };
        let eff_h = if lh > 0.0 {
            lh
        } else {
            24.0
        };
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let width = (eff_w * dpi_scale.clamp(0.5, 4.0)).round().clamp(1.0, 512.0) as u32;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let height = (eff_h * dpi_scale.clamp(0.5, 4.0)).round().clamp(1.0, 512.0) as u32;
        let current_color = Some(style.text.color.to_rgba8_straight());
        let fill = style.fill.map(crate::ir::Color::to_rgba8_straight);
        let stroke = style.stroke.map(crate::ir::Color::to_rgba8_straight);
        let stroke_width = style.stroke_width;
        let key = SvgCacheKey {
            markup: markup.to_owned(),
            width,
            height,
            current_color,
            fill,
            stroke,
            stroke_width_bits: stroke_width.map(f32::to_bits),
        };
        if let Some(cached) = self.svg.get(&key) {
            return cached.clone();
        }
        let opts = rsswind_media::SvgRenderOptions {
            current_color,
            fill,
            stroke,
            stroke_width,
        };
        let decoded =
            rsswind_media::render_svg_rgba(markup, width, height, &opts).ok().map(|img| {
                Arc::new(RgbaImage {
                    width: img.width,
                    height: img.height,
                    rgba: img.rgba,
                })
            });
        if self.svg.len() >= 256 {
            self.svg.clear();
        }
        self.svg.insert(key, decoded.clone());
        decoded
    }

    #[cfg(feature = "media-raster")]
    pub(super) fn resolve_bg_url(&mut self, raw_url: &str) -> Option<Arc<RgbaImage>> {
        let trimmed = raw_url.trim().trim_matches(|c| c == '"' || c == '\'');
        if trimmed.is_empty() || trimmed.starts_with("http://") || trimmed.starts_with("https://") {
            return None;
        }
        if let Some(cached) = self.raster.get(trimmed) {
            return cached.clone();
        }
        let decoded = if trimmed.starts_with("data:") {
            rsswind_media::decode_data_uri(trimmed).ok()
        } else {
            let local = trimmed.strip_prefix("file://").unwrap_or(trimmed);
            rsswind_media::load_image_file(std::path::Path::new(local)).ok()
        }
        .map(|img| {
            Arc::new(RgbaImage {
                width: img.width,
                height: img.height,
                rgba: img.rgba,
            })
        });
        if self.raster.len() >= 128 {
            self.raster.clear();
        }
        self.raster.insert(trimmed.to_owned(), decoded.clone());
        decoded
    }
}

/// Computes the `background-origin` rectangle for a box.
#[cfg(feature = "media-raster")]
pub(super) fn bg_origin_rect(bounds: Rect, style: &ComputedStyle) -> Rect {
    let border = EdgeSizes {
        top: style.borders.top.width.max(0.0),
        right: style.borders.right.width.max(0.0),
        bottom: style.borders.bottom.width.max(0.0),
        left: style.borders.left.width.max(0.0),
    };
    match style.bg_origin {
        BackgroundClip::BorderBox | BackgroundClip::Text => bounds,
        BackgroundClip::PaddingBox => inset(bounds, border),
        BackgroundClip::ContentBox => inset(inset(bounds, border), style.padding),
    }
}

#[cfg(feature = "media-raster")]
fn inset(r: Rect, e: EdgeSizes) -> Rect {
    Rect {
        x: r.x + e.left,
        y: r.y + e.top,
        width: (r.width - e.left - e.right).max(0.0),
        height: (r.height - e.top - e.bottom).max(0.0),
    }
}

#[cfg(feature = "media-raster")]
fn rect_key(r: Rect) -> (u32, u32, u32, u32) {
    (r.x.to_bits(), r.y.to_bits(), r.width.to_bits(), r.height.to_bits())
}

#[cfg(feature = "media-raster")]
pub(super) fn inject_background_images(app: &mut super::runtime::AppState, dl: &mut DisplayList) {
    let mut insertions: Vec<(usize, DrawCommand)> = Vec::new();
    let mut rect_positions: Option<std::collections::HashMap<(u32, u32, u32, u32), usize>> = None;
    for idx in 0..app.resolved.len() {
        let Some(url) = app.resolved[idx].style.bg_image_url.clone() else {
            continue;
        };
        let Some(image) = app.interaction.media_cache.resolve_bg_url(&url) else {
            continue;
        };
        let positions = rect_positions.get_or_insert_with(|| {
            let mut map = std::collections::HashMap::with_capacity(dl.commands.len());
            for (cmd_idx, c) in dl.commands.iter().enumerate() {
                if let DrawCommand::FillRect {
                    rect,
                    ..
                } = c
                {
                    map.entry(rect_key(*rect)).or_insert(cmd_idx + 1);
                }
            }
            map
        });
        let rn = &app.resolved[idx];
        let origin_rect = bg_origin_rect(rn.bounds, &rn.style);
        let pos = positions.get(&rect_key(rn.bounds)).copied().unwrap_or(dl.commands.len());
        insertions.push((
            pos,
            DrawCommand::BackgroundImage {
                rect: rn.bounds,
                radii: rn.style.radii,
                origin_rect,
                image,
                size: rn.style.bg_size,
                position: rn.style.bg_position,
                repeat: rn.style.bg_repeat,
                attachment: rn.style.bg_attachment,
                blend_mode: rn.style.bg_blend_mode,
                clip: rn.clip_rect.or(Some(rn.bounds)),
            },
        ));
    }
    if insertions.is_empty() {
        return;
    }
    insertions.sort_by_key(|(pos, _)| *pos);
    let old = std::mem::take(&mut dl.commands);
    let mut rebuilt = Vec::with_capacity(old.len() + insertions.len());
    let mut iter = old.into_iter().enumerate();
    let mut pending_next = iter.next();
    for (pos, cmd) in insertions {
        while let Some((idx, item)) = pending_next.take() {
            if idx < pos {
                rebuilt.push(item);
                pending_next = iter.next();
            } else {
                pending_next = Some((idx, item));
                break;
            }
        }
        rebuilt.push(cmd);
    }
    if let Some((_, item)) = pending_next {
        rebuilt.push(item);
    }
    rebuilt.extend(iter.map(|(_, item)| item));
    dl.commands = rebuilt;
}

#[cfg(not(feature = "media-raster"))]
pub(super) fn inject_background_images(
    _app: &mut super::runtime::AppState,
    _dl: &mut crate::paint::DisplayList,
) {
}
