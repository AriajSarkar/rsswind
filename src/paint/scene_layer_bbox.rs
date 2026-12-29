//! Tight-bbox calculation for CPU offscreen `LayerState` buffers.

use crate::ir::{BlendMode, DropShadow, Rect, Transform2D};

use super::display_list::DrawCommand;
use super::display_list_cull::command_bounds;
pub(super) use super::scene_layer_shift::{blit_tight_layer, shift_command};

/// Integer physical-pixel sub-rectangle `[x, y, width, height]` inside a framebuffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct LayerBounds {
    pub(super) ox: u32,
    pub(super) oy: u32,
    pub(super) w: u32,
    pub(super) h: u32,
}

impl LayerBounds {
    pub(super) const fn bytes(self) -> Option<usize> {
        match (self.w as usize).checked_mul(self.h as usize) {
            Some(px) => px.checked_mul(4),
            None => None,
        }
    }

    pub(super) const fn is_full(self, fw: u32, fh: u32) -> bool {
        self.ox == 0 && self.oy == 0 && self.w == fw && self.h == fh
    }
}

/// Finds the matching `EndLayer` index for the `BeginLayer` at `start`.
pub(super) fn find_matching_end(cmds: &[DrawCommand], start: usize) -> usize {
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
    cmds.len()
}

/// Computes the tight physical-pixel bounding box covering all commands in `cmds[start..=end]`.
pub(super) fn compute_layer_bbox(
    cmds: &[DrawCommand],
    start: usize,
    end: usize,
    fw: u32,
    fh: u32,
    scale: f32,
) -> LayerBounds {
    let full = LayerBounds {
        ox: 0,
        oy: 0,
        w: fw,
        h: fh,
    };
    let Some(DrawCommand::BeginLayer {
        blur_radius,
        filters,
        blend_mode,
        mask_rect,
        drop_shadows,
        clip_rect,
        clip_radii,
        transform,
        ..
    }) = cmds.get(start)
    else {
        return full;
    };
    // Non-identity transforms or blend modes use full canvas coordinates for exact sampling.
    if !transform.is_identity() || *blend_mode != BlendMode::Normal {
        return full;
    }
    let slice_end = end.min(cmds.len());
    let Some((mut min_x, mut min_y, mut max_x, mut max_y)) =
        union_inner_bounds(cmds, start, slice_end, *mask_rect, *clip_radii)
    else {
        return full;
    };
    if !min_x.is_finite() || !min_y.is_finite() || max_x <= min_x || max_y <= min_y {
        return LayerBounds {
            ox: 0,
            oy: 0,
            w: 1,
            h: 1,
        };
    }
    let blur_pad = ((*blur_radius).max(filters.blur).max(0.0) * 1.5).ceil().min(48.0);
    let shadow_pad = drop_shadows_pad(drop_shadows);
    let pad = blur_pad.max(shadow_pad);
    min_x -= pad;
    min_y -= pad;
    max_x += pad;
    max_y += pad;
    if let Some(cr) = clip_rect {
        min_x = min_x.max(cr.x - shadow_pad - 2.0);
        min_y = min_y.max(cr.y - shadow_pad - 2.0);
        max_x = max_x.min(cr.x + cr.width + shadow_pad + 2.0);
        max_y = max_y.min(cr.y + cr.height + shadow_pad + 2.0);
    }
    #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let (ox, oy, x1, y1) = (
        (min_x * scale).floor().clamp(0.0, fw as f32) as u32,
        (min_y * scale).floor().clamp(0.0, fh as f32) as u32,
        (max_x * scale).ceil().clamp(0.0, fw as f32) as u32,
        (max_y * scale).ceil().clamp(0.0, fh as f32) as u32,
    );
    if x1 <= ox || y1 <= oy {
        return LayerBounds {
            ox: 0,
            oy: 0,
            w: 1,
            h: 1,
        };
    }
    let (w, h) = (x1 - ox, y1 - oy);
    if u64::from(w) * u64::from(h) >= (u64::from(fw) * u64::from(fh)) * 3 / 4 {
        return full;
    }
    LayerBounds {
        ox,
        oy,
        w,
        h,
    }
}

fn union_inner_bounds(
    cmds: &[DrawCommand],
    start: usize,
    slice_end: usize,
    mask_rect: Rect,
    clip_radii: Option<(Rect, crate::ir::CornerRadii)>,
) -> Option<(f32, f32, f32, f32)> {
    let (mut min_x, mut min_y, mut max_x, mut max_y) =
        (f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
    let mut expand = |r: Rect, pad: f32| {
        if r.width > 0.0 && r.height > 0.0 && r.x.is_finite() && r.y.is_finite() {
            min_x = min_x.min(r.x - pad);
            min_y = min_y.min(r.y - pad);
            max_x = max_x.max(r.x + r.width + pad);
            max_y = max_y.max(r.y + r.height + pad);
        }
    };
    if let Some((cr, _)) = clip_radii {
        expand(cr, 2.0);
    }
    expand(mask_rect, 0.0);
    for cmd in &cmds[start.saturating_add(1)..slice_end] {
        if matches!(
            cmd,
            DrawCommand::BeginLayer {
                transform: t,
                blend_mode: bm,
                ..
            } if *t != Transform2D::IDENTITY || *bm != BlendMode::Normal
        ) {
            return None;
        }
        if let Some((rect, opt_clip, pad)) = command_bounds(cmd) {
            let eff_r = opt_clip.map_or(rect, |c| intersect_rect(rect, c));
            expand(eff_r, pad + 2.0);
        }
    }
    Some((min_x, min_y, max_x, max_y))
}

fn drop_shadows_pad(shadows: &[DropShadow]) -> f32 {
    shadows
        .iter()
        .map(|s| s.blur.abs() * 1.5 + s.offset_x.abs().max(s.offset_y.abs()))
        .fold(0.0_f32, f32::max)
        .min(64.0)
}

fn intersect_rect(a: Rect, b: Rect) -> Rect {
    let x0 = a.x.max(b.x);
    let y0 = a.y.max(b.y);
    let x1 = (a.x + a.width).min(b.x + b.width);
    let y1 = (a.y + a.height).min(b.y + b.height);
    Rect {
        x: x0,
        y: y0,
        width: (x1 - x0).max(0.0),
        height: (y1 - y0).max(0.0),
    }
}
