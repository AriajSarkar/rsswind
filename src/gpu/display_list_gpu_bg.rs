//! GPU `BackgroundImage` (size/position/repeat/origin/attachment) and `TextBgClip` encoders.

use std::collections::HashSet;
use std::sync::Arc;

use parley::{FontContext, LayoutContext};
use vello_gpu::kurbo::Affine;
use vello_gpu::peniko::{BlendMode, Compose, ImageQuality, ImageSampler, Mix};
use vello_gpu::{Image, ImageSource, Resources, Scene, TextureBindings, TextureId, TextureRegion};

use super::display_list_gpu_bg_tile::{TileSpec, draw_bg_tiles};
use super::display_list_gpu_gradient::to_peniko_gradient;
use super::display_list_gpu_helpers::{has_radius, rounded_path, to_alpha_color, to_kurbo_rect};
use super::display_list_gpu_text::{emit_cached_glyph_runs, text_offsets, with_clip};
use super::image_cache::GpuImageCache;
use super::renderer::GpuRenderer;
use super::text_cache::GpuTextCache;
use crate::ir::{
    BgAttachment, BgRepeat, BgSize, Color, CornerRadii, Gradient, Rect, RgbaImage, TextStyle,
};
use crate::paint::{DrawCommand, resolve_bg_tile_size};

#[allow(clippy::too_many_arguments)]
pub(super) fn encode_bg_image_cmd(
    gpu: &mut GpuRenderer,
    scene: &mut Scene,
    cmd: &DrawCommand,
    scale: f32,
    viewport: Rect,
    current_transform: Affine,
) {
    match cmd {
        DrawCommand::BackgroundImage {
            rect,
            radii,
            origin_rect,
            image,
            size,
            position,
            repeat,
            attachment,
            blend_mode,
            clip,
        } => {
            let bm = super::display_list_gpu_helpers::to_peniko_blend(*blend_mode);
            if bm.is_some() {
                scene.push_layer(None, bm, None, None, None);
            }
            encode_bg_image(
                scene,
                &gpu.device,
                &gpu.queue,
                &mut gpu.image_cache,
                gpu.frame_gen,
                &mut gpu.cached_bindings,
                &mut gpu.bound_ids,
                *rect,
                *radii,
                *origin_rect,
                viewport,
                image,
                *size,
                *position,
                *repeat,
                *attachment,
                *clip,
            );
            if bm.is_some() {
                scene.pop_layer();
            }
        }
        DrawCommand::TextBgClip {
            rect,
            radii,
            color,
            gradients,
            text_bounds,
            text,
            style,
            text_indent,
            clip,
        } => encode_text_bg_clip(
            scene,
            &mut gpu.resources,
            &mut gpu.font_ctx,
            &mut gpu.layout_ctx,
            &mut gpu.text_cache,
            *rect,
            *radii,
            *color,
            gradients,
            *text_bounds,
            text,
            style,
            *text_indent,
            scale,
            current_transform,
            *clip,
        ),
        _ => {}
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn encode_bg_image(
    scene: &mut Scene,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    cache: &mut GpuImageCache,
    frame_gen: u64,
    bindings: &mut TextureBindings,
    bound_ids: &mut HashSet<TextureId>,
    rect: Rect,
    radii: CornerRadii,
    origin_rect: Rect,
    viewport: Rect,
    image: &Arc<RgbaImage>,
    size: BgSize,
    position: [f32; 2],
    repeat: BgRepeat,
    attachment: BgAttachment,
    clip: Option<Rect>,
) {
    let Some(tex_id) = cache.bind_or_upload(device, queue, image, frame_gen, bindings, bound_ids)
    else {
        return;
    };
    let ref_rect = match attachment {
        BgAttachment::Fixed => viewport,
        BgAttachment::Scroll | BgAttachment::Local => origin_rect,
    };
    #[allow(clippy::cast_precision_loss)]
    let (tw, th) = resolve_bg_tile_size(
        size,
        ref_rect.width,
        ref_rect.height,
        Some((image.width as f32, image.height as f32)),
    );
    if tw <= 0.1 || th <= 0.1 {
        return;
    }
    let scale_xy = (
        f64::from(tw) / f64::from(image.width.max(1)),
        f64::from(th) / f64::from(image.height.max(1)),
    );
    let ox = ref_rect.x + (ref_rect.width - tw) * position[0];
    let oy = ref_rect.y + (ref_rect.height - th) * position[1];
    with_clip(scene, clip, |s| {
        if has_radius(radii) {
            s.push_clip_path(&rounded_path(rect, radii));
        } else {
            s.push_clip_rect(&to_kurbo_rect(rect));
        }
        let img = Image {
            image: ImageSource::external_texture(tex_id, TextureRegion::Full, true),
            sampler: ImageSampler::new().with_quality(ImageQuality::Medium),
        };
        let spec = TileSpec {
            rect,
            origin: [ox, oy],
            size: [tw, th],
            scale: scale_xy,
            repeat,
        };
        draw_bg_tiles(s, &spec, &img);
        s.pop_clip();
    });
}

#[allow(clippy::too_many_arguments)]
pub(super) fn encode_text_bg_clip(
    scene: &mut Scene,
    resources: &mut Resources,
    font_ctx: &mut FontContext,
    layout_ctx: &mut LayoutContext<()>,
    text_cache: &mut GpuTextCache,
    rect: Rect,
    radii: CornerRadii,
    color: Color,
    gradients: &[Gradient],
    text_bounds: Rect,
    text: &str,
    style: &TextStyle,
    text_indent: f32,
    scale: f32,
    current_transform: Affine,
    clip: Option<Rect>,
) {
    if text.is_empty() || text_bounds.width <= 0.0 || text_bounds.height <= 0.0 {
        return;
    }
    let Some(cached) =
        text_cache.get_or_shape(font_ctx, layout_ctx, text, style, text_bounds, scale)
    else {
        return;
    };
    let (ox, oy) =
        text_offsets(text_bounds, style, cached.layout_w, cached.layout_h, cached.line_count);
    let inv = 1.0 / cached.eff_scale;
    with_clip(scene, clip, |s| {
        s.push_layer(None, None, None, None, None);
        if color.a > 0.0 {
            s.set_paint(to_alpha_color(color));
            if has_radius(radii) {
                s.fill_path(&rounded_path(rect, radii));
            } else {
                s.fill_rect(&to_kurbo_rect(rect));
            }
        }
        for grad in gradients {
            let (pg, gxf) = to_peniko_gradient(rect, grad);
            s.set_paint(pg);
            s.set_paint_transform(gxf);
            if has_radius(radii) {
                s.fill_path(&rounded_path(rect, radii));
            } else {
                s.fill_rect(&to_kurbo_rect(rect));
            }
            s.reset_paint_transform();
        }
        s.push_blend_layer(BlendMode::new(Mix::Normal, Compose::DestIn));
        s.set_transform(
            current_transform
                * Affine::translate((
                    f64::from(text_bounds.x + ox + text_indent),
                    f64::from(text_bounds.y + oy),
                ))
                * Affine::scale(f64::from(inv)),
        );
        s.set_paint(to_alpha_color(Color::WHITE));
        emit_cached_glyph_runs(s, resources, &cached.runs);
        s.set_transform(current_transform);
        s.pop_layer();
        s.pop_layer();
    });
}
