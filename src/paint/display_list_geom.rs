//! Pure geometry and per-node body emission helpers for [`super::display_list`].

use std::sync::Arc;

use crate::ir::{
    BackgroundClip, BorderSide, Borders, CornerRadii, EdgeSizes, Gradient, HueArc as IrHueArc,
    LineStyle, OverflowMode, Rect, ResolvedNode,
};

use super::border::inner_border_box;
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

const fn map_hue_arc(arc: IrHueArc) -> HueArc {
    match arc {
        IrHueArc::Shorter => HueArc::Shorter,
        IrHueArc::Longer => HueArc::Longer,
        IrHueArc::Increasing => HueArc::Increasing,
        IrHueArc::Decreasing => HueArc::Decreasing,
    }
}

const fn gradient_hue_arc(grad: &Gradient) -> HueArc {
    let arc = match grad {
        Gradient::Linear {
            hue_arc,
            ..
        }
        | Gradient::Radial {
            hue_arc,
            ..
        }
        | Gradient::Conic {
            hue_arc,
            ..
        } => *hue_arc,
    };
    map_hue_arc(arc)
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

pub(super) fn emit_node_body(
    out: &mut Vec<DrawCommand>,
    node: &ResolvedNode,
    bounds: Rect,
    clip: Option<Rect>,
) {
    let (style, radii) = (&node.style, node.style.radii);
    if style.backdrop_blur > 0.05 || !style.backdrop_filters.is_identity() {
        out.push(DrawCommand::BackdropBlur {
            rect: bounds,
            radii,
            blur_radius: style.backdrop_blur,
            filters: style.backdrop_filters,
            clip,
        });
    }
    for &shadow in style.box_shadows.iter().rev().filter(|s| !s.inset) {
        out.push(DrawCommand::BoxShadow {
            rect: bounds,
            radii,
            shadow,
            clip,
        });
    }
    let bg_rect = match style.background_clip {
        BackgroundClip::BorderBox => bounds,
        BackgroundClip::PaddingBox => content_box(bounds, style.borders, EdgeSizes::ZERO),
        BackgroundClip::ContentBox => content_box(bounds, style.borders, style.padding),
        BackgroundClip::Text => Rect::ZERO,
    };
    if style.background.a > 0.0 && bg_rect.width > 0.0 && bg_rect.height > 0.0 {
        out.push(DrawCommand::FillRect {
            rect: bg_rect,
            radii,
            color: style.background,
            clip,
        });
    }
    if bg_rect.width > 0.0 && bg_rect.height > 0.0 {
        for grad in &style.gradients {
            out.push(DrawCommand::FillGradient {
                rect: bg_rect,
                radii,
                gradient: grad.clone(),
                arc: gradient_hue_arc(grad),
                blend_mode: style.bg_blend_mode,
                clip,
            });
        }
    }
    for &shadow in style
        .box_shadows
        .iter()
        .chain(style.inset_shadows.iter())
        .rev()
        .filter(|s| s.inset)
    {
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
    emit_node_content(out, node, bounds, inner, content_clip);
}

fn emit_node_content(
    out: &mut Vec<DrawCommand>,
    node: &ResolvedNode,
    bounds: Rect,
    inner: Rect,
    content_clip: Option<Rect>,
) {
    let (style, radii) = (&node.style, node.style.radii);
    if let Some(image) = node.image.as_ref() {
        let (_, inner_r) = inner_border_box(bounds, radii, style.borders);
        let img_radii = CornerRadii {
            top_left: (inner_r.top_left - style.padding.left.max(style.padding.top)).max(0.0),
            top_right: (inner_r.top_right - style.padding.right.max(style.padding.top)).max(0.0),
            bottom_right: (inner_r.bottom_right - style.padding.right.max(style.padding.bottom))
                .max(0.0),
            bottom_left: (inner_r.bottom_left - style.padding.left.max(style.padding.bottom))
                .max(0.0),
        };
        out.push(DrawCommand::Image {
            rect: inner,
            radii: img_radii,
            image: Arc::clone(image),
            object_fit: style.object_fit,
            object_position: style.object_position,
            clip: content_clip,
        });
    }
    if let Some(text) = node.text.as_ref()
        && !text.is_empty()
    {
        if style.background_clip == BackgroundClip::Text
            && (style.background.a > 0.0 || !style.gradients.is_empty())
        {
            out.push(DrawCommand::TextBgClip {
                rect: bounds,
                radii,
                color: style.background,
                gradients: style.gradients.clone(),
                text_bounds: inner,
                text: text.clone(),
                style: style.text.clone(),
                text_indent: style.text_indent,
                clip: content_clip,
            });
        } else {
            out.push(DrawCommand::TextRun {
                bounds: inner,
                text: text.clone(),
                style: style.text.clone(),
                aa_mode: style.text_aa,
                text_indent: style.text_indent,
                clip: content_clip,
            });
        }
    }
}
