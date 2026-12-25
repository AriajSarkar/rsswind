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

/// Anchors a `position: fixed` element relative to the root `viewport`.
#[must_use]
pub fn resolve_fixed_bounds(bounds: Rect, viewport: Rect, inset: [Option<f32>; 4]) -> Rect {
    let [top, right, bottom, left] = inset;
    let x = if let Some(l) = left {
        viewport.x + l
    } else if let Some(r) = right {
        viewport.x + viewport.width - r - bounds.width
    } else {
        bounds.x
    };
    let y = if let Some(t) = top {
        viewport.y + t
    } else if let Some(b) = bottom {
        viewport.y + viewport.height - b - bounds.height
    } else {
        bounds.y
    };
    Rect {
        x,
        y,
        width: bounds.width,
        height: bounds.height,
    }
}

pub(super) fn clips_overflow_axes(ox: OverflowMode, oy: OverflowMode) -> bool {
    matches!(
        ox,
        OverflowMode::Hidden | OverflowMode::Clip | OverflowMode::Scroll | OverflowMode::Auto
    ) || matches!(
        oy,
        OverflowMode::Hidden | OverflowMode::Clip | OverflowMode::Scroll | OverflowMode::Auto
    )
}

pub(super) fn compute_content_size(
    parent_natural: Rect,
    children: &[NodeId],
    index_map: &HashMap<NodeId, usize>,
    natural_bounds: &[Rect],
    nodes: &[ResolvedNode],
) -> [f32; 2] {
    let (mut max_w, mut max_h) = (parent_natural.width, parent_natural.height);
    let mut stack: Vec<NodeId> = children.to_vec();
    while let Some(desc_id) = stack.pop() {
        let Some(&didx) = index_map.get(&desc_id) else {
            continue;
        };
        let desc = &nodes[didx];
        if desc.style.display == DisplayMode::None || desc.style.position == PositionMode::Fixed {
            continue;
        }
        let dbounds = natural_bounds[didx];
        max_w = max_w.max(dbounds.x + dbounds.width - parent_natural.x);
        max_h = max_h.max(dbounds.y + dbounds.height - parent_natural.y);
        if !clips_overflow_axes(desc.style.overflow_x, desc.style.overflow_y) {
            stack.extend(desc.children.iter().copied());
        }
    }
    [max_w, max_h]
}
