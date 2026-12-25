//! Non-layer `DrawCommand` execution dispatched by [`super::scene`] with full `HiDPI` scaling.

use parley::{FontContext, LayoutContext};

use crate::ir::{BorderSide, Borders, CornerRadii, Outline, Rect, Transform2D};
use crate::layout::text::TextDirection;

use super::border::{paint_borders, paint_outline};
use super::color_math::paint_gradient_rect;
use super::display_list::DrawCommand;
use super::effects::apply_backdrop_blur;
use super::image::paint_image_rect;
use super::scrollbar::{
    compute_vertical_scrollbar, fill_rounded_rect_linear, paint_vertical_scrollbar,
};
use super::shadow::paint_box_shadow;
use super::text_paint::render_styled_text_physical;

pub(super) fn scale_rect(rect: Rect, scale: f32) -> Rect {
    Rect {
        x: rect.x * scale,
        y: rect.y * scale,
        width: rect.width * scale,
        height: rect.height * scale,
    }
}

pub(super) fn scale_radii(radii: CornerRadii, scale: f32) -> CornerRadii {
    CornerRadii {
        top_left: radii.top_left * scale,
        top_right: radii.top_right * scale,
        bottom_right: radii.bottom_right * scale,
        bottom_left: radii.bottom_left * scale,
    }
}

pub(super) fn scale_transform(transform: Transform2D, scale: f32) -> Transform2D {
    Transform2D {
        translate_x: transform.translate_x * scale,
        translate_y: transform.translate_y * scale,
        ..transform
    }
}

fn scale_side(side: BorderSide, scale: f32) -> BorderSide {
    BorderSide {
        width: side.width * scale,
        ..side
    }
}

fn scale_borders(borders: Borders, scale: f32) -> Borders {
    Borders {
        top: scale_side(borders.top, scale),
        right: scale_side(borders.right, scale),
        bottom: scale_side(borders.bottom, scale),
        left: scale_side(borders.left, scale),
    }
}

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
            clip,
        } => render_styled_text_physical(
            target,
            w,
            h,
            *bounds,
            text,
            style,
            *aa_mode,
            *clip,
            font_ctx,
            layout_ctx,
            scale,
            TextDirection::Auto,
        ),
        DrawCommand::OverlayScrollbar {
            ..
        } => draw_scrollbar(target, w, h, cmd, scale),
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
            clip,
        } => apply_backdrop_blur(
            target,
            w,
            h,
            scale_rect(*rect, scale),
            scale_radii(*radii, scale),
            blur_radius * scale,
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
            clip,
        } => paint_gradient_rect(
            target,
            w,
            h,
            scale_rect(*rect, scale),
            scale_radii(*radii, scale),
            gradient,
            *arc,
            sc(*clip),
        ),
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
            clip,
        } => paint_image_rect(
            target,
            w,
            h,
            scale_rect(*rect, scale),
            scale_radii(*radii, scale),
            image,
            *object_fit,
            sc(*clip),
        ),
        _ => {}
    }
}

fn draw_box_shadow(target: &mut [u8], w: u32, h: u32, cmd: &DrawCommand, scale: f32) {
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

fn draw_outline(target: &mut [u8], w: u32, h: u32, cmd: &DrawCommand, scale: f32) {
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

fn draw_scrollbar(target: &mut [u8], w: u32, h: u32, cmd: &DrawCommand, scale: f32) {
    let DrawCommand::OverlayScrollbar {
        viewport,
        content_height,
        scroll_y,
        style,
        hovered,
        clip,
    } = cmd
    else {
        return;
    };
    if let Some(geom) =
        compute_vertical_scrollbar(*viewport, *content_height, *scroll_y, *style, *hovered)
    {
        let mut sg = geom;
        sg.track = scale_rect(geom.track, scale);
        sg.thumb = scale_rect(geom.thumb, scale);
        sg.radius = geom.radius * scale;
        paint_vertical_scrollbar(
            target,
            w,
            h,
            sg,
            *style,
            *hovered,
            clip.map(|c| scale_rect(c, scale)),
        );
    }
}
