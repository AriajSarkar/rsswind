//! Command coordinate shifting and tight-bbox blitting for [`super::scene_layer_bbox`].

use crate::ir::{Color, CornerRadii, Rect};

use super::border::rounded_rect_coverage;
use super::color_math::blend_pixel_linear;
use super::display_list::DrawCommand;
use super::scene_layer_bbox::LayerBounds;

fn shift_rect_clip(rect: &mut Rect, clip: &mut Option<Rect>, dx: f32, dy: f32) {
    rect.x -= dx;
    rect.y -= dy;
    *clip = clip.map(|c| Rect {
        x: c.x - dx,
        y: c.y - dy,
        ..c
    });
}

fn shift_layer_cmd(
    mask_rect: &mut Rect,
    clip_rect: &mut Option<Rect>,
    clip_radii: &mut Option<(Rect, CornerRadii)>,
    dx: f32,
    dy: f32,
) {
    mask_rect.x -= dx;
    mask_rect.y -= dy;
    *clip_rect = clip_rect.map(|c| Rect {
        x: c.x - dx,
        y: c.y - dy,
        ..c
    });
    *clip_radii = clip_radii.map(|(r, rad)| {
        (
            Rect {
                x: r.x - dx,
                y: r.y - dy,
                ..r
            },
            rad,
        )
    });
}

/// Returns a shifted copy of `cmd` by `(-dx, -dy)` logical px (for tight offscreen layer targets).
pub(super) fn shift_command(cmd: &DrawCommand, dx: f32, dy: f32) -> DrawCommand {
    let mut out = cmd.clone();
    match &mut out {
        DrawCommand::BackdropBlur {
            rect,
            clip,
            ..
        }
        | DrawCommand::BoxShadow {
            rect,
            clip,
            ..
        }
        | DrawCommand::FillRect {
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
        | DrawCommand::Outline {
            rect,
            clip,
            ..
        }
        | DrawCommand::Ring {
            rect,
            clip,
            ..
        }
        | DrawCommand::Image {
            rect,
            clip,
            ..
        } => shift_rect_clip(rect, clip, dx, dy),
        DrawCommand::BackgroundImage {
            rect,
            origin_rect,
            clip,
            ..
        } => {
            origin_rect.x -= dx;
            origin_rect.y -= dy;
            shift_rect_clip(rect, clip, dx, dy);
        }
        DrawCommand::TextBgClip {
            rect,
            text_bounds,
            clip,
            ..
        } => {
            text_bounds.x -= dx;
            text_bounds.y -= dy;
            shift_rect_clip(rect, clip, dx, dy);
        }
        DrawCommand::TextRun {
            bounds,
            clip,
            ..
        } => shift_rect_clip(bounds, clip, dx, dy),
        DrawCommand::OverlayScrollbar {
            viewport,
            clip,
            ..
        }
        | DrawCommand::OverlayScrollbarH {
            viewport,
            clip,
            ..
        } => shift_rect_clip(viewport, clip, dx, dy),
        DrawCommand::BeginLayer {
            mask_rect,
            clip_rect,
            clip_radii,
            ..
        } => shift_layer_cmd(mask_rect, clip_rect, clip_radii, dx, dy),
        DrawCommand::Clear(_) | DrawCommand::EndLayer => {}
    }
    out
}

/// Blits a tight-bbox straight-RGBA8 layer directly onto `(ox, oy)` of `dst` with linear alpha.
#[allow(clippy::too_many_arguments)]
pub(super) fn blit_tight_layer(
    dst: &mut [u8],
    dst_w: u32,
    dst_h: u32,
    src: &[u8],
    lb: LayerBounds,
    opacity: f32,
    clip_rect: Option<Rect>,
    clip_radii: Option<(Rect, CornerRadii)>,
) {
    let op = opacity.clamp(0.0, 1.0);
    if op <= 0.0 {
        return;
    }
    for sy in 0..lb.h {
        let dy = lb.oy + sy;
        if dy >= dst_h {
            break;
        }
        #[allow(clippy::cast_precision_loss)]
        let cy = dy as f32 + 0.5;
        for sx in 0..lb.w {
            let dx = lb.ox + sx;
            if dx >= dst_w {
                break;
            }
            #[allow(clippy::cast_precision_loss)]
            let cx = dx as f32 + 0.5;
            if clip_rect.is_some_and(|c| !c.contains(cx, cy)) {
                continue;
            }
            let cov = clip_radii.map_or(1.0, |(r, rad)| rounded_rect_coverage(cx, cy, r, rad));
            if cov <= 1e-4 {
                continue;
            }
            let sidx = ((sy * lb.w + sx) * 4) as usize;
            let didx = ((dy * dst_w + dx) * 4) as usize;
            let (Some(sp), Some(dp)) = (src.get(sidx..sidx + 4), dst.get_mut(didx..didx + 4))
            else {
                continue;
            };
            if sp[3] == 0 {
                continue;
            }
            blend_pixel_linear(dp, Color::from_srgb_u8(sp[0], sp[1], sp[2], sp[3]), op * cov);
        }
    }
}
