//! Scroll geometry, clamping, `sticky`/`fixed` math, and overflow-extent helpers.

use std::collections::HashMap;

use crate::ir::{DisplayMode, NodeId, OverflowMode, PositionMode, Rect, ResolvedNode};

/// Clamps `[scroll_x, scroll_y]` into `[0..=max(0, content - viewport)]`.
#[must_use]
pub fn clamp_scroll_offset(offset: [f32; 2], viewport: [f32; 2], content: [f32; 2]) -> [f32; 2] {
    let max_x = (content[0] - viewport[0]).max(0.0);
    let max_y = (content[1] - viewport[1]).max(0.0);
    let sx = if offset[0].is_finite() {
        offset[0]
    } else {
        0.0
    };
    let sy = if offset[1].is_finite() {
        offset[1]
    } else {
        0.0
    };
    [sx.clamp(0.0, max_x), sy.clamp(0.0, max_y)]
}

/// Returns the axis-aligned intersection of two rectangles (with non-negative dimensions).
#[must_use]
pub fn intersect_rects(a: Rect, b: Rect) -> Rect {
    let left = a.x.max(b.x);
    let top = a.y.max(b.y);
    let right = (a.x + a.width).min(b.x + b.width);
    let bottom = (a.y + a.height).min(b.y + b.height);
    Rect {
        x: left,
        y: top,
        width: (right - left).max(0.0),
        height: (bottom - top).max(0.0),
    }
}

/// Computes the visual `[dx, dy]` shift for a `position: sticky` box inside its scroll viewport.
///
/// `natural` and `containing` are in un-scrolled root coordinates; `scroll_offset` is the
/// enclosing scroll container's clamped `[x, y]` offset.
#[must_use]
pub fn compute_sticky_offset(
    natural: Rect,
    scroll_viewport: Rect,
    containing: Rect,
    scroll_offset: [f32; 2],
    inset: [Option<f32>; 4],
) -> [f32; 2] {
    let [top, right, bottom, left] = inset;
    let dx = sticky_axis_delta(
        natural.x - scroll_offset[0],
        natural.width,
        scroll_viewport.x,
        scroll_viewport.width,
        containing.x - scroll_offset[0],
        containing.width,
        left,
        right,
    );
    let dy = sticky_axis_delta(
        natural.y - scroll_offset[1],
        natural.height,
        scroll_viewport.y,
        scroll_viewport.height,
        containing.y - scroll_offset[1],
        containing.height,
        top,
        bottom,
    );
    [dx, dy]
}

#[allow(clippy::too_many_arguments)]
fn sticky_axis_delta(
    visual_start: f32,
    size: f32,
    viewport_start: f32,
    viewport_size: f32,
    containing_start: f32,
    containing_size: f32,
    inset_start: Option<f32>,
    inset_end: Option<f32>,
) -> f32 {
    if let Some(start_offset) = inset_start {
        let min_pos = viewport_start + start_offset;
        let max_pos = (containing_start + containing_size - size).max(visual_start);
        return visual_start.max(min_pos).min(max_pos) - visual_start;
    }
    if let Some(end_offset) = inset_end {
        let max_pos = viewport_start + viewport_size - end_offset - size;
        let min_pos = containing_start.min(visual_start);
        return visual_start.min(max_pos).max(min_pos) - visual_start;
    }
    0.0
}

/// Resolves `[top, right, bottom, left]` combining normalized `inset_pct` with absolute `inset`.
#[must_use]
pub fn resolve_inset_px(
    inset: [Option<f32>; 4],
    inset_pct: [Option<f32>; 4],
    ref_size: [f32; 2],
) -> [Option<f32>; 4] {
    [
        inset_pct[0].filter(|p| p.is_finite()).map(|p| p * ref_size[1]).or(inset[0]),
        inset_pct[1].filter(|p| p.is_finite()).map(|p| p * ref_size[0]).or(inset[1]),
        inset_pct[2].filter(|p| p.is_finite()).map(|p| p * ref_size[1]).or(inset[2]),
        inset_pct[3].filter(|p| p.is_finite()).map(|p| p * ref_size[0]).or(inset[3]),
    ]
}

/// Anchors a `position: fixed` element relative to the root `viewport`.
#[must_use]
pub fn resolve_fixed_bounds(bounds: Rect, viewport: Rect, inset: [Option<f32>; 4]) -> Rect {
    let [top, right, bottom, left] = inset;
    let (x, width) = match (left, right) {
        (Some(l), Some(r)) => (viewport.x + l, (viewport.width - l - r).max(0.0)),
        (Some(l), None) => (viewport.x + l, bounds.width),
        (None, Some(r)) => (viewport.x + viewport.width - r - bounds.width, bounds.width),
        (None, None) => (bounds.x, bounds.width),
    };
    let (y, height) = match (top, bottom) {
        (Some(t), Some(b)) => (viewport.y + t, (viewport.height - t - b).max(0.0)),
        (Some(t), None) => (viewport.y + t, bounds.height),
        (None, Some(b)) => (viewport.y + viewport.height - b - bounds.height, bounds.height),
        (None, None) => (bounds.y, bounds.height),
    };
    Rect {
        x,
        y,
        width,
        height,
    }
}

pub(super) const fn clips_axis(mode: OverflowMode) -> bool {
    matches!(
        mode,
        OverflowMode::Hidden | OverflowMode::Clip | OverflowMode::Scroll | OverflowMode::Auto
    )
}

pub(super) fn inner_padding_box(bounds: Rect, borders: &crate::ir::Borders) -> Rect {
    let side_w = |s: &crate::ir::BorderSide| {
        if s.style == crate::ir::LineStyle::None || s.width <= 0.0 {
            0.0
        } else {
            s.width
        }
    };
    let left = side_w(&borders.left);
    let right = side_w(&borders.right);
    let top = side_w(&borders.top);
    let bottom = side_w(&borders.bottom);
    Rect {
        x: bounds.x + left,
        y: bounds.y + top,
        width: (bounds.width - left - right).max(0.0),
        height: (bounds.height - top - bottom).max(0.0),
    }
}

pub(super) fn intersect_axis_clip(
    own_clip: Option<Rect>,
    inner: Rect,
    clip_x: bool,
    clip_y: bool,
) -> Option<Rect> {
    if !clip_x && !clip_y {
        return own_clip;
    }
    let Some(base) = own_clip else {
        return (clip_x && clip_y).then_some(inner);
    };
    let left = if clip_x {
        base.x.max(inner.x)
    } else {
        base.x
    };
    let right = if clip_x {
        (base.x + base.width).min(inner.x + inner.width)
    } else {
        base.x + base.width
    };
    let top = if clip_y {
        base.y.max(inner.y)
    } else {
        base.y
    };
    let bottom = if clip_y {
        (base.y + base.height).min(inner.y + inner.height)
    } else {
        base.y + base.height
    };
    Some(Rect {
        x: left,
        y: top,
        width: (right - left).max(0.0),
        height: (bottom - top).max(0.0),
    })
}

pub(super) fn compute_content_size(
    parent_natural: Rect,
    children: &[NodeId],
    index_map: &HashMap<NodeId, usize>,
    natural_bounds: &[Rect],
    nodes: &[ResolvedNode],
) -> [f32; 2] {
    let (mut max_w, mut max_h) = (parent_natural.width, parent_natural.height);
    let mut stack: Vec<(NodeId, bool, bool)> =
        children.iter().map(|&id| (id, false, false)).collect();
    while let Some((desc_id, stop_x, stop_y)) = stack.pop() {
        let Some(&didx) = index_map.get(&desc_id) else {
            continue;
        };
        let desc = &nodes[didx];
        if desc.style.display == DisplayMode::None || desc.style.position == PositionMode::Fixed {
            continue;
        }
        let dbounds = natural_bounds[didx];
        if !stop_x {
            max_w = max_w.max(dbounds.x + dbounds.width - parent_natural.x);
        }
        if !stop_y {
            max_h = max_h.max(dbounds.y + dbounds.height - parent_natural.y);
        }
        let next_stop_x = stop_x || clips_axis(desc.style.overflow_x);
        let next_stop_y = stop_y || clips_axis(desc.style.overflow_y);
        if !next_stop_x || !next_stop_y {
            for &cid in &desc.children {
                stack.push((cid, next_stop_x, next_stop_y));
            }
        }
    }
    [max_w, max_h]
}
