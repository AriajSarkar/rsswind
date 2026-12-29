//! Scene-wrapping and simple-layer flush helpers extracted from `pooled_layer.rs`.

use vello_gpu::Scene;
use vello_gpu::kurbo::Affine;

use super::display_list_gpu_backdrop_pass::flush_chunk_to;
use super::pooled_pass::PassCtx;
use super::renderer::GpuRenderer;
use crate::error::Result;
use crate::ir::{
    BgRepeat, BgSize, BlendMode, Color, CornerRadii, DropShadow, FilterOps, MaskComposite,
    MaskMode, MaskSpec, Rect, Transform2D,
};
use crate::paint::DrawCommand;

pub(super) fn render_simple_layer_to(
    gpu: &mut GpuRenderer,
    ctx: &PassCtx,
    cmds: &[DrawCommand],
    dst_view: &wgpu::TextureView,
    initial_xf: Affine,
) -> Result<()> {
    let mut scene = Scene::new(ctx.width, ctx.height);
    let mut xf = initial_xf;
    scene.set_transform(xf);
    let mut clear = Color::TRANSPARENT;
    let mut stack = Vec::new();
    super::display_list_gpu_encode::encode_commands(
        gpu,
        cmds,
        ctx.scale,
        ctx.vp,
        ctx.fallback_clear,
        &mut scene,
        &mut clear,
        &mut xf,
        &mut stack,
    );
    while let Some(frame) = stack.pop() {
        for _ in 0..frame.pushed_layers {
            scene.pop_layer();
        }
        for _ in 0..frame.pushed_clips {
            scene.pop_clip();
        }
    }
    flush_chunk_to(gpu, &scene, dst_view, clear, true)
}

pub(super) fn wrap_inner_clip_or_alpha(
    inner: &[DrawCommand],
    mask: &MaskSpec,
    mask_mode: MaskMode,
    mask_rect: Rect,
    clip_radii: Option<(Rect, CornerRadii)>,
) -> Vec<DrawCommand> {
    let apply_alpha = mask_mode == MaskMode::Alpha && !matches!(mask, MaskSpec::None);
    if !apply_alpha && clip_radii.is_none() {
        return inner.to_vec();
    }
    wrap_inner_simple(inner, mask, mask_mode, mask_rect, &[], clip_radii)
}

pub(super) fn wrap_inner_simple(
    inner: &[DrawCommand],
    mask: &MaskSpec,
    mask_mode: MaskMode,
    mask_rect: Rect,
    drop_shadows: &[DropShadow],
    clip_radii: Option<(Rect, CornerRadii)>,
) -> Vec<DrawCommand> {
    let apply_alpha = mask_mode == MaskMode::Alpha && !matches!(mask, MaskSpec::None);
    if drop_shadows.is_empty() && clip_radii.is_none() && !apply_alpha {
        return inner.to_vec();
    }
    let mut out = Vec::with_capacity(inner.len() + 2);
    out.push(DrawCommand::BeginLayer {
        opacity: 1.0,
        blur_radius: 0.0,
        filters: FilterOps::default(),
        blend_mode: BlendMode::Normal,
        mask: if apply_alpha {
            mask.clone()
        } else {
            MaskSpec::None
        },
        mask_mode: MaskMode::Alpha,
        mask_rect,
        drop_shadows: drop_shadows.to_vec(),
        mask_size: BgSize::Auto,
        mask_position: [0.5, 0.5],
        mask_repeat: BgRepeat::NoRepeat,
        mask_composite: MaskComposite::Add,
        clip_rect: None,
        clip_radii,
        transform: Transform2D::IDENTITY,
    });
    out.extend_from_slice(inner);
    out.push(DrawCommand::EndLayer);
    out
}

#[allow(clippy::too_many_arguments)]
pub(super) fn blur_slot_and_composite(
    gpu: &mut GpuRenderer,
    ctx: &PassCtx,
    scene: &Scene,
    parent_view: &wgpu::TextureView,
    parent_xf: Affine,
    clip_rect: Option<Rect>,
    sigma_px: f32,
    depth: usize,
) -> Result<()> {
    use super::display_list_gpu_backdrop_pass::{BACKDROP_TEXTURE_ID, gpu_err};
    use super::pooled_composite::{CompTarget, composite_pooled_target};
    let (_, slot_view) = gpu
        .backdrop
        .as_mut()
        .ok_or_else(|| gpu_err("backdrop scratch missing"))?
        .rt_pool
        .ensure_slot(&gpu.device, depth, gpu.frame_gen)
        .ok_or_else(|| gpu_err("RT pool exhausted"))?;
    flush_chunk_to(gpu, scene, &slot_view, Color::TRANSPARENT, true)?;
    super::pooled_layer::run_outer_linear_blur(gpu, ctx, &slot_view, sigma_px)?;
    let mut bindings = vello_gpu::TextureBindings::new();
    bindings.insert(BACKDROP_TEXTURE_ID, slot_view);
    let dst = CompTarget {
        parent_view,
        parent_xf,
        clip_rect,
        opacity: 1.0,
        blend_mode: BlendMode::Normal,
    };
    composite_pooled_target(gpu, ctx, &dst, false, None, &bindings)
}
