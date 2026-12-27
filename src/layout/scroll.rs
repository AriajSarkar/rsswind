//! Scroll clipping and `position: sticky` / `fixed` tree pass.

use std::collections::HashMap;
use std::hash::BuildHasher;

use crate::ir::{NodeId, OverflowMode, PositionMode, Rect, ResolvedNode};
pub use crate::layout::scroll_math::{
    clamp_scroll_offset, compute_sticky_offset, intersect_rects, resolve_fixed_bounds,
    resolve_inset_px,
};
use crate::layout::scroll_math::{
    clips_axis, compute_content_size, inner_padding_box, intersect_axis_clip,
};
pub use crate::layout::scrollbar::{
    SCROLLBAR_WIDTH_AUTO, SCROLLBAR_WIDTH_THIN, ScrollbarGeometry, compute_scrollbar_geometry,
    reserved_scrollbar_thickness, scrollbar_thickness,
};

#[derive(Clone, Copy)]
struct ScrollContext {
    clip_rect: Option<Rect>,
    accum_scroll: [f32; 2],
    enclosing_scroll: Option<Rect>,
    containing_bounds: Rect,
}

/// Applies scroll clamping, viewport clipping, `sticky` clamping, and `fixed` anchoring.
pub fn apply_scroll_clip_and_positioning<S: BuildHasher>(
    nodes: &mut [ResolvedNode],
    viewport: Rect,
    scroll_offsets: &HashMap<NodeId, [f32; 2], S>,
) -> Vec<ScrollbarGeometry> {
    let index_map: HashMap<NodeId, usize> =
        nodes.iter().enumerate().map(|(i, n)| (n.id, i)).collect();
    let natural_bounds: Vec<Rect> = nodes.iter().map(|n| n.bounds).collect();
    let roots: Vec<NodeId> = nodes
        .iter()
        .filter(|n| n.parent.is_none_or(|p| !index_map.contains_key(&p)))
        .map(|n| n.id)
        .collect();
    let mut scrollbars = Vec::new();
    let root_ctx = ScrollContext {
        clip_rect: Some(viewport),
        accum_scroll: [0.0, 0.0],
        enclosing_scroll: None,
        containing_bounds: viewport,
    };
    for root_id in roots {
        visit_node(
            nodes,
            &index_map,
            &natural_bounds,
            viewport,
            scroll_offsets,
            root_id,
            root_ctx,
            &mut scrollbars,
        );
    }
    scrollbars
}

#[allow(clippy::too_many_arguments)]
fn visit_node<S: BuildHasher>(
    nodes: &mut [ResolvedNode],
    index_map: &HashMap<NodeId, usize>,
    natural_bounds: &[Rect],
    viewport: Rect,
    scroll_offsets: &HashMap<NodeId, [f32; 2], S>,
    node_id: NodeId,
    ctx: ScrollContext,
    scrollbars: &mut Vec<ScrollbarGeometry>,
) {
    let Some(&idx) = index_map.get(&node_id) else {
        return;
    };
    let natural = natural_bounds[idx];
    let (position, inset, inset_pct) =
        (nodes[idx].style.position, nodes[idx].style.inset, nodes[idx].style.inset_pct);
    let (overflow_x, overflow_y) = (nodes[idx].style.overflow_x, nodes[idx].style.overflow_y);
    let borders = nodes[idx].style.borders;
    let scrollbar_style = nodes[idx].style.scrollbar;
    let children = nodes[idx].children.clone();

    let (placed, own_clip, accum_scroll) = match position {
        PositionMode::Fixed => {
            let eff_inset = resolve_inset_px(inset, inset_pct, [viewport.width, viewport.height]);
            (resolve_fixed_bounds(natural, viewport, eff_inset), Some(viewport), [0.0, 0.0])
        }
        PositionMode::Sticky => {
            let mut rect = Rect {
                x: natural.x - ctx.accum_scroll[0],
                y: natural.y - ctx.accum_scroll[1],
                ..natural
            };
            let extra = ctx.enclosing_scroll.map_or([0.0, 0.0], |sv| {
                let eff_inset = resolve_inset_px(inset, inset_pct, [sv.width, sv.height]);
                compute_sticky_offset(
                    natural,
                    sv,
                    ctx.containing_bounds,
                    ctx.accum_scroll,
                    eff_inset,
                )
            });
            rect.x += extra[0];
            rect.y += extra[1];
            (rect, ctx.clip_rect, [ctx.accum_scroll[0] - extra[0], ctx.accum_scroll[1] - extra[1]])
        }
        _ => (
            Rect {
                x: natural.x - ctx.accum_scroll[0],
                y: natural.y - ctx.accum_scroll[1],
                ..natural
            },
            ctx.clip_rect,
            ctx.accum_scroll,
        ),
    };

    let content_size = compute_content_size(natural, &children, index_map, natural_bounds, nodes);
    let is_scroll = matches!(overflow_x, OverflowMode::Scroll | OverflowMode::Auto)
        || matches!(overflow_y, OverflowMode::Scroll | OverflowMode::Auto);
    let (clip_x, clip_y) = (clips_axis(overflow_x), clips_axis(overflow_y));
    let requested = scroll_offsets.get(&node_id).copied().unwrap_or([0.0, 0.0]);
    let clamped = if is_scroll {
        clamp_scroll_offset(requested, [natural.width, natural.height], content_size)
    } else {
        [0.0, 0.0]
    };

    nodes[idx].bounds = placed;
    nodes[idx].clip_rect = own_clip;
    nodes[idx].content_size = content_size;
    nodes[idx].scroll_offset = clamped;
    if is_scroll || scrollbar_style.gutter_stable {
        scrollbars.push(compute_scrollbar_geometry(
            node_id,
            placed,
            content_size,
            clamped,
            overflow_x,
            overflow_y,
            &scrollbar_style,
        ));
    }

    let inner_placed = inner_padding_box(placed, &borders);
    let child_clip = intersect_axis_clip(own_clip, inner_placed, clip_x, clip_y);
    let child_ctx = ScrollContext {
        clip_rect: child_clip,
        accum_scroll: [accum_scroll[0] + clamped[0], accum_scroll[1] + clamped[1]],
        enclosing_scroll: if is_scroll {
            Some(inner_placed)
        } else {
            ctx.enclosing_scroll
        },
        containing_bounds: inner_padding_box(natural, &borders),
    };
    for child_id in children {
        visit_node(
            nodes,
            index_map,
            natural_bounds,
            viewport,
            scroll_offsets,
            child_id,
            child_ctx,
            scrollbars,
        );
    }
}
