//! Scaling helpers for `HiDPI` rasterization in [`super::scene_draw`] and [`super::scene_layer`].

use crate::ir::{BorderSide, Borders, CornerRadii, Rect, Transform2D};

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
        translate_z: transform.translate_z * scale,
        perspective_px: transform.perspective_px * scale,
        ..transform
    }
}

pub(super) fn scale_side(side: BorderSide, scale: f32) -> BorderSide {
    BorderSide {
        width: side.width * scale,
        ..side
    }
}

pub(super) fn scale_borders(borders: Borders, scale: f32) -> Borders {
    Borders {
        top: scale_side(borders.top, scale),
        right: scale_side(borders.right, scale),
        bottom: scale_side(borders.bottom, scale),
        left: scale_side(borders.left, scale),
    }
}
