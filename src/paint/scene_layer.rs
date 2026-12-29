//! Offscreen layer state, budget enforcement, filtering, and compositing for [`super::scene`].

use crate::error::{Result, RsswindError};
use crate::ir::{
    BgSize, BlendMode, CornerRadii, DropShadow, FilterOps, MaskMode, MaskSpec, Rect, Transform2D,
};

use super::display_list::DrawCommand;
use super::effects::apply_mask_to_layer_ex;
use super::filter::{apply_filter_ops_rgba, merge_filter_ops, scale_filter_ops};
use super::mask::MaskGeometry;
use super::scene::{MAX_LAYER_BUDGET_BYTES, MAX_LAYER_DEPTH};
use super::scene_draw::{scale_radii, scale_rect, scale_transform};
use super::shadow::paint_drop_shadow;
use super::transform::{clip_layer_rounded_in_place, composite_layer_transformed_blended};

pub(super) struct LayerState {
    pub(super) buf: Vec<u8>,
    pub(super) origin_x: u32,
    pub(super) origin_y: u32,
    pub(super) buf_w: u32,
    pub(super) buf_h: u32,
    pub(super) alloc_bytes: usize,
    opacity: f32,
    filters: FilterOps,
    blend_mode: BlendMode,
    mask: MaskSpec,
    mask_mode: MaskMode,
    mask_rect: Rect,
    mask_geom: MaskGeometry,
    drop_shadows: Vec<DropShadow>,
    clip_rect: Option<Rect>,
    clip_radii: Option<(Rect, CornerRadii)>,
    pub(super) transform: Transform2D,
}

pub(super) fn push_layer_state(
    stack: &mut Vec<LayerState>,
    width: u32,
    height: u32,
    frame_bytes: usize,
    scale: f32,
    cmd: &DrawCommand,
) -> Result<()> {
    let lb = super::scene_layer_bbox::LayerBounds {
        ox: 0,
        oy: 0,
        w: width,
        h: height,
    };
    let in_use = stack.len().saturating_add(1).saturating_mul(frame_bytes);
    let _ = push_layer_state_tight(stack, width, height, in_use, lb, scale, cmd)?;
    Ok(())
}

pub(super) fn push_layer_state_tight(
    stack: &mut Vec<LayerState>,
    width: u32,
    height: u32,
    current_bytes: usize,
    lb: super::scene_layer_bbox::LayerBounds,
    scale: f32,
    cmd: &DrawCommand,
) -> Result<usize> {
    let DrawCommand::BeginLayer {
        opacity,
        blur_radius,
        filters,
        blend_mode,
        mask,
        mask_mode,
        mask_rect,
        mask_size,
        mask_position,
        mask_repeat,
        mask_composite,
        drop_shadows,
        clip_rect,
        clip_radii,
        transform,
    } = cmd
    else {
        return Ok(0);
    };
    let Some(layer_bytes) = lb.bytes() else {
        return Err(RsswindError::InvalidCanvasSize {
            width,
            height,
        });
    };
    let next_depth = stack.len().saturating_add(1);
    let total_bytes = current_bytes.checked_add(layer_bytes);
    if next_depth > MAX_LAYER_DEPTH || total_bytes.is_none_or(|b| b > MAX_LAYER_BUDGET_BYTES) {
        return Err(RsswindError::InvalidCanvasSize {
            width,
            height,
        });
    }
    let Some(buf) = try_zero_buf(layer_bytes) else {
        return Err(RsswindError::InvalidCanvasSize {
            width,
            height,
        });
    };
    let scaled_shadows: Vec<DropShadow> = drop_shadows
        .iter()
        .map(|ds| DropShadow {
            offset_x: ds.offset_x * scale,
            offset_y: ds.offset_y * scale,
            blur: ds.blur * scale,
            color: ds.color,
        })
        .collect();
    let scaled_mask_size = match *mask_size {
        BgSize::Px(mw, mh) => BgSize::Px(mw.map(|v| v * scale), mh.map(|v| v * scale)),
        other => other,
    };
    stack.push(LayerState {
        buf,
        origin_x: lb.ox,
        origin_y: lb.oy,
        buf_w: lb.w,
        buf_h: lb.h,
        alloc_bytes: layer_bytes,
        opacity: *opacity,
        filters: scale_filter_ops(merge_filter_ops(*blur_radius, *filters), scale),
        blend_mode: *blend_mode,
        mask: mask.clone(),
        mask_mode: *mask_mode,
        mask_rect: scale_rect(*mask_rect, scale),
        mask_geom: MaskGeometry {
            size: scaled_mask_size,
            position: *mask_position,
            repeat: *mask_repeat,
            composite: *mask_composite,
        },
        drop_shadows: scaled_shadows,
        clip_rect: clip_rect.map(|c| scale_rect(c, scale)),
        clip_radii: clip_radii.map(|(r, rad)| (scale_rect(r, scale), scale_radii(rad, scale))),
        transform: scale_transform(*transform, scale),
    });
    Ok(layer_bytes)
}

fn shift_rect(r: Rect, dx: f32, dy: f32) -> Rect {
    Rect {
        x: r.x - dx,
        y: r.y - dy,
        ..r
    }
}

pub(super) fn pop_layer_state(
    stack: &mut Vec<LayerState>,
    root_buf: &mut [u8],
    width: u32,
    height: u32,
    frame_bytes: usize,
) {
    let Some(mut layer) = stack.pop() else {
        return;
    };
    let (lw, lh) = (layer.buf_w, layer.buf_h);
    let lb = super::scene_layer_bbox::LayerBounds {
        ox: layer.origin_x,
        oy: layer.origin_y,
        w: lw,
        h: lh,
    };
    #[allow(clippy::cast_precision_loss)]
    let (lox, loy) = (layer.origin_x as f32, layer.origin_y as f32);
    apply_filter_ops_rgba(&mut layer.buf, lw, lh, layer.filters);
    apply_mask_to_layer_ex(
        &mut layer.buf,
        lw,
        lh,
        &layer.mask,
        layer.mask_mode,
        shift_rect(layer.mask_rect, lox, loy),
        layer.mask_geom,
    );
    if let Some((cr, rad)) = layer.clip_radii {
        clip_layer_rounded_in_place(&mut layer.buf, lw, lh, shift_rect(cr, lox, loy), rad);
    }
    let (dst_w, dst_h, dst_left, dst_top) = match stack.last() {
        Some(parent) => (parent.buf_w, parent.buf_h, parent.origin_x, parent.origin_y),
        None => (width, height, 0, 0),
    };
    let dst = stack.last_mut().map_or(root_buf, |l| &mut l.buf);
    if !lb.is_full(width, height) || dst_left != 0 || dst_top != 0 {
        pop_tight_layer(&layer, dst, dst_w, dst_h, dst_left, dst_top);
        return;
    }
    let comp = |d: &mut [u8], s: &[u8]| {
        composite_layer_transformed_blended(
            d,
            s,
            width,
            height,
            layer.opacity,
            layer.clip_rect,
            None,
            layer.transform,
            layer.mask_rect,
            layer.blend_mode,
        );
    };
    let is_identity = layer.transform.is_identity();
    for ds in &layer.drop_shadows {
        if is_identity {
            paint_drop_shadow(dst, width, height, 0, 0, &layer.buf, width, height, *ds);
        } else if let Some(mut sbuf) = try_zero_buf(frame_bytes) {
            paint_drop_shadow(&mut sbuf, width, height, 0, 0, &layer.buf, width, height, *ds);
            comp(dst, &sbuf);
        }
    }
    comp(dst, &layer.buf);
}

fn pop_tight_layer(
    layer: &LayerState,
    dst: &mut [u8],
    dst_w: u32,
    dst_h: u32,
    dst_left: u32,
    dst_top: u32,
) {
    let rel_left = layer.origin_x.cast_signed() - dst_left.cast_signed();
    let rel_top = layer.origin_y.cast_signed() - dst_top.cast_signed();
    for ds in &layer.drop_shadows {
        paint_drop_shadow(
            dst,
            dst_w,
            dst_h,
            rel_left,
            rel_top,
            &layer.buf,
            layer.buf_w,
            layer.buf_h,
            *ds,
        );
    }
    #[allow(clippy::cast_precision_loss)]
    let (dl, dt) = (dst_left as f32, dst_top as f32);
    let rel_clip = layer.clip_rect.map(|c| shift_rect(c, dl, dt));
    let rel_radii = layer.clip_radii.map(|(r, rad)| (shift_rect(r, dl, dt), rad));
    if rel_left >= 0 && rel_top >= 0 {
        let rel_lb = super::scene_layer_bbox::LayerBounds {
            ox: rel_left.cast_unsigned(),
            oy: rel_top.cast_unsigned(),
            w: layer.buf_w,
            h: layer.buf_h,
        };
        super::scene_layer_bbox::blit_tight_layer(
            dst,
            dst_w,
            dst_h,
            &layer.buf,
            rel_lb,
            layer.opacity,
            rel_clip,
            rel_radii,
        );
    }
}

fn try_zero_buf(len: usize) -> Option<Vec<u8>> {
    let mut buf = Vec::new();
    buf.try_reserve_exact(len).ok()?;
    buf.resize(len, 0_u8);
    Some(buf)
}
