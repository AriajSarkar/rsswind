//! Pooled linear-light shadow & LCD subpixel text dispatch helpers.

use vello_gpu::kurbo::Affine;
use vello_gpu::{Scene, TextureBindings};

use super::display_list_gpu_backdrop_pass::{BACKDROP_TEXTURE_ID, flush_chunk_to, gpu_err};
use super::display_list_gpu_helpers::{is_wgsl_blend_mode, rounded_path, to_alpha_color};
use super::display_list_gpu_text::{
    emit_cached_glyph_runs, encode_text_run, text_offsets, with_clip,
};
use super::pooled_composite::{CompTarget, composite_pooled_target};
use super::pooled_layer::run_outer_linear_blur;
use super::pooled_pass::PassCtx;
use super::renderer::GpuRenderer;
use crate::error::Result;
use crate::ir::{
    BlendMode, BoxShadow, Color, CornerRadii, DropShadow, FilterOps, MaskMode, MaskSpec, Rect,
    TextAaMode, TextStyle,
};
use crate::paint::DrawCommand;

pub(super) fn is_luma_grad(mask: &MaskSpec, mode: MaskMode) -> bool {
    mode == MaskMode::Luminance
        && matches!(
            mask,
            MaskSpec::LinearGradient(_) | MaskSpec::RadialGradient(_) | MaskSpec::ConicGradient(_)
        )
}

pub(super) fn has_blurred_shadow(shadows: &[DropShadow]) -> bool {
    shadows.iter().any(|d| d.color.a > 0.0 && d.blur > 0.05)
}

pub(super) fn needs_pooled_pass(commands: &[DrawCommand]) -> bool {
    commands.iter().any(|cmd| match cmd {
        DrawCommand::BackdropBlur {
            blur_radius,
            filters,
            rect,
            ..
        } => {
            (blur_radius.max(filters.blur) * 0.5 > 0.05 || filters.has_color_matrix())
                && rect.width > 0.0
                && rect.height > 0.0
        }
        DrawCommand::BeginLayer {
            blur_radius,
            filters,
            blend_mode,
            mask,
            mask_mode,
            drop_shadows,
            ..
        } => {
            *blur_radius > 0.05
                || filters.blur > 0.05
                || filters.has_color_matrix()
                || is_wgsl_blend_mode(*blend_mode)
                || has_blurred_shadow(drop_shadows)
                || is_luma_grad(mask, *mask_mode)
        }
        DrawCommand::BoxShadow {
            radii,
            shadow,
            ..
        } => {
            !shadow.inset
                && shadow.blur > 0.05
                && !super::display_list_gpu_effects::is_uniform_radii(*radii)
        }
        DrawCommand::TextRun {
            aa_mode,
            text,
            bounds,
            style,
            ..
        } => {
            !text.is_empty()
                && bounds.width > 0.0
                && bounds.height > 0.0
                && (*aa_mode == TextAaMode::LcdSubpixelOpaque
                    || style.shadows.iter().any(|s| s.color.a > 0.0 && s.blur > 0.05))
        }
        _ => false,
    })
}

pub(super) fn layer_needs_pool(
    begin: &DrawCommand,
    blur_radius: f32,
    filters: &FilterOps,
    mask: &MaskSpec,
    mask_mode: MaskMode,
    slice: &[DrawCommand],
) -> bool {
    let has_lcd = slice.iter().any(|c| {
        matches!(
            c,
            DrawCommand::TextRun {
                aa_mode: TextAaMode::LcdSubpixelOpaque,
                ..
            }
        )
    });
    let has_bd = slice.iter().any(|c| matches!(c, DrawCommand::BackdropBlur { .. }));
    let is_clip_only = matches!(
        begin,
        DrawCommand::BeginLayer {
            opacity, blend_mode: BlendMode::Normal, mask: MaskSpec::None, drop_shadows,
            clip_radii: None, transform, ..
        } if *opacity >= 0.999 && drop_shadows.is_empty() && transform.is_identity()
    );
    let has_blur_ds = matches!(
        begin,
        DrawCommand::BeginLayer { drop_shadows, .. } if has_blurred_shadow(drop_shadows)
    );
    let has_wgsl_blend = matches!(
        begin,
        DrawCommand::BeginLayer { blend_mode, .. } if is_wgsl_blend_mode(*blend_mode)
    );
    blur_radius > 0.05
        || filters.has_color_matrix()
        || has_wgsl_blend
        || has_blur_ds
        || is_luma_grad(mask, mask_mode)
        || has_lcd
        || (has_bd && !is_clip_only)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_text_cmd_pooled(
    gpu: &mut GpuRenderer,
    ctx: &PassCtx,
    dst_tex: &wgpu::Texture,
    dst_view: &wgpu::TextureView,
    bounds: Rect,
    text: &str,
    style: &TextStyle,
    aa_mode: TextAaMode,
    clip: Option<Rect>,
    xf: Affine,
    depth: usize,
) -> Result<()> {
    if aa_mode == TextAaMode::LcdSubpixelOpaque {
        return super::subpixel_pass::render_subpixel_text(
            gpu, ctx, dst_tex, dst_view, bounds, text, style, clip, xf, depth,
        );
    }
    render_linear_text_shadows(gpu, ctx, dst_view, bounds, text, style, clip, xf, depth)?;
    let mut fg = style.clone();
    fg.shadows.clear();
    let mut fg_scene = Scene::new(ctx.width, ctx.height);
    fg_scene.set_transform(xf);
    with_clip(&mut fg_scene, clip, |s| {
        encode_text_run(
            s,
            &mut gpu.resources,
            &mut gpu.font_ctx,
            &mut gpu.layout_ctx,
            &mut gpu.text_cache,
            bounds,
            text,
            &fg,
            0.0,
            ctx.scale,
            xf,
        );
    });
    flush_chunk_to(gpu, &fg_scene, dst_view, Color::TRANSPARENT, false)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_linear_text_shadows(
    gpu: &mut GpuRenderer,
    ctx: &PassCtx,
    parent_view: &wgpu::TextureView,
    bounds: Rect,
    text: &str,
    style: &TextStyle,
    clip: Option<Rect>,
    xf: Affine,
    depth: usize,
) -> Result<()> {
    let Some(cached) = gpu.text_cache.get_or_shape(
        &mut gpu.font_ctx,
        &mut gpu.layout_ctx,
        text,
        style,
        bounds,
        ctx.scale,
    ) else {
        return Ok(());
    };
    let (ox, oy) = text_offsets(bounds, style, cached.layout_w, cached.layout_h, cached.line_count);
    let inv = 1.0 / cached.eff_scale;
    let eff_clip = clip.or(Some(bounds));
    for sh in style.shadows.iter().rev() {
        if sh.color.a <= 0.0 {
            continue;
        }
        let base =
            xf * Affine::translate((
                f64::from(bounds.x + ox + sh.offset_x),
                f64::from(bounds.y + oy + sh.offset_y),
            )) * Affine::scale(f64::from(inv));
        let sigma = sh.blur.max(0.0) * 0.5 * ctx.scale;
        let mut s = Scene::new(ctx.width, ctx.height);
        if sigma > 0.05 {
            s.set_transform(base);
            s.set_paint(to_alpha_color(sh.color));
            if let Some(c) = gpu.text_cache.get_or_shape(
                &mut gpu.font_ctx,
                &mut gpu.layout_ctx,
                text,
                style,
                bounds,
                ctx.scale,
            ) {
                emit_cached_glyph_runs(&mut s, &mut gpu.resources, &c.runs);
            }
            blur_slot_and_composite(gpu, ctx, &s, parent_view, xf, eff_clip, sigma, depth)?;
        } else {
            s.set_transform(xf);
            with_clip(&mut s, eff_clip, |ws| {
                ws.set_transform(base);
                ws.set_paint(to_alpha_color(sh.color));
                if let Some(c) = gpu.text_cache.get_or_shape(
                    &mut gpu.font_ctx,
                    &mut gpu.layout_ctx,
                    text,
                    style,
                    bounds,
                    ctx.scale,
                ) {
                    emit_cached_glyph_runs(ws, &mut gpu.resources, &c.runs);
                }
            });
            flush_chunk_to(gpu, &s, parent_view, Color::TRANSPARENT, false)?;
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_linear_box_shadow(
    gpu: &mut GpuRenderer,
    ctx: &PassCtx,
    parent_view: &wgpu::TextureView,
    rect: Rect,
    radii: CornerRadii,
    shadow: BoxShadow,
    clip: Option<Rect>,
    xf: Affine,
    depth: usize,
) -> Result<()> {
    let sr = Rect {
        x: rect.x + shadow.offset_x - shadow.spread,
        y: rect.y + shadow.offset_y - shadow.spread,
        width: (rect.width + shadow.spread * 2.0).max(0.0),
        height: (rect.height + shadow.spread * 2.0).max(0.0),
    };
    let mut s = Scene::new(ctx.width, ctx.height);
    s.set_transform(xf);
    s.set_paint(to_alpha_color(shadow.color));
    s.fill_path(&rounded_path(sr, radii));
    let sigma = shadow.blur.max(0.0) * 0.5 * ctx.scale;
    blur_slot_and_composite(gpu, ctx, &s, parent_view, xf, clip, sigma, depth)
}

#[allow(clippy::too_many_arguments)]
fn blur_slot_and_composite(
    gpu: &mut GpuRenderer,
    ctx: &PassCtx,
    scene: &Scene,
    parent_view: &wgpu::TextureView,
    parent_xf: Affine,
    clip_rect: Option<Rect>,
    sigma_px: f32,
    depth: usize,
) -> Result<()> {
    let (_, slot_view) = gpu
        .backdrop
        .as_mut()
        .ok_or_else(|| gpu_err("backdrop scratch missing"))?
        .rt_pool
        .ensure_slot(&gpu.device, depth)
        .ok_or_else(|| gpu_err("RT pool exhausted"))?;
    flush_chunk_to(gpu, scene, &slot_view, Color::TRANSPARENT, true)?;
    run_outer_linear_blur(gpu, ctx, &slot_view, sigma_px)?;
    let mut bindings = TextureBindings::new();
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
