//! Scroll-container predicates, corner-reserve, thumb grab offset, and scroll-snap math.

use crate::ir::{OverflowMode, ResolvedNode, ScrollSnapAlign, ScrollSnapType, ScrollbarStyle};
use crate::paint::{
    ScrollbarAxis, ScrollbarInteractionState, compute_horizontal_scrollbar_ex,
    compute_vertical_scrollbar_ex, scrollbar_corner_reserve,
};

use super::events::clamp_scroll;

pub(super) fn is_node_scrollable(rn: &ResolvedNode) -> bool {
    matches!(rn.style.overflow_y, OverflowMode::Scroll | OverflowMode::Auto)
        || matches!(rn.style.overflow_x, OverflowMode::Scroll | OverflowMode::Auto)
}

pub(super) fn corner_reserves(
    rn: &ResolvedNode,
    active_axis: ScrollbarAxis,
    expanded: bool,
) -> (f32, f32) {
    let show_v = rn.content_size[1] > rn.bounds.height + 0.5 && rn.bounds.height > 4.0;
    let show_h = rn.content_size[0] > rn.bounds.width + 0.5 && rn.bounds.width > 4.0;
    let style: ScrollbarStyle = rn.style.scrollbar;
    (
        scrollbar_corner_reserve(
            style,
            show_h,
            expanded && active_axis == ScrollbarAxis::Horizontal,
        ),
        scrollbar_corner_reserve(style, show_v, expanded && active_axis == ScrollbarAxis::Vertical),
    )
}

pub(super) fn thumb_grab_offset(
    rn: &ResolvedNode,
    cur: [f32; 2],
    axis: ScrollbarAxis,
    x: f32,
    y: f32,
    reserve_v: f32,
    reserve_h: f32,
) -> Option<f32> {
    let state = ScrollbarInteractionState::Active;
    match axis {
        ScrollbarAxis::Vertical => {
            let geom = compute_vertical_scrollbar_ex(
                rn.bounds,
                rn.content_size[1],
                cur[1],
                rn.style.scrollbar,
                state,
                reserve_v,
            )?;
            Some(y - geom.thumb.y)
        }
        ScrollbarAxis::Horizontal => {
            let geom = compute_horizontal_scrollbar_ex(
                rn.bounds,
                rn.content_size[0],
                cur[0],
                rn.style.scrollbar,
                state,
                reserve_h,
            )?;
            Some(x - geom.thumb.x)
        }
    }
}

pub(super) fn snap_scroll_target(
    nodes: &[ResolvedNode],
    scroller: &ResolvedNode,
    raw: [f32; 2],
) -> [f32; 2] {
    let snap_x = matches!(
        scroller.style.scroll_snap_type,
        ScrollSnapType::XMandatory
            | ScrollSnapType::XProximity
            | ScrollSnapType::BothMandatory
            | ScrollSnapType::BothProximity
    );
    let snap_y = matches!(
        scroller.style.scroll_snap_type,
        ScrollSnapType::YMandatory
            | ScrollSnapType::YProximity
            | ScrollSnapType::BothMandatory
            | ScrollSnapType::BothProximity
    );
    let prox_x = matches!(
        scroller.style.scroll_snap_type,
        ScrollSnapType::XProximity | ScrollSnapType::BothProximity
    );
    let prox_y = matches!(
        scroller.style.scroll_snap_type,
        ScrollSnapType::YProximity | ScrollSnapType::BothProximity
    );
    let (mut best_x, mut best_y) = (raw[0], raw[1]);
    let mut dist_x = if prox_x {
        scroller.bounds.width * 0.35
    } else {
        f32::INFINITY
    };
    let mut dist_y = if prox_y {
        scroller.bounds.height * 0.35
    } else {
        f32::INFINITY
    };
    let pad = scroller.style.scroll_padding;
    for &cid in &scroller.children {
        let Some(child) = nodes.iter().find(|n| n.id == cid) else {
            continue;
        };
        if child.style.scroll_snap_align == ScrollSnapAlign::None {
            continue;
        }
        let cx = child.bounds.x - scroller.bounds.x + scroller.scroll_offset[0]
            - child.style.scroll_margin.left;
        let cy = child.bounds.y - scroller.bounds.y + scroller.scroll_offset[1]
            - child.style.scroll_margin.top;
        let (tx, ty) = match child.style.scroll_snap_align {
            ScrollSnapAlign::Start => (cx - pad.left, cy - pad.top),
            ScrollSnapAlign::End => (
                cx + child.bounds.width - scroller.bounds.width + pad.right,
                cy + child.bounds.height - scroller.bounds.height + pad.bottom,
            ),
            ScrollSnapAlign::Center => (
                cx + (child.bounds.width - scroller.bounds.width) * 0.5,
                cy + (child.bounds.height - scroller.bounds.height) * 0.5,
            ),
            ScrollSnapAlign::None => continue,
        };
        if snap_x && (tx - raw[0]).abs() < dist_x {
            dist_x = (tx - raw[0]).abs();
            best_x = tx;
        }
        if snap_y && (ty - raw[1]).abs() < dist_y {
            dist_y = (ty - raw[1]).abs();
            best_y = ty;
        }
    }
    clamp_scroll(
        [best_x, best_y],
        scroller.content_size,
        [scroller.bounds.width, scroller.bounds.height],
    )
}
