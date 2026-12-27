//! Background sizing/repeat/attachment, mask compositing, ring, list, hyphens, and hint IR types.

use super::Color;

/// Background or mask image sizing rule (`background-size`, `mask-size`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum BgSize {
    #[default]
    Auto,
    Cover,
    Contain,
    /// Explicit `(width, height)` in pixels (`None` preserves aspect ratio / `auto`).
    Px(Option<f32>, Option<f32>),
    /// Explicit `(width, height)` as normalized fractions (`1.0` = `100%`).
    Pct(Option<f32>, Option<f32>),
}

/// Background or mask tiling mode (`background-repeat`, `mask-repeat`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum BgRepeat {
    #[default]
    Repeat,
    NoRepeat,
    RepeatX,
    RepeatY,
    Space,
    Round,
}

/// Background scrolling attachment (`background-attachment`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum BgAttachment {
    #[default]
    Scroll,
    Fixed,
    Local,
}

/// Mask layer compositing operator (`mask-composite`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum MaskComposite {
    #[default]
    Add,
    Subtract,
    Intersect,
    Exclude,
}

/// Dedicated focus/decorative ring specification (`ring-*`, `ring-offset-*`, `inset-ring-*`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct RingSpec {
    pub width: f32,
    pub color: Color,
    pub offset_width: f32,
    pub offset_color: Color,
    pub inset: bool,
}

/// Layer-promotion hint (`will-change`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum WillChange {
    #[default]
    Auto,
    ScrollPosition,
    Contents,
    Transform,
    Opacity,
}

/// Native widget appearance mode (`appearance`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum AppearanceMode {
    #[default]
    Auto,
    None,
}

/// High-contrast / forced-colors opt-out (`forced-color-adjust`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum ForcedColorAdjust {
    #[default]
    Auto,
    None,
}

/// List item marker style (`list-style-type`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum ListStyleType {
    #[default]
    None,
    Disc,
    Circle,
    Square,
    Decimal,
}

/// List marker placement (`list-style-position`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum ListStylePosition {
    #[default]
    Outside,
    Inside,
}

/// Hyphenation strategy (`hyphens`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum HyphensMode {
    #[default]
    Manual,
    None,
    Auto,
}
