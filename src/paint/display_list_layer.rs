//! Layer-predicate, `BeginLayer` emission, and overlay emission helpers for
//! [`super::display_list`].

use crate::ir::{BackgroundClip, BlendMode, EdgeSizes, MaskSpec, OverflowMode, Rect, ResolvedNode};

use super::display_list::DrawCommand;
use super::display_list_geom::{
    clips_overflow, content_box, has_nonzero_radii, intersect_opt_rect,
};
use super::scrollbar::{ScrollbarInteractionState, scrollbar_corner_reserve};

/// Per-node vertical/horizontal interactive scrollbar states.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct ScrollbarUiState {
    pub vertical: ScrollbarInteractionState,
    pub horizontal: ScrollbarInteractionState,
}

pub(super) fn has_overlay_scrollbar(node: &ResolvedNode, bounds: Rect) -> bool {
    matches!(node.style.overflow_y, OverflowMode::Scroll | OverflowMode::Auto)
        && node.content_size[1] > bounds.height + 0.5
}

pub(super) fn has_horizontal_scrollbar(node: &ResolvedNode, bounds: Rect) -> bool {
    matches!(node.style.overflow_x, OverflowMode::Scroll | OverflowMode::Auto)
        && node.content_size[0] > bounds.width + 0.5
}

pub(super) fn node_needs_layer(node: &ResolvedNode) -> bool {
    let s = &node.style;
    s.opacity < 0.999
        || s.blur > 0.05
        || !s.filters.is_identity()
        || s.mix_blend_mode != BlendMode::Normal
        || !matches!(s.mask, MaskSpec::None)
        || !s.drop_shadows.is_empty()
        || s.clip_rounded.is_some()
        || !s.transform.is_identity()
        || (clips_overflow(node) && has_nonzero_radii(s.radii))
}

pub(super) fn push_begin_layer(
    out: &mut Vec<DrawCommand>,
    node: &ResolvedNode,
    bounds: Rect,
    clip: Option<Rect>,
) {
    let style = &node.style;
    let clip_radii = style.clip_rounded.map(|r| (bounds, r)).or_else(|| {
        (clips_overflow(node) && has_nonzero_radii(style.radii)).then_some((bounds, style.radii))
    });
    let mask_rect = match style.mask_origin {
        BackgroundClip::BorderBox | BackgroundClip::Text => bounds,
        BackgroundClip::PaddingBox => content_box(bounds, style.borders, EdgeSizes::ZERO),
        BackgroundClip::ContentBox => content_box(bounds, style.borders, style.padding),
    };
    let eff_clip = match style.mask_clip {
        BackgroundClip::BorderBox | BackgroundClip::Text => clip,
        BackgroundClip::PaddingBox => {
            intersect_opt_rect(clip, Some(content_box(bounds, style.borders, EdgeSizes::ZERO)))
        }
        BackgroundClip::ContentBox => {
            intersect_opt_rect(clip, Some(content_box(bounds, style.borders, style.padding)))
        }
    };
    out.push(DrawCommand::BeginLayer {
        opacity: style.opacity,
        blur_radius: style.blur,
        filters: style.filters,
        blend_mode: style.mix_blend_mode,
        mask: style.mask.clone(),
        mask_mode: style.mask_mode,
        mask_rect,
        mask_size: style.mask_size,
        mask_position: style.mask_position,
        mask_repeat: style.mask_repeat,
        mask_composite: style.mask_composite,
        drop_shadows: style.drop_shadows.clone(),
        clip_rect: eff_clip,
        clip_radii,
        transform: style.transform,
    });
}

pub(super) fn emit_node_overlay(
    out: &mut Vec<DrawCommand>,
    node: &ResolvedNode,
    bounds: Rect,
    clip: Option<Rect>,
    ui: ScrollbarUiState,
) {
    let (show_v, show_h) =
        (has_overlay_scrollbar(node, bounds), has_horizontal_scrollbar(node, bounds));
    let reserve_v =
        scrollbar_corner_reserve(node.style.scrollbar, show_h, ui.horizontal.is_expanded());
    let reserve_h =
        scrollbar_corner_reserve(node.style.scrollbar, show_v, ui.vertical.is_expanded());
    if show_v {
        out.push(DrawCommand::OverlayScrollbar {
            viewport: bounds,
            content_height: node.content_size[1],
            scroll_y: node.scroll_offset[1],
            style: node.style.scrollbar,
            hovered: ui.vertical.is_expanded(),
            active: ui.vertical == ScrollbarInteractionState::Active,
            reserve_corner: reserve_v,
            clip,
        });
    }
    if show_h {
        out.push(DrawCommand::OverlayScrollbarH {
            viewport: bounds,
            content_width: node.content_size[0],
            scroll_x: node.scroll_offset[0],
            style: node.style.scrollbar,
            hovered: ui.horizontal.is_expanded(),
            active: ui.horizontal == ScrollbarInteractionState::Active,
            reserve_corner: reserve_h,
            clip,
        });
    }
    if let Some(ring) = node.style.ring
        && ring.width > 0.0
        && ring.color.a > 0.0
    {
        out.push(DrawCommand::Ring {
            rect: bounds,
            radii: node.style.radii,
            ring,
            clip,
        });
    }
    out.push(DrawCommand::Outline {
        rect: bounds,
        radii: node.style.radii,
        outline: node.style.outline,
        clip,
    });
}
