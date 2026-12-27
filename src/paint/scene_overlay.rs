//! Shadow, outline, ring, and overlay-scrollbar dispatch helpers for [`super::scene_draw`].

use crate::ir::{Outline, RingSpec};

use super::border::paint_outline;
use super::display_list::DrawCommand;
use super::outline::paint_ir_ring;
use super::scene_scale::{scale_radii, scale_rect};
use super::scrollbar::{
    ScrollbarInteractionState, compute_horizontal_scrollbar_ex, compute_vertical_scrollbar_ex,
    paint_vertical_scrollbar_ex,
};
use super::shadow::paint_box_shadow;

pub(super) fn draw_box_shadow(target: &mut [u8], w: u32, h: u32, cmd: &DrawCommand, scale: f32) {
    let DrawCommand::BoxShadow {
        rect,
        radii,
        shadow,
        clip,
    } = cmd
    else {
        return;
    };
    let mut scaled = *shadow;
    scaled.offset_x *= scale;
    scaled.offset_y *= scale;
    scaled.blur *= scale;
    scaled.spread *= scale;
    paint_box_shadow(
        target,
        w,
        h,
        scale_rect(*rect, scale),
        scale_radii(*radii, scale),
        scaled,
        clip.map(|c| scale_rect(c, scale)),
    );
}

pub(super) fn draw_outline(target: &mut [u8], w: u32, h: u32, cmd: &DrawCommand, scale: f32) {
    let DrawCommand::Outline {
        rect,
        radii,
        outline,
        clip,
    } = cmd
    else {
        return;
    };
    let scaled = Outline {
        width: outline.width * scale,
        offset: outline.offset * scale,
        ..*outline
    };
    paint_outline(
        target,
        w,
        h,
        scale_rect(*rect, scale),
        scale_radii(*radii, scale),
        scaled,
        clip.map(|c| scale_rect(c, scale)),
    );
}

pub(super) fn draw_ring(target: &mut [u8], w: u32, h: u32, cmd: &DrawCommand, scale: f32) {
    let DrawCommand::Ring {
        rect,
        radii,
        ring,
        clip,
    } = cmd
    else {
        return;
    };
    let scaled = RingSpec {
        width: ring.width * scale,
        offset_width: ring.offset_width * scale,
        ..*ring
    };
    paint_ir_ring(
        target,
        w,
        h,
        scale_rect(*rect, scale),
        scale_radii(*radii, scale),
        scaled,
        clip.map(|c| scale_rect(c, scale)),
    );
}

pub(super) fn draw_scrollbar(target: &mut [u8], w: u32, h: u32, cmd: &DrawCommand, scale: f32) {
    let (geom, style, state, clip) = match cmd {
        DrawCommand::OverlayScrollbar {
            viewport,
            content_height,
            scroll_y,
            style,
            hovered,
            active,
            reserve_corner,
            clip,
        } => {
            let state = ScrollbarInteractionState::from_flags(*hovered, *active);
            (
                compute_vertical_scrollbar_ex(
                    *viewport,
                    *content_height,
                    *scroll_y,
                    *style,
                    state,
                    *reserve_corner,
                ),
                *style,
                state,
                *clip,
            )
        }
        DrawCommand::OverlayScrollbarH {
            viewport,
            content_width,
            scroll_x,
            style,
            hovered,
            active,
            reserve_corner,
            clip,
        } => {
            let state = ScrollbarInteractionState::from_flags(*hovered, *active);
            (
                compute_horizontal_scrollbar_ex(
                    *viewport,
                    *content_width,
                    *scroll_x,
                    *style,
                    state,
                    *reserve_corner,
                ),
                *style,
                state,
                *clip,
            )
        }
        _ => return,
    };
    if let Some(mut sg) = geom {
        sg.track = scale_rect(sg.track, scale);
        sg.thumb = scale_rect(sg.thumb, scale);
        sg.radius *= scale;
        paint_vertical_scrollbar_ex(
            target,
            w,
            h,
            sg,
            style,
            state,
            clip.map(|c| scale_rect(c, scale)),
        );
    }
}
