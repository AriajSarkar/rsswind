//! Direct cached `parley` glyph-run and RGBA image encoding into `vello_gpu::Scene`.

use parley::{FontContext, LayoutContext};
use vello_gpu::kurbo::Affine;
use vello_gpu::{Resources, Scene};

use super::display_list_gpu_helpers::{to_alpha_color, to_kurbo_rect};
use super::display_list_gpu_stroke::stroke_for_style;
use super::display_list_gpu_text_deco::{rasterize_skip_alpha, stroke_deco_segments};
use super::text_cache::{CachedLineSpan, GpuTextCache};
use crate::ir::{
    Rect, TEXT_DECO_LINE_THROUGH, TEXT_DECO_OVERLINE, TEXT_DECO_UNDERLINE, TextAlign, TextStyle,
    WhiteSpace,
};

pub(super) fn with_clip(scene: &mut Scene, clip: Option<Rect>, f: impl FnOnce(&mut Scene)) {
    if let Some(cr) = clip {
        scene.push_clip_rect(&to_kurbo_rect(cr));
    }
    f(scene);
    if clip.is_some() {
        scene.pop_clip();
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn encode_text_run(
    scene: &mut Scene,
    resources: &mut Resources,
    font_ctx: &mut FontContext,
    layout_ctx: &mut LayoutContext<()>,
    text_cache: &mut GpuTextCache,
    bounds: Rect,
    text: &str,
    style: &TextStyle,
    text_indent: f32,
    scale: f32,
    current_transform: Affine,
) {
    if text.is_empty() || bounds.width <= 0.0 || bounds.height <= 0.0 {
        return;
    }
    let Some(cached) = text_cache.get_or_shape(font_ctx, layout_ctx, text, style, bounds, scale)
    else {
        return;
    };
    let (ox, oy) = text_offsets(bounds, style, cached.layout_w, cached.layout_h, cached.line_count);
    let ox = ox + text_indent;
    let inv = 1.0 / cached.eff_scale;

    scene.push_clip_rect(&to_kurbo_rect(bounds));
    encode_text_shadows(
        scene,
        resources,
        bounds,
        ox,
        oy,
        inv,
        style,
        &cached.runs,
        current_transform,
    );
    scene.set_transform(
        current_transform
            * Affine::translate((f64::from(bounds.x + ox), f64::from(bounds.y + oy)))
            * Affine::scale(f64::from(inv)),
    );
    scene.set_paint(to_alpha_color(style.color));
    emit_cached_glyph_runs(scene, resources, &cached.runs);
    if style.decoration_line != 0 {
        emit_text_decorations(
            scene,
            bounds,
            ox,
            oy,
            style,
            &cached.line_spans,
            current_transform,
            style.decoration_skip_ink.then_some((cached.eff_scale, cached.runs.as_slice())),
        );
    }
    scene.set_transform(current_transform);
    scene.pop_clip();
}

pub(super) fn text_offsets(
    bounds: Rect,
    style: &TextStyle,
    layout_w: f32,
    layout_h: f32,
    line_count: usize,
) -> (f32, f32) {
    let ox = if matches!(style.white_space, WhiteSpace::Nowrap | WhiteSpace::Pre) {
        let free = (bounds.width - layout_w).max(0.0);
        match style.text_align {
            TextAlign::Left | TextAlign::Justify => 0.0,
            TextAlign::Center => free * 0.5,
            TextAlign::Right => free,
        }
    } else {
        0.0
    };
    let oy = if line_count == 1 && bounds.height > layout_h {
        (bounds.height - layout_h) * 0.5
    } else {
        0.0
    };
    (ox, oy)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn encode_text_shadows(
    scene: &mut Scene,
    resources: &mut Resources,
    bounds: Rect,
    ox: f32,
    oy: f32,
    inv: f32,
    style: &TextStyle,
    runs: &[super::text_cache::CachedGlyphRun],
    current_transform: Affine,
) {
    for sh in style.shadows.iter().rev() {
        if sh.color.a <= 0.0 {
            continue;
        }
        let sigma = sh.blur.max(0.0) * 0.5;
        let base = current_transform
            * Affine::translate((
                f64::from(bounds.x + ox + sh.offset_x),
                f64::from(bounds.y + oy + sh.offset_y),
            ))
            * Affine::scale(f64::from(inv));
        let has_blur = sigma > 0.05;
        if has_blur {
            // Push blur at `current_transform` so `sigma` scales by DPI, not `scale * inv`.
            scene.set_transform(current_transform);
            let filter = vello_gpu::filter_effects::Filter::from_function(
                vello_gpu::filter_effects::FilterFunction::Blur {
                    radius: sigma,
                },
            );
            scene.push_layer(None, None, None, None, Some(filter));
        }
        scene.set_transform(base);
        scene.set_paint(to_alpha_color(sh.color));
        emit_cached_glyph_runs(scene, resources, runs);
        if has_blur {
            scene.pop_layer();
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn emit_text_decorations(
    scene: &mut Scene,
    bounds: Rect,
    ox: f32,
    oy: f32,
    style: &TextStyle,
    lines: &[CachedLineSpan],
    current_transform: Affine,
    skip_runs: Option<(f32, &[super::text_cache::CachedGlyphRun])>,
) {
    let color = style.decoration_color.unwrap_or(style.color);
    if color.a <= 0.0 {
        return;
    }
    let first = lines.first();
    let thickness = if style.decoration_thickness_from_font {
        first
            .filter(|m| m.underline_size > 0.1)
            .map_or_else(|| (style.font_size / 14.0).max(1.0), |m| m.underline_size.max(1.0))
    } else {
        style.decoration_thickness.unwrap_or((style.font_size / 14.0).max(1.0))
    };
    let offset = style.decoration_offset.unwrap_or_else(|| {
        first
            .filter(|m| m.underline_offset > 0.1)
            .map_or_else(|| (style.font_size * 0.14).max(1.0), |m| m.underline_offset.max(1.0))
    });
    let skip_mask = skip_runs.and_then(|(s, r)| rasterize_skip_alpha(bounds, ox, oy, s, r));
    scene.set_transform(current_transform);
    scene.set_paint(to_alpha_color(color));
    scene.set_stroke(stroke_for_style(thickness, style.decoration_style));
    for line in lines {
        let x0 = f64::from(bounds.x + ox + line.x0);
        let x1 = f64::from(bounds.x + ox + line.x1);
        if x1 <= x0 {
            continue;
        }
        let base_y = bounds.y + oy + line.baseline;
        for (bit, y) in [
            (TEXT_DECO_UNDERLINE, base_y + offset),
            (TEXT_DECO_LINE_THROUGH, base_y - line.line_h * 0.30),
            (TEXT_DECO_OVERLINE, base_y - line.line_h * 0.78),
        ] {
            if style.decoration_line & bit == 0 {
                continue;
            }
            let segs = if bit == TEXT_DECO_UNDERLINE
                && let Some((ref alpha, mw, mh)) = skip_mask
            {
                let span_h = (thickness * 1.5).max(2.0);
                #[allow(clippy::cast_possible_truncation)]
                let mask =
                    (alpha.as_slice(), bounds.x.floor() as i32, bounds.y.floor() as i32, mw, mh);
                crate::paint::compute_skip_ink_segments(
                    bounds.x + ox + line.x0,
                    line.x1 - line.x0,
                    y,
                    span_h,
                    mask,
                )
            } else {
                vec![(bounds.x + ox + line.x0, bounds.x + ox + line.x1)]
            };
            stroke_deco_segments(
                scene,
                &segs,
                f64::from(y),
                f64::from(thickness),
                style.decoration_style,
            );
        }
    }
}

pub(super) fn emit_cached_glyph_runs(
    scene: &mut Scene,
    resources: &mut Resources,
    runs: &[super::text_cache::CachedGlyphRun],
) {
    for run in runs {
        let mut gb = scene
            .glyph_run(resources, &run.font)
            .font_size(run.font_size)
            .hint(true)
            .normalized_coords(&run.coords);
        if let Some(skew) = run.skew {
            gb = gb.glyph_transform(Affine::skew(f64::from(skew.tan()), 0.0));
        }
        let _ = gb.fill_glyphs(run.glyphs.iter().copied());
    }
}
