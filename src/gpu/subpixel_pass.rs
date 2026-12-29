//! Orchestration helper bridging `parley` + `RgbSubpixelMask` to `SubpixelTextPass`.

use vello_gpu::Scene;
use vello_gpu::kurbo::{Affine, Point};

use super::display_list_gpu_backdrop_pass::{flush_chunk_to, gpu_err};
use super::display_list_gpu_helpers::to_kurbo_rect;
use super::display_list_gpu_text::{emit_text_decorations, text_offsets, with_clip};
use super::pooled_pass::PassCtx;
use super::pooled_shadow::render_linear_text_shadows;
use super::renderer::GpuRenderer;
use super::subpixel_cache::SubpixelCacheKey;
use super::text_cache::CachedLineSpan;
use crate::error::Result;
use crate::ir::{Color, Rect, TextStyle};
use crate::layout::text::{TextDirection, resolve_text_layout};
use crate::paint::rasterize_rgb_subpixel_mask;

#[allow(clippy::too_many_arguments)]
pub(super) fn render_subpixel_text(
    gpu: &mut GpuRenderer,
    ctx: &PassCtx,
    dst_tex: &wgpu::Texture,
    dst_view: &wgpu::TextureView,
    bounds: Rect,
    text: &str,
    style: &TextStyle,
    clip: Option<Rect>,
    xf: Affine,
    depth: usize,
) -> Result<()> {
    if !style.shadows.is_empty() {
        render_linear_text_shadows(gpu, ctx, dst_view, bounds, text, style, clip, xf, depth)?;
    }
    let key = SubpixelCacheKey::new(text, style, bounds, ctx.scale);
    let fg_gen = gpu.frame_gen;
    let hit = gpu
        .backdrop
        .as_mut()
        .is_some_and(|s| s.subpixel_cache.get(&key, fg_gen).is_some());
    if !hit {
        cache_subpixel_entry(gpu, ctx, key.clone(), bounds, text, style);
    }
    let Some(entry) = gpu.backdrop.as_mut().and_then(|s| s.subpixel_cache.get(&key, fg_gen)) else {
        return Ok(());
    };
    let (mask_view, mw, mh, manual_x, manual_y, spans) = (
        entry.view.clone(),
        entry.width,
        entry.height,
        entry.manual_x,
        entry.manual_y,
        (style.decoration_line != 0).then(|| entry.spans.clone()),
    );
    let (ox, oy, inv_xf, [c0, r0, sw, sh]) =
        compute_subpixel_scissor(bounds, mw, mh, ctx, clip, xf);
    if sw == 0 || sh == 0 {
        return Ok(());
    }
    let cache = gpu.pipeline_cache.as_ref();
    let scratch = gpu.backdrop.as_mut().ok_or_else(|| gpu_err("backdrop scratch missing"))?;
    let (copy_tex, copy_view) = scratch.ensure_copy_size(&gpu.device, sw, sh, fg_gen);
    scratch.ensure_subpixel(&gpu.device, cache, fg_gen);
    let mut enc = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("rsswind-subpixel"),
    });
    super::rt_pool::copy_tex_region(&mut enc, dst_tex, &copy_tex, [c0, r0], [sw, sh]);
    let sp = scratch.subpixel.as_ref().ok_or_else(|| gpu_err("subpixel pass missing"))?;
    sp.run(
        &gpu.device,
        &gpu.queue,
        &mut enc,
        &copy_view,
        dst_view,
        &mask_view,
        [mw, mh],
        ox,
        oy,
        style.color,
        inv_xf,
        [c0, r0, sw, sh],
    );
    gpu.queue.submit([enc.finish()]);
    if let Some(sp_lines) = spans {
        flush_decorations(
            gpu, ctx, dst_view, bounds, manual_x, manual_y, style, &sp_lines, clip, xf,
        )?;
    }
    Ok(())
}

fn cache_subpixel_entry(
    gpu: &mut GpuRenderer,
    ctx: &PassCtx,
    key: SubpixelCacheKey,
    bounds: Rect,
    text: &str,
    style: &TextStyle,
) {
    let dir = detect_bidi_dir(text);
    let layout = resolve_text_layout(
        &mut gpu.font_ctx,
        &mut gpu.layout_ctx,
        text,
        style,
        bounds,
        dir,
        ctx.scale,
    );
    let inv = 1.0 / ctx.scale;
    let (lw, lh, lc) = (layout.width() * inv, layout.height() * inv, layout.lines().count());
    let (manual_x, manual_y) = text_offsets(bounds, style, lw, lh, lc);
    let line_offsets = vec![(manual_x * ctx.scale, manual_y * ctx.scale); lc];
    let spans = layout
        .lines()
        .map(|l| {
            let m = l.metrics();
            let fm = l.runs().next().map(|r| *r.font_metrics());
            CachedLineSpan {
                x0: m.offset * inv,
                x1: (m.offset + m.advance) * inv,
                baseline: m.baseline * inv,
                line_h: m.line_height.max(style.font_size * ctx.scale) * inv,
                underline_size: fm.map_or(0.0, |fm| fm.underline_size * inv),
                underline_offset: fm.map_or(0.0, |fm| -fm.underline_offset * inv),
            }
        })
        .collect();
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let (mw, mh) = (
        (bounds.width * ctx.scale).ceil().clamp(1.0, f32::from(ctx.width)) as u16,
        (bounds.height * ctx.scale).ceil().clamp(1.0, f32::from(ctx.height)) as u16,
    );
    let mask = rasterize_rgb_subpixel_mask(&layout, mw, mh, ctx.scale, true, &line_offsets);
    if let Some(s) = gpu.backdrop.as_mut() {
        let _ = s.subpixel_cache.insert_mask(
            &gpu.device,
            &gpu.queue,
            key,
            &mask,
            manual_x,
            manual_y,
            spans,
            gpu.frame_gen,
        );
    }
}

fn detect_bidi_dir(text: &str) -> TextDirection {
    let first = text.chars().find(|&c| c.is_alphabetic());
    if let Some(c) = first
        && matches!(c as u32, 0x0590..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF)
    {
        return TextDirection::Rtl;
    }
    TextDirection::Auto
}

#[allow(clippy::too_many_arguments)]
fn flush_decorations(
    gpu: &mut GpuRenderer,
    ctx: &PassCtx,
    dst_view: &wgpu::TextureView,
    bounds: Rect,
    ox: f32,
    oy: f32,
    style: &TextStyle,
    spans: &[CachedLineSpan],
    clip: Option<Rect>,
    xf: Affine,
) -> Result<()> {
    let mut deco = Scene::new(ctx.width, ctx.height);
    deco.set_transform(xf);
    with_clip(&mut deco, clip, |s| {
        s.push_clip_rect(&to_kurbo_rect(bounds));
        emit_text_decorations(s, bounds, ox, oy, style, spans, xf, None);
        s.pop_clip();
    });
    flush_chunk_to(gpu, &deco, dst_view, Color::TRANSPARENT, false)
}

fn compute_subpixel_scissor(
    bounds: Rect,
    mw: u32,
    mh: u32,
    ctx: &PassCtx,
    clip: Option<Rect>,
    xf: Affine,
) -> (i32, i32, Option<[f32; 6]>, [u32; 4]) {
    let coeffs = xf.as_coeffs();
    let is_rot_or_skew = coeffs[1].abs() > 1e-4 || coeffs[2].abs() > 1e-4;
    let map = xf
        * Affine::translate((f64::from(bounds.x), f64::from(bounds.y)))
        * Affine::scale(1.0 / f64::from(ctx.scale));
    let (mut lx0, mut ly0, mut lx1, mut ly1) =
        (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for p in [
        map * Point::new(0.0, 0.0),
        map * Point::new(f64::from(mw), 0.0),
        map * Point::new(0.0, f64::from(mh)),
        map * Point::new(f64::from(mw), f64::from(mh)),
    ] {
        lx0 = lx0.min(p.x);
        ly0 = ly0.min(p.y);
        lx1 = lx1.max(p.x);
        ly1 = ly1.max(p.y);
    }
    let pt = xf * Point::new(f64::from(bounds.x), f64::from(bounds.y));
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let (ox, oy, mut c0, mut r0, mut c1, mut r1) = (
        pt.x.round() as i32,
        pt.y.round() as i32,
        lx0.floor().max(0.0) as u32,
        ly0.floor().max(0.0) as u32,
        lx1.ceil().max(0.0).min(f64::from(ctx.width)) as u32,
        ly1.ceil().max(0.0).min(f64::from(ctx.height)) as u32,
    );
    let inv_xf = is_rot_or_skew.then(|| {
        let ic = map.inverse().as_coeffs();
        #[allow(clippy::cast_possible_truncation)]
        [ic[0] as f32, ic[1] as f32, ic[2] as f32, ic[3] as f32, ic[4] as f32, ic[5] as f32]
    });
    if let Some(cr) = clip {
        let (x0, y0) = (f64::from(cr.x), f64::from(cr.y));
        let (x1, y1) = (f64::from(cr.x + cr.width), f64::from(cr.y + cr.height));
        let pts = [
            xf * Point::new(x0, y0),
            xf * Point::new(x1, y0),
            xf * Point::new(x0, y1),
            xf * Point::new(x1, y1),
        ];
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        {
            c0 = c0
                .max(pts.iter().map(|p| p.x).fold(f64::INFINITY, f64::min).floor().max(0.0) as u32);
            r0 = r0
                .max(pts.iter().map(|p| p.y).fold(f64::INFINITY, f64::min).floor().max(0.0) as u32);
            c1 = c1
                .min(pts.iter().map(|p| p.x).fold(f64::NEG_INFINITY, f64::max).ceil().max(0.0)
                    as u32);
            r1 = r1
                .min(pts.iter().map(|p| p.y).fold(f64::NEG_INFINITY, f64::max).ceil().max(0.0)
                    as u32);
        }
    }
    (ox, oy, inv_xf, [c0, r0, c1.saturating_sub(c0), r1.saturating_sub(r0)])
}
