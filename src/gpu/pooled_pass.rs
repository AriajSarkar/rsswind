//! Pooled-render-target dispatch loop for nested backdrops, color filters, luminance masks,
//! and true 3× horizontal RGB subpixel text compositing.

use vello_gpu::Scene;
use vello_gpu::kurbo::Affine;

use super::display_list_gpu_backdrop_pass::{apply_blur_pass, flush_chunk_to};
use super::display_list_gpu_encode::encode_command;
use super::display_list_gpu_helpers::to_kurbo_rect;
use super::display_list_gpu_shadow::find_matching_end_layer;
use super::pooled_layer::render_pooled_layer;
pub(super) use super::pooled_shadow::needs_pooled_pass;
use super::pooled_shadow::{layer_needs_pool, render_linear_box_shadow, render_text_cmd_pooled};
use super::renderer::GpuRenderer;
use super::rt_pool::MAX_RT_POOL_DEPTH;
use crate::error::Result;
use crate::ir::{Color, Rect, TextAaMode};
use crate::paint::DrawCommand;

pub(super) struct PassCtx {
    pub(super) width: u16,
    pub(super) height: u16,
    pub(super) scale: f32,
    pub(super) vp: Rect,
    pub(super) fallback_clear: Option<Color>,
}

/// Renders `cmds` directly into `dst_tex`/`dst_view`, allocating pooled targets (up to
/// `MAX_RT_POOL_DEPTH`) whenever a nested layer needs `BackdropBlur`, color-matrix `FilterOps`,
/// `mask-mode: luminance`, or LCD subpixel compositing.
#[allow(clippy::too_many_arguments)]
pub(super) fn render_slice_to(
    gpu: &mut GpuRenderer,
    ctx: &PassCtx,
    cmds: &[DrawCommand],
    dst_tex: &wgpu::Texture,
    dst_view: &wgpu::TextureView,
    initial_xf: Affine,
    initial_clear: Color,
    initial_first: bool,
    depth: usize,
) -> Result<()> {
    let mut scene = Scene::new(ctx.width, ctx.height);
    let (mut clear, mut xf, mut is_first) = (initial_clear, initial_xf, initial_first);
    scene.set_transform(xf);
    let mut idx = usize::from(super::display_list_gpu_effects::emit_clear_if_blended(
        cmds,
        &mut scene,
        ctx.vp,
        ctx.fallback_clear,
        &mut clear,
    ));
    let mut layer_stack: Vec<super::display_list_gpu_effects::LayerFrame> = Vec::new();
    while idx < cmds.len() {
        if let Some(next_idx) = try_pooled_cmd(
            gpu,
            ctx,
            cmds,
            idx,
            dst_tex,
            dst_view,
            xf,
            &mut scene,
            clear,
            &mut is_first,
            &mut layer_stack,
            depth,
        )? {
            idx = next_idx;
            continue;
        }
        encode_command(
            gpu,
            &cmds[idx],
            ctx.scale,
            ctx.vp,
            ctx.fallback_clear,
            &mut scene,
            &mut clear,
            &mut xf,
            &mut layer_stack,
        );
        idx += 1;
    }
    while let Some(frame) = layer_stack.pop() {
        for _ in 0..frame.pushed_layers {
            scene.pop_layer();
        }
        for _ in 0..frame.pushed_clips {
            scene.pop_clip();
        }
    }
    flush_chunk_to(gpu, &scene, dst_view, clear, is_first)
}

#[allow(clippy::too_many_arguments)]
fn flush_before_pooled(
    gpu: &mut GpuRenderer,
    scene: &mut Scene,
    dst_view: &wgpu::TextureView,
    clear: Color,
    is_first: &mut bool,
    active_clips: &[Rect],
) -> Result<()> {
    for _ in active_clips {
        scene.pop_clip();
    }
    flush_chunk_to(gpu, scene, dst_view, clear, *is_first)?;
    *is_first = false;
    Ok(())
}

fn fold_clips(active_clips: &[Rect], clip: Option<Rect>) -> Option<Rect> {
    active_clips.iter().copied().fold(clip, |acc, n| Some(intersect_rect(acc, n)))
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn try_pooled_cmd(
    gpu: &mut GpuRenderer,
    ctx: &PassCtx,
    cmds: &[DrawCommand],
    idx: usize,
    dst_tex: &wgpu::Texture,
    dst_view: &wgpu::TextureView,
    xf: Affine,
    scene: &mut Scene,
    clear: Color,
    is_first: &mut bool,
    layer_stack: &mut [super::display_list_gpu_effects::LayerFrame],
    depth: usize,
) -> Result<Option<usize>> {
    let clip_only = layer_stack.iter().all(|f| f.pushed_layers == 0 && f.is_identity_transform);
    let active_clips: Vec<Rect> = layer_stack.iter().filter_map(|f| f.clip_rect).collect();
    let restore = |s: &mut Scene| {
        s.reset();
        s.set_transform(xf);
        for &cr in &active_clips {
            s.push_clip_rect(&to_kurbo_rect(cr));
        }
    };
    let next_idx = match &cmds[idx] {
        DrawCommand::BackdropBlur {
            rect,
            radii,
            blur_radius,
            filters,
            clip,
        } if clip_only => {
            let m = fold_clips(&active_clips, *clip);
            flush_before_pooled(gpu, scene, dst_view, clear, is_first, &active_clips)?;
            apply_blur_pass(
                gpu,
                ctx.width,
                ctx.height,
                ctx.scale,
                *rect,
                *radii,
                *blur_radius,
                *filters,
                m,
                Some((dst_tex, dst_view)),
                xf,
            )?;
            idx + 1
        }
        DrawCommand::BeginLayer {
            blur_radius,
            filters,
            mask,
            mask_mode,
            ..
        } if clip_only && depth < MAX_RT_POOL_DEPTH => {
            let end = find_matching_end_layer(cmds, idx);
            let slice = &cmds[idx..=end];
            if !layer_needs_pool(
                &cmds[idx],
                (*blur_radius).max(filters.blur),
                filters,
                mask,
                *mask_mode,
                slice,
            ) {
                return Ok(None);
            }
            flush_before_pooled(gpu, scene, dst_view, clear, is_first, &active_clips)?;
            render_pooled_layer(gpu, ctx, slice, dst_view, xf, depth)?;
            end.saturating_add(1)
        }
        DrawCommand::BoxShadow {
            rect,
            radii,
            shadow,
            clip,
        } if clip_only
            && depth < MAX_RT_POOL_DEPTH
            && !shadow.inset
            && shadow.blur > 0.05
            && !super::display_list_gpu_effects::is_uniform_radii(*radii) =>
        {
            let m = fold_clips(&active_clips, *clip);
            flush_before_pooled(gpu, scene, dst_view, clear, is_first, &active_clips)?;
            render_linear_box_shadow(gpu, ctx, dst_view, *rect, *radii, *shadow, m, xf, depth)?;
            idx + 1
        }
        DrawCommand::TextRun {
            bounds,
            text,
            style,
            aa_mode,
            text_indent: _,
            clip,
        } if clip_only
            && depth < MAX_RT_POOL_DEPTH
            && !text.is_empty()
            && bounds.width > 0.0
            && bounds.height > 0.0
            && (*aa_mode == TextAaMode::LcdSubpixelOpaque
                || style.shadows.iter().any(|s| s.color.a > 0.0 && s.blur > 0.05)) =>
        {
            let m = fold_clips(&active_clips, *clip);
            flush_before_pooled(gpu, scene, dst_view, clear, is_first, &active_clips)?;
            render_text_cmd_pooled(
                gpu, ctx, dst_tex, dst_view, *bounds, text, style, *aa_mode, m, xf, depth,
            )?;
            idx + 1
        }
        DrawCommand::FillGradient {
            blend_mode,
            clip,
            ..
        }
        | DrawCommand::BackgroundImage {
            blend_mode,
            clip,
            ..
        } if clip_only
            && depth < MAX_RT_POOL_DEPTH
            && super::display_list_gpu_helpers::is_wgsl_blend_mode(*blend_mode) =>
        {
            flush_before_pooled(gpu, scene, dst_view, clear, is_first, &active_clips)?;
            let mut stripped = cmds[idx].clone();
            let bm = *blend_mode;
            match &mut stripped {
                DrawCommand::FillGradient {
                    blend_mode,
                    ..
                }
                | DrawCommand::BackgroundImage {
                    blend_mode,
                    ..
                } => {
                    *blend_mode = crate::ir::BlendMode::Normal;
                }
                _ => {}
            }
            let wrapped = [
                DrawCommand::BeginLayer {
                    opacity: 1.0,
                    blur_radius: 0.0,
                    filters: crate::ir::FilterOps::default(),
                    blend_mode: bm,
                    mask: crate::ir::MaskSpec::None,
                    mask_mode: crate::ir::MaskMode::Alpha,
                    mask_rect: ctx.vp,
                    mask_size: crate::ir::BgSize::Auto,
                    mask_position: [0.5, 0.5],
                    mask_repeat: crate::ir::BgRepeat::NoRepeat,
                    mask_composite: crate::ir::MaskComposite::Add,
                    drop_shadows: Vec::new(),
                    clip_rect: fold_clips(&active_clips, *clip),
                    clip_radii: None,
                    transform: crate::ir::Transform2D::IDENTITY,
                },
                stripped,
                DrawCommand::EndLayer,
            ];
            render_pooled_layer(gpu, ctx, &wrapped, dst_view, xf, depth)?;
            idx + 1
        }
        _ => return Ok(None),
    };
    restore(scene);
    Ok(Some(next_idx))
}

fn intersect_rect(acc: Option<Rect>, next: Rect) -> Rect {
    let Some(a) = acc else {
        return next;
    };
    let (x0, y0) = (a.x.max(next.x), a.y.max(next.y));
    let (x1, y1) =
        ((a.x + a.width).min(next.x + next.width), (a.y + a.height).min(next.y + next.height));
    Rect {
        x: x0,
        y: y0,
        width: (x1 - x0).max(0.0),
        height: (y1 - y0).max(0.0),
    }
}
