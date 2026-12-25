//! Pure geometry, layer-predicate, and per-node body/overlay emission helpers for
//! [`super::display_list`].

use std::sync::Arc;

use crate::ir::{
    BorderSide, Borders, CornerRadii, EdgeSizes, LineStyle, MaskSpec, OverflowMode, Rect,
    ResolvedNode,
};

use super::color_math::HueArc;
use super::display_list::DrawCommand;

pub(super) fn has_nonzero_radii(r: CornerRadii) -> bool {
    r.top_left > 0.0 || r.top_right > 0.0 || r.bottom_right > 0.0 || r.bottom_left > 0.0
}

pub(super) fn clips_overflow(node: &ResolvedNode) -> bool {
    matches!(
        node.style.overflow_x,
        OverflowMode::Hidden | OverflowMode::Clip | OverflowMode::Scroll | OverflowMode::Auto
    ) || matches!(
        node.style.overflow_y,
        OverflowMode::Hidden | OverflowMode::Clip | OverflowMode::Scroll | OverflowMode::Auto
    )
}

pub(super) fn has_overlay_scrollbar(node: &ResolvedNode, bounds: Rect) -> bool {
    matches!(node.style.overflow_y, OverflowMode::Scroll | OverflowMode::Auto)
        && node.content_size[1] > bounds.height + 0.5
}

pub(super) fn node_needs_layer(node: &ResolvedNode) -> bool {
    let s = &node.style;
    s.opacity < 0.999
        || s.blur > 0.05
        || !matches!(s.mask, MaskSpec::None)
        || !s.drop_shadows.is_empty()
        || s.clip_rounded.is_some()
        || !s.transform.is_identity()
        || (clips_overflow(node) && has_nonzero_radii(s.radii))
}

fn border_side_w(side: BorderSide) -> f32 {
    if side.style == LineStyle::None || side.width <= 0.0 {
        0.0
    } else {
        side.width
    }
}

pub(super) fn content_box(bounds: Rect, borders: Borders, padding: EdgeSizes) -> Rect {
    let left = border_side_w(borders.left) + padding.left.max(0.0);
    let right = border_side_w(borders.right) + padding.right.max(0.0);
    let top = border_side_w(borders.top) + padding.top.max(0.0);
    let bottom = border_side_w(borders.bottom) + padding.bottom.max(0.0);
    Rect {
        x: bounds.x + left,
        y: bounds.y + top,
        width: (bounds.width - left - right).max(0.0),
        height: (bounds.height - top - bottom).max(0.0),
    }
}

pub(super) fn intersect_opt_rect(first: Option<Rect>, second: Option<Rect>) -> Option<Rect> {
    match (first, second) {
        (Some(ra), Some(rb)) => {
            let left = ra.x.max(rb.x);
            let top = ra.y.max(rb.y);
            let right = (ra.x + ra.width).min(rb.x + rb.width);
            let bottom = (ra.y + ra.height).min(rb.y + rb.height);
            Some(Rect {
                x: left,
                y: top,
                width: (right - left).max(0.0),
                height: (bottom - top).max(0.0),
            })
        }
        (Some(ra), None) => Some(ra),
        (None, Some(rb)) => Some(rb),
        (None, None) => None,
    }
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
    out.push(DrawCommand::BeginLayer {
        opacity: style.opacity,
        blur_radius: style.blur,
        mask: style.mask.clone(),
        mask_rect: bounds,
        drop_shadows: style.drop_shadows.clone(),
        clip_rect: clip,
        clip_radii,
        transform: style.transform,
    });
}

pub(super) fn emit_node_body(
    out: &mut Vec<DrawCommand>,
    node: &ResolvedNode,
    bounds: Rect,
    clip: Option<Rect>,
) {
    let (style, radii) = (&node.style, node.style.radii);
    if style.backdrop_blur > 0.05 {
        out.push(DrawCommand::BackdropBlur {
            rect: bounds,
            radii,
            blur_radius: style.backdrop_blur,
            clip,
        });
    }
    for &shadow in style.box_shadows.iter().filter(|s| !s.inset) {
        out.push(DrawCommand::BoxShadow {
            rect: bounds,
            radii,
            shadow,
            clip,
        });
    }
    if style.background.a > 0.0 {
        out.push(DrawCommand::FillRect {
            rect: bounds,
            radii,
            color: style.background,
            clip,
        });
    }
    for grad in &style.gradients {
        out.push(DrawCommand::FillGradient {
            rect: bounds,
            radii,
            gradient: grad.clone(),
            arc: HueArc::Shorter,
            clip,
        });
    }
    for &shadow in style.box_shadows.iter().filter(|s| s.inset) {
        out.push(DrawCommand::BoxShadow {
            rect: bounds,
            radii,
            shadow,
            clip,
        });
    }
    out.push(DrawCommand::Border {
        rect: bounds,
        radii,
        borders: style.borders,
        clip,
    });
    let inner = content_box(bounds, style.borders, style.padding);
    let content_clip = if clips_overflow(node) {
        intersect_opt_rect(clip, Some(content_box(bounds, style.borders, EdgeSizes::ZERO)))
    } else {
        clip
    };
    if let Some(image) = node.image.as_ref() {
        out.push(DrawCommand::Image {
            rect: inner,
            radii,
            image: Arc::clone(image),
            object_fit: style.object_fit,
            clip: content_clip,
        });
    }
    if let Some(text) = node.text.as_ref()
        && !text.is_empty()
    {
        out.push(DrawCommand::TextRun {
            bounds: inner,
            text: text.clone(),
            style: style.text.clone(),
            aa_mode: style.text_aa,
            clip: content_clip,
        });
    }
}

pub(super) fn is_command_visible_in(cmd: &DrawCommand, viewport: Rect) -> bool {
    let (rect, clip, pad) = match cmd {
        DrawCommand::FillRect {
            rect,
            clip,
            ..
        }
        | DrawCommand::FillGradient {
            rect,
            clip,
            ..
        }
        | DrawCommand::Border {
            rect,
            clip,
            ..
        }
        | DrawCommand::Image {
            rect,
            clip,
            ..
        } => (*rect, *clip, 0.0),
        DrawCommand::TextRun {
            bounds,
            clip,
            ..
        } => (*bounds, *clip, 2.0),
        DrawCommand::BoxShadow {
            rect,
            shadow,
            clip,
            ..
        } => (
            *rect,
            *clip,
            shadow.blur.abs()
                + shadow.spread.abs()
                + shadow.offset_x.abs().max(shadow.offset_y.abs()),
        ),
        DrawCommand::Outline {
            rect,
            outline,
            clip,
            ..
        } => (*rect, *clip, outline.width.abs() + outline.offset.abs()),
        DrawCommand::OverlayScrollbar {
            viewport: sb_vp,
            clip,
            ..
        } => (*sb_vp, *clip, 0.0),
        DrawCommand::Clear(_)
        | DrawCommand::BeginLayer {
            ..
        }
        | DrawCommand::EndLayer
        | DrawCommand::BackdropBlur {
            ..
        } => {
            return true;
        }
    };
    let padded = Rect {
        x: rect.x - pad,
        y: rect.y - pad,
        width: rect.width + pad * 2.0,
        height: rect.height + pad * 2.0,
    };
    let overlaps = |first: Rect, second: Rect| {
        first.x < second.x + second.width
            && first.x + first.width > second.x
            && first.y < second.y + second.height
            && first.y + first.height > second.y
    };
    if !overlaps(padded, viewport) {
        return false;
    }
    clip.is_none_or(|c| overlaps(padded, c) && overlaps(c, viewport))
}

pub(super) fn emit_node_overlay(
    out: &mut Vec<DrawCommand>,
    node: &ResolvedNode,
    bounds: Rect,
    clip: Option<Rect>,
    hovered: bool,
) {
    if has_overlay_scrollbar(node, bounds) {
        out.push(DrawCommand::OverlayScrollbar {
            viewport: bounds,
            content_height: node.content_size[1],
            scroll_y: node.scroll_offset[1],
            style: node.style.scrollbar,
            hovered,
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
