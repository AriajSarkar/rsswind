//! Direct cached `parley` glyph-run and RGBA image encoding into `vello_gpu::Scene`.

use parley::{FontContext, LayoutContext};
use vello_gpu::kurbo::{Affine, Rect as KurboRect};
use vello_gpu::{Resources, Scene};

use super::display_list_gpu_effects::{
    LayerFrame, encode_box_shadow, encode_fill, encode_layer_begin, encode_layer_end,
    encode_outline, encode_scrollbar, to_peniko_gradient,
};
use super::display_list_gpu_helpers::{draw_borders, to_alpha_color, to_kurbo_rect};
use super::image_cache::encode_image;
use super::text_cache::GpuTextCache;
use crate::ir::{Rect, TextAlign, TextStyle, WhiteSpace};
use crate::paint::DrawCommand;

use super::renderer::GpuRenderer;

pub(super) fn encode_draw_cmd(
    gpu: &mut GpuRenderer,
    cmd: &DrawCommand,
    scale: f32,
    scene: &mut Scene,
    current_transform: Affine,
) {
    match cmd {
        DrawCommand::FillRect {
            rect,
            radii,
            color,
            clip,
        } => encode_fill(scene, *rect, *radii, *clip, to_alpha_color(*color)),
        DrawCommand::FillGradient {
            rect,
            radii,
            gradient,
            clip,
            ..
        } => encode_fill(scene, *rect, *radii, *clip, to_peniko_gradient(*rect, gradient)),
        DrawCommand::BoxShadow {
            rect,
            radii,
            shadow,
            clip,
        } => encode_box_shadow(scene, *rect, *radii, *shadow, *clip),
        DrawCommand::Border {
            rect,
            radii,
            borders,
            clip,
        } => with_clip(scene, *clip, |s| draw_borders(s, *rect, *radii, *borders)),
        DrawCommand::Outline {
            rect,
            radii,
            outline,
            clip,
        } => encode_outline(scene, *rect, *radii, *outline, *clip),
        DrawCommand::Image {
            rect,
            radii,
            image,
            object_fit,
            clip,
        } => encode_image(
            scene,
            &gpu.device,
            &gpu.queue,
            &mut gpu.image_cache,
            gpu.frame_gen,
            &mut gpu.cached_bindings,
            &mut gpu.bound_ids,
            *rect,
            *radii,
            image,
            *object_fit,
            *clip,
        ),
        DrawCommand::TextRun {
            bounds,
            text,
            style,
            clip,
            ..
        } => with_clip(scene, *clip, |s| {
            encode_text_run(
                s,
                &mut gpu.resources,
                &mut gpu.font_ctx,
                &mut gpu.layout_ctx,
                &mut gpu.text_cache,
                *bounds,
                text,
                style,
                scale,
                current_transform,
            );
        }),
        DrawCommand::OverlayScrollbar {
            viewport,
            content_height,
            scroll_y,
            style,
            hovered,
            clip,
        } => {
            encode_scrollbar(scene, *viewport, *content_height, *scroll_y, *style, *hovered, *clip);
        }
        DrawCommand::Clear(_)
        | DrawCommand::BeginLayer {
            ..
        }
        | DrawCommand::EndLayer
        | DrawCommand::BackdropBlur {
            ..
        } => {}
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn encode_command(
    gpu: &mut GpuRenderer,
    cmd: &DrawCommand,
    scale: f32,
    viewport: Rect,
    fallback_clear: Option<crate::ir::Color>,
    scene: &mut Scene,
    clear: &mut crate::ir::Color,
    current_transform: &mut Affine,
    layer_stack: &mut Vec<LayerFrame>,
) {
    match cmd {
        DrawCommand::Clear(c) => {
            *clear = if *c == crate::ir::Color::TRANSPARENT {
                fallback_clear.unwrap_or(*c)
            } else {
                *c
            };
        }
        DrawCommand::BeginLayer {
            opacity,
            blur_radius,
            mask,
            mask_rect,
            drop_shadows,
            clip_rect,
            clip_radii,
            transform,
        } => encode_layer_begin(
            scene,
            *opacity,
            *blur_radius,
            mask,
            *mask_rect,
            drop_shadows,
            *clip_rect,
            *clip_radii,
            *transform,
            current_transform,
            layer_stack,
        ),
        DrawCommand::EndLayer => encode_layer_end(scene, current_transform, layer_stack),
        other => {
            if layer_stack.iter().all(|f| f.is_identity_transform) && !other.is_visible_in(viewport)
            {
                return;
            }
            encode_draw_cmd(gpu, other, scale, scene, *current_transform);
        }
    }
}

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
    let inv = 1.0 / cached.eff_scale;
    let ox = if matches!(style.white_space, WhiteSpace::Nowrap | WhiteSpace::Pre) {
        let free = (bounds.width - cached.layout_w).max(0.0);
        match style.text_align {
            TextAlign::Left => 0.0,
            TextAlign::Center => free * 0.5,
            TextAlign::Right => free,
        }
    } else {
        0.0
    };
    let oy = if cached.line_count == 1 && bounds.height > cached.layout_h {
        (bounds.height - cached.layout_h) * 0.5
    } else {
        0.0
    };

    scene.push_clip_rect(&KurboRect::new(
        f64::from(bounds.x),
        f64::from(bounds.y),
        f64::from(bounds.x + bounds.width),
        f64::from(bounds.y + bounds.height),
    ));
    scene.set_transform(
        current_transform
            * Affine::translate((f64::from(bounds.x + ox), f64::from(bounds.y + oy)))
            * Affine::scale(f64::from(inv)),
    );
    scene.set_paint(to_alpha_color(style.color));
    for run in &cached.runs {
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
    scene.set_transform(current_transform);
    scene.pop_clip();
}
