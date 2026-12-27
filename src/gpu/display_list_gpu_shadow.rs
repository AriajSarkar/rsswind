//! Independent multi-`DropShadow` layer replay for `vello_gpu::Scene`.

use vello_gpu::Scene;
use vello_gpu::filter_effects::{EdgeMode, Filter, FilterPrimitive};
use vello_gpu::kurbo::Affine;

use super::display_list_gpu_effects::{encode_layer_begin, encode_layer_end};
use super::display_list_gpu_encode::encode_commands;
use super::display_list_gpu_helpers::{
    to_alpha_color, to_kurbo_rect, to_peniko_blend, transform_to_affine,
};
use super::renderer::GpuRenderer;
use crate::ir::{BlendMode, Color, CornerRadii, DropShadow, MaskMode, MaskSpec, Rect, Transform2D};
use crate::paint::DrawCommand;

pub(super) struct MultiShadowSpec<'a> {
    pub(super) inner: &'a [DrawCommand],
    pub(super) opacity: f32,
    pub(super) blur_radius: f32,
    pub(super) blend_mode: BlendMode,
    pub(super) mask: &'a MaskSpec,
    pub(super) mask_mode: MaskMode,
    pub(super) mask_rect: Rect,
    pub(super) drop_shadows: &'a [DropShadow],
    pub(super) clip_rect: Option<Rect>,
    pub(super) clip_radii: Option<(Rect, CornerRadii)>,
    pub(super) transform: Transform2D,
}

pub(super) fn find_matching_end_layer(cmds: &[DrawCommand], start: usize) -> usize {
    let mut depth = 0usize;
    for (idx, cmd) in cmds.iter().enumerate().skip(start) {
        match cmd {
            DrawCommand::BeginLayer {
                ..
            } => depth += 1,
            DrawCommand::EndLayer => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return idx;
                }
            }
            _ => {}
        }
    }
    cmds.len().saturating_sub(1)
}

#[allow(clippy::too_many_arguments)]
fn replay_inner_layer(
    gpu: &mut GpuRenderer,
    spec: &MultiShadowSpec<'_>,
    scale: f32,
    viewport: Rect,
    fallback_clear: Option<Color>,
    scene: &mut Scene,
    clear: &mut Color,
    current_transform: &mut Affine,
) {
    let mut stack = Vec::new();
    encode_layer_begin(
        scene,
        1.0,
        spec.blur_radius,
        BlendMode::Normal,
        spec.mask,
        spec.mask_mode,
        spec.mask_rect,
        &[],
        None,
        spec.clip_radii,
        Transform2D::IDENTITY,
        current_transform,
        &mut stack,
    );
    encode_commands(
        gpu,
        spec.inner,
        scale,
        viewport,
        fallback_clear,
        scene,
        clear,
        current_transform,
        &mut stack,
    );
    while !stack.is_empty() {
        encode_layer_end(scene, current_transform, &mut stack);
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn encode_multi_shadow(
    gpu: &mut GpuRenderer,
    spec: &MultiShadowSpec<'_>,
    scale: f32,
    viewport: Rect,
    fallback_clear: Option<Color>,
    scene: &mut Scene,
    clear: &mut Color,
    current_transform: &mut Affine,
) {
    // Replay each `DropShadowOnly` independently so shadow #2 casts from the source, not #1.
    let prev_transform = *current_transform;
    if let Some(cr) = spec.clip_rect {
        scene.push_clip_rect(&to_kurbo_rect(cr));
    }
    if !spec.transform.is_identity() {
        *current_transform *= transform_to_affine(spec.transform, spec.mask_rect);
        scene.set_transform(*current_transform);
    }
    let op = (spec.opacity < 0.999).then_some(spec.opacity.clamp(0.0, 1.0));
    let blend = to_peniko_blend(spec.blend_mode);
    let has_group = op.is_some() || blend.is_some();
    if has_group {
        scene.push_layer(None, blend, op, None, None);
    }
    let base_transform = *current_transform;
    for ds in spec.drop_shadows {
        if ds.color.a <= 0.0 {
            continue;
        }
        let filter = Filter::from_primitive(FilterPrimitive::DropShadowOnly {
            dx: ds.offset_x,
            dy: ds.offset_y,
            std_deviation: ds.blur.max(0.0) * 0.5,
            color: to_alpha_color(ds.color),
            edge_mode: EdgeMode::None,
        });
        scene.push_layer(None, None, None, None, Some(filter));
        let mut scratch_clear = *clear;
        replay_inner_layer(
            gpu,
            spec,
            scale,
            viewport,
            fallback_clear,
            scene,
            &mut scratch_clear,
            current_transform,
        );
        *current_transform = base_transform;
        scene.set_transform(*current_transform);
        scene.pop_layer();
    }
    replay_inner_layer(gpu, spec, scale, viewport, fallback_clear, scene, clear, current_transform);
    if has_group {
        scene.pop_layer();
    }
    *current_transform = prev_transform;
    scene.set_transform(*current_transform);
    if spec.clip_rect.is_some() {
        scene.pop_clip();
    }
}
