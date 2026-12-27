//! `DrawCommand` dispatch for `vello_gpu::Scene`.

use vello_gpu::Scene;
use vello_gpu::kurbo::Affine;

use super::display_list_gpu_effects::{
    LayerFrame, encode_box_shadow, encode_fill, encode_fill_with_transform, encode_layer_begin,
    encode_layer_end,
};
use super::display_list_gpu_gradient::to_peniko_gradient;
use super::display_list_gpu_helpers::to_alpha_color;
use super::display_list_gpu_shadow::{
    MultiShadowSpec, encode_multi_shadow, find_matching_end_layer,
};
use super::display_list_gpu_stroke::{draw_borders, encode_outline, encode_scrollbar_cmd};
use super::display_list_gpu_text::{encode_text_run, with_clip};
use super::image_cache::encode_image;
use super::renderer::GpuRenderer;
use crate::ir::{Color, Rect};
use crate::paint::DrawCommand;

#[allow(clippy::too_many_arguments)]
pub(super) fn encode_commands(
    gpu: &mut GpuRenderer,
    cmds: &[DrawCommand],
    scale: f32,
    viewport: Rect,
    fallback_clear: Option<Color>,
    scene: &mut Scene,
    clear: &mut Color,
    current_transform: &mut Affine,
    layer_stack: &mut Vec<LayerFrame>,
) {
    let mut i = 0;
    while i < cmds.len() {
        let cmd = &cmds[i];
        if let DrawCommand::BeginLayer {
            opacity,
            blur_radius,
            filters,
            blend_mode,
            mask,
            mask_mode,
            mask_rect,
            drop_shadows,
            clip_rect,
            clip_radii,
            transform,
            ..
        } = cmd
            && drop_shadows.iter().filter(|d| d.color.a > 0.0).count() > 1
        {
            let end = find_matching_end_layer(cmds, i);
            let spec = MultiShadowSpec {
                inner: &cmds[i + 1..end],
                opacity: *opacity,
                // Never pass non-blur `FilterOps` into `vello_common::Filter::from_function`.
                blur_radius: blur_radius.max(filters.blur),
                blend_mode: *blend_mode,
                mask,
                mask_mode: *mask_mode,
                mask_rect: *mask_rect,
                drop_shadows,
                clip_rect: *clip_rect,
                clip_radii: *clip_radii,
                transform: *transform,
            };
            encode_multi_shadow(
                gpu,
                &spec,
                scale,
                viewport,
                fallback_clear,
                scene,
                clear,
                current_transform,
            );
            i = end.saturating_add(1);
            continue;
        }
        encode_command(
            gpu,
            cmd,
            scale,
            viewport,
            fallback_clear,
            scene,
            clear,
            current_transform,
            layer_stack,
        );
        i += 1;
    }
}

fn encode_misc_cmd(
    gpu: &mut GpuRenderer,
    cmd: &DrawCommand,
    scale: f32,
    scene: &mut Scene,
    current_transform: Affine,
) {
    match cmd {
        DrawCommand::Image {
            rect,
            radii,
            image,
            object_fit,
            object_position,
            clip,
        } => {
            encode_image(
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
                *object_position,
                *clip,
            );
        }
        DrawCommand::TextRun {
            bounds,
            text,
            style,
            text_indent,
            clip,
            ..
        } => {
            with_clip(scene, *clip, |s| {
                encode_text_run(
                    s,
                    &mut gpu.resources,
                    &mut gpu.font_ctx,
                    &mut gpu.layout_ctx,
                    &mut gpu.text_cache,
                    *bounds,
                    text,
                    style,
                    *text_indent,
                    scale,
                    current_transform,
                );
            });
        }
        sb @ (DrawCommand::OverlayScrollbar {
            ..
        }
        | DrawCommand::OverlayScrollbarH {
            ..
        }) => {
            encode_scrollbar_cmd(scene, sb);
        }
        _ => {}
    }
}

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
        } => {
            encode_fill(scene, *rect, *radii, *clip, to_alpha_color(*color));
        }
        DrawCommand::FillGradient {
            rect,
            radii,
            gradient,
            clip,
            ..
        } => {
            let (grad, grad_xf) = to_peniko_gradient(*rect, gradient);
            encode_fill_with_transform(scene, *rect, *radii, *clip, grad, grad_xf);
        }
        DrawCommand::Ring {
            rect,
            radii,
            ring,
            clip,
        } => {
            super::display_list_gpu_stroke::encode_ring(scene, *rect, *radii, *ring, *clip);
        }
        bg @ (DrawCommand::BackgroundImage {
            ..
        }
        | DrawCommand::TextBgClip {
            ..
        }) => {
            super::display_list_gpu_bg::encode_bg_image_cmd(
                gpu,
                scene,
                bg,
                scale,
                current_transform,
            );
        }
        DrawCommand::BoxShadow {
            rect,
            radii,
            shadow,
            clip,
        } => {
            encode_box_shadow(scene, *rect, *radii, *shadow, *clip);
        }
        DrawCommand::Border {
            rect,
            radii,
            borders,
            clip,
        } => {
            with_clip(scene, *clip, |s| draw_borders(s, *rect, *radii, *borders));
        }
        DrawCommand::Outline {
            rect,
            radii,
            outline,
            clip,
        } => {
            encode_outline(scene, *rect, *radii, *outline, *clip);
        }
        other => encode_misc_cmd(gpu, other, scale, scene, current_transform),
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn encode_command(
    gpu: &mut GpuRenderer,
    cmd: &DrawCommand,
    scale: f32,
    viewport: Rect,
    fallback_clear: Option<Color>,
    scene: &mut Scene,
    clear: &mut Color,
    current_transform: &mut Affine,
    layer_stack: &mut Vec<LayerFrame>,
) {
    match cmd {
        DrawCommand::Clear(c) => {
            *clear = if *c == Color::TRANSPARENT {
                fallback_clear.unwrap_or(*c)
            } else {
                *c
            };
        }
        DrawCommand::BeginLayer {
            opacity,
            blur_radius,
            filters,
            blend_mode,
            mask,
            mask_mode,
            mask_rect,
            drop_shadows,
            clip_rect,
            clip_radii,
            transform,
            ..
        } => encode_layer_begin(
            scene,
            *opacity,
            blur_radius.max(filters.blur),
            *blend_mode,
            mask,
            *mask_mode,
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
