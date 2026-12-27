//! Non-layer `DrawCommand` execution dispatched by [`super::scene`] with full `HiDPI` scaling.

use parley::{FontContext, LayoutContext};

use crate::ir::Rect;
use crate::layout::text::TextDirection;

use super::bg_image::paint_background_image;
use super::border::paint_borders;
use super::display_list::DrawCommand;
use super::filter::{apply_backdrop_filters, merge_filter_ops, scale_filter_ops};
use super::gradient::paint_gradient_rect_blended;
use super::image::paint_image_rect_pos;
use super::scene_overlay::{draw_box_shadow, draw_outline, draw_ring, draw_scrollbar};
use super::scene_scale::scale_borders;
pub(super) use super::scene_scale::{scale_radii, scale_rect, scale_transform};
use super::scrollbar::fill_rounded_rect_linear;
use super::text_paint::{render_bg_clipped_text_physical, render_styled_text_physical};

pub(super) fn draw_command(
    target: &mut [u8],
    w: u32,
    h: u32,
    cmd: &DrawCommand,
    font_ctx: &mut FontContext,
    layout_ctx: &mut LayoutContext<()>,
    scale: f32,
) {
    match cmd {
        DrawCommand::TextRun {
            bounds,
            text,
            style,
            aa_mode,
            text_indent,
            clip,
        } => render_styled_text_physical(
            target,
            w,
            h,
            *bounds,
            text,
            style,
            *aa_mode,
            *text_indent,
            *clip,
            font_ctx,
            layout_ctx,
            scale,
            TextDirection::Auto,
        ),
        DrawCommand::TextBgClip {
            rect,
            color,
            gradients,
            text_bounds,
            text,
            style,
            text_indent,
            clip,
            ..
        } => render_bg_clipped_text_physical(
            target,
            w,
            h,
            scale_rect(*rect, scale),
            *color,
            gradients,
            *text_bounds,
            text,
            style,
            *text_indent,
            *clip,
            font_ctx,
            layout_ctx,
            scale,
            TextDirection::Auto,
        ),
        DrawCommand::Ring {
            ..
        } => draw_ring(target, w, h, cmd, scale),
        DrawCommand::OverlayScrollbar {
            ..
        }
        | DrawCommand::OverlayScrollbarH {
            ..
        } => {
            draw_scrollbar(target, w, h, cmd, scale);
        }
        DrawCommand::BoxShadow {
            ..
        } => draw_box_shadow(target, w, h, cmd, scale),
        DrawCommand::Outline {
            ..
        } => draw_outline(target, w, h, cmd, scale),
        DrawCommand::BackdropBlur {
            ..
        }
        | DrawCommand::FillRect {
            ..
        }
        | DrawCommand::FillGradient {
            ..
        }
        | DrawCommand::BackgroundImage {
            ..
        }
        | DrawCommand::Border {
            ..
        }
        | DrawCommand::Image {
            ..
        } => draw_surface_cmd(target, w, h, cmd, scale),
        DrawCommand::Clear(_)
        | DrawCommand::BeginLayer {
            ..
        }
        | DrawCommand::EndLayer => {}
    }
}

fn draw_surface_cmd(target: &mut [u8], w: u32, h: u32, cmd: &DrawCommand, scale: f32) {
    let sc = |c: Option<Rect>| c.map(|r| scale_rect(r, scale));
    match cmd {
        DrawCommand::BackdropBlur {
            rect,
            radii,
            blur_radius,
            filters,
            clip,
        } => apply_backdrop_filters(
            target,
            w,
            h,
            scale_rect(*rect, scale),
            scale_radii(*radii, scale),
            scale_filter_ops(merge_filter_ops(*blur_radius, *filters), scale),
            sc(*clip),
        ),
        DrawCommand::FillRect {
            rect,
            radii,
            color,
            clip,
        } => fill_rounded_rect_linear(
            target,
            w,
            h,
            scale_rect(*rect, scale),
            scale_radii(*radii, scale),
            *color,
            sc(*clip),
        ),
        DrawCommand::FillGradient {
            rect,
            radii,
            gradient,
            arc,
            blend_mode,
            clip,
        } => paint_gradient_rect_blended(
            target,
            w,
            h,
            scale_rect(*rect, scale),
            scale_radii(*radii, scale),
            gradient,
            *arc,
            *blend_mode,
            sc(*clip),
        ),
        DrawCommand::BackgroundImage {
            ..
        } => draw_bg_image(target, w, h, cmd, scale),
        DrawCommand::Border {
            rect,
            radii,
            borders,
            clip,
        } => paint_borders(
            target,
            w,
            h,
            scale_rect(*rect, scale),
            scale_radii(*radii, scale),
            scale_borders(*borders, scale),
            sc(*clip),
        ),
        DrawCommand::Image {
            rect,
            radii,
            image,
            object_fit,
            object_position,
            clip,
        } => paint_image_rect_pos(
            target,
            w,
            h,
            scale_rect(*rect, scale),
            scale_radii(*radii, scale),
            image,
            *object_fit,
            *object_position,
            sc(*clip),
        ),
        _ => {}
    }
}

fn draw_bg_image(target: &mut [u8], w: u32, h: u32, cmd: &DrawCommand, scale: f32) {
    let DrawCommand::BackgroundImage {
        rect,
        radii,
        origin_rect,
        image,
        size,
        position,
        repeat,
        attachment,
        blend_mode,
        clip,
    } = cmd
    else {
        return;
    };
    let scaled_size = match *size {
        crate::ir::BgSize::Px(sw, sh) => {
            crate::ir::BgSize::Px(sw.map(|v| v * scale), sh.map(|v| v * scale))
        }
        other => other,
    };
    paint_background_image(
        target,
        w,
        h,
        scale_rect(*rect, scale),
        scale_radii(*radii, scale),
        scale_rect(*origin_rect, scale),
        image,
        scaled_size,
        *position,
        *repeat,
        *attachment,
        *blend_mode,
        clip.map(|c| scale_rect(c, scale)),
    );
}
