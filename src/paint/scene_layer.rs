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
        return Ok(());
    };
    let next_depth = stack.len().saturating_add(1);
    let total_bytes = next_depth.saturating_add(1).checked_mul(frame_bytes);
    if next_depth > MAX_LAYER_DEPTH || total_bytes.is_none_or(|b| b > MAX_LAYER_BUDGET_BYTES) {
        return Err(RsswindError::InvalidCanvasSize {
            width,
            height,
        });
    }
    let Some(buf) = try_zero_buf(frame_bytes) else {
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
    Ok(())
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
    apply_filter_ops_rgba(&mut layer.buf, width, height, layer.filters);
    apply_mask_to_layer_ex(
        &mut layer.buf,
        width,
        height,
        &layer.mask,
        layer.mask_mode,
        layer.mask_rect,
        layer.mask_geom,
    );
    if let Some((cr, rad)) = layer.clip_radii {
        clip_layer_rounded_in_place(&mut layer.buf, width, height, cr, rad);
    }
    let dst = stack.last_mut().map_or(root_buf, |l| &mut l.buf);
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

fn try_zero_buf(len: usize) -> Option<Vec<u8>> {
    let mut buf = Vec::new();
    buf.try_reserve_exact(len).ok()?;
    buf.resize(len, 0_u8);
    Some(buf)
}
