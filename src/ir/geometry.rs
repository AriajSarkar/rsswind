//! Geometry, box-edge, border, outline, and 2D transform IR types.

use super::Color;

/// Unique node identifier within a document or layout tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeId(pub u64);

/// Axis-aligned rectangle in logical pixels.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub const ZERO: Self = Self {
        x: 0.0,
        y: 0.0,
        width: 0.0,
        height: 0.0,
    };

    #[must_use]
    pub fn contains(self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.width && py >= self.y && py <= self.y + self.height
    }
}

/// Per-edge lengths in logical pixels.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct EdgeSizes {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

impl EdgeSizes {
    pub const ZERO: Self = Self::all(0.0);

    #[must_use]
    pub const fn all(v: f32) -> Self {
        Self {
            top: v,
            right: v,
            bottom: v,
            left: v,
        }
    }

    #[must_use]
    pub const fn xy(x: f32, y: f32) -> Self {
        Self {
            top: y,
            right: x,
            bottom: y,
            left: x,
        }
    }
}

/// Per-corner border radii in logical pixels.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct CornerRadii {
    pub top_left: f32,
    pub top_right: f32,
    pub bottom_right: f32,
    pub bottom_left: f32,
}

impl CornerRadii {
    pub const ZERO: Self = Self::all(0.0);

    #[must_use]
    pub const fn all(v: f32) -> Self {
        Self {
            top_left: v,
            top_right: v,
            bottom_right: v,
            bottom_left: v,
        }
    }
}

/// Stroke style for borders, outlines, and text decorations.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum LineStyle {
    #[default]
    None,
    Solid,
    Dashed,
    Dotted,
    Double,
    Wavy,
}

/// Single border edge specification.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct BorderSide {
    pub width: f32,
    pub color: Color,
    pub style: LineStyle,
}

/// Four-sided border specification.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Borders {
    pub top: BorderSide,
    pub right: BorderSide,
    pub bottom: BorderSide,
    pub left: BorderSide,
}

/// Layout-free outline drawn outside the border box.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Outline {
    pub width: f32,
    pub offset: f32,
    pub color: Color,
    pub style: LineStyle,
}

/// 2D/3D CSS transform components (`scale` defaults to `1.0`, `origin` defaults to `0.5`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transform2D {
    pub translate_x: f32,
    pub translate_y: f32,
    pub translate_z: f32,
    /// Relative translation fraction of element size (`-0.5` = `-50%`).
    pub translate_x_pct: f32,
    pub translate_y_pct: f32,
    pub scale_x: f32,
    pub scale_y: f32,
    pub scale_z: f32,
    pub rotate_deg: f32,
    pub rotate_x_deg: f32,
    pub rotate_y_deg: f32,
    pub skew_x_deg: f32,
    pub skew_y_deg: f32,
    pub perspective_px: f32,
    pub matrix3d: Option<[f32; 16]>,
    pub origin_x: f32,
    pub origin_y: f32,
}

impl Transform2D {
    pub const IDENTITY: Self = Self {
        translate_x: 0.0,
        translate_y: 0.0,
        translate_z: 0.0,
        translate_x_pct: 0.0,
        translate_y_pct: 0.0,
        scale_x: 1.0,
        scale_y: 1.0,
        scale_z: 1.0,
        rotate_deg: 0.0,
        rotate_x_deg: 0.0,
        rotate_y_deg: 0.0,
        skew_x_deg: 0.0,
        skew_y_deg: 0.0,
        perspective_px: 0.0,
        matrix3d: None,
        origin_x: 0.5,
        origin_y: 0.5,
    };

    #[must_use]
    pub fn is_identity(self) -> bool {
        self.translate_x == 0.0
            && self.translate_y == 0.0
            && self.translate_z == 0.0
            && self.translate_x_pct == 0.0
            && self.translate_y_pct == 0.0
            && (self.scale_x - 1.0).abs() <= f32::EPSILON
            && (self.scale_y - 1.0).abs() <= f32::EPSILON
            && (self.scale_z - 1.0).abs() <= f32::EPSILON
            && self.rotate_deg == 0.0
            && self.rotate_x_deg == 0.0
            && self.rotate_y_deg == 0.0
            && self.skew_x_deg == 0.0
            && self.skew_y_deg == 0.0
            && self.perspective_px == 0.0
            && self.matrix3d.is_none()
    }
}

impl Default for Transform2D {
    fn default() -> Self {
        Self::IDENTITY
    }
}
