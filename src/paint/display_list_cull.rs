//! Viewport visibility culling predicate for [`super::display_list::DrawCommand`].

use crate::ir::Rect;

use super::display_list::DrawCommand;

pub(super) fn is_command_visible_in(cmd: &DrawCommand, viewport: Rect) -> bool {
    let Some((rect, clip, pad)) = command_bounds(cmd) else {
        return true;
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

pub(super) fn command_bounds(cmd: &DrawCommand) -> Option<(Rect, Option<Rect>, f32)> {
    let bounds = match cmd {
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
        | DrawCommand::BackgroundImage {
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
        }
        | DrawCommand::TextBgClip {
            text_bounds: bounds,
            clip,
            ..
        } => (*bounds, *clip, 2.0),
        DrawCommand::Ring {
            rect,
            ring,
            clip,
            ..
        } => (*rect, *clip, ring.width.abs() + ring.offset_width.abs()),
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
        DrawCommand::BackdropBlur {
            rect,
            blur_radius,
            filters,
            clip,
            ..
        } => (*rect, *clip, blur_radius.max(filters.blur).abs()),
        DrawCommand::OverlayScrollbar {
            viewport: sb_vp,
            clip,
            ..
        }
        | DrawCommand::OverlayScrollbarH {
            viewport: sb_vp,
            clip,
            ..
        } => (*sb_vp, *clip, 0.0),
        DrawCommand::Clear(_)
        | DrawCommand::BeginLayer {
            ..
        }
        | DrawCommand::EndLayer => return None,
    };
    Some(bounds)
}
