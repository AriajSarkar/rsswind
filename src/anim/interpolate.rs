//! Typed animation value representation and color-space interpolation helpers.

use super::easing::lerp_f32;
use crate::ir::{Color, ColorSpace};
use crate::paint::color_math::{HueArc, interpolate_color as paint_interpolate_color};

/// CSS `@property` syntax kinds supported for typed interpolation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PropertySyntax {
    Color,
    Length,
    Number,
    Angle,
    Percentage,
}

/// Typed animatable value for CSS transitions, `@keyframes`, and `@property`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AnimValue {
    /// Color value interpolated in `space`.
    Color {
        value: Color,
        space: ColorSpace,
    },
    /// Length in logical pixels.
    Length(f32),
    /// Unitless number (e.g. `opacity`, `scale`, custom counter).
    Number(f32),
    /// Angle in degrees.
    AngleDeg(f32),
    /// Percentage value (`0.0..=100.0` or unbounded).
    Percentage(f32),
}

impl AnimValue {
    /// Returns the matching [`PropertySyntax`] kind for this value.
    #[must_use]
    pub const fn syntax(self) -> PropertySyntax {
        match self {
            Self::Color {
                ..
            } => PropertySyntax::Color,
            Self::Length(_) => PropertySyntax::Length,
            Self::Number(_) => PropertySyntax::Number,
            Self::AngleDeg(_) => PropertySyntax::Angle,
            Self::Percentage(_) => PropertySyntax::Percentage,
        }
    }
}

/// Interpolates two matching [`AnimValue`] values. Returns `None` on mismatched syntax kinds.
#[must_use]
pub fn interpolate_value(from: AnimValue, to: AnimValue, t: f32) -> Option<AnimValue> {
    match (from, to) {
        (
            AnimValue::Color {
                value: c0,
                space,
            },
            AnimValue::Color {
                value: c1,
                ..
            },
        ) => Some(AnimValue::Color {
            value: interpolate_color(c0, c1, t, space),
            space,
        }),
        (AnimValue::Length(a), AnimValue::Length(b)) => Some(AnimValue::Length(lerp_f32(a, b, t))),
        (AnimValue::Number(a), AnimValue::Number(b)) => Some(AnimValue::Number(lerp_f32(a, b, t))),
        (AnimValue::AngleDeg(a), AnimValue::AngleDeg(b)) => {
            Some(AnimValue::AngleDeg(lerp_f32(a, b, t)))
        }
        (AnimValue::Percentage(a), AnimValue::Percentage(b)) => {
            Some(AnimValue::Percentage(lerp_f32(a, b, t)))
        }
        _ => None,
    }
}

/// Interpolates two linear-sRGB [`Color`] values inside `space` (reuses `paint::color_math`
/// including gamut mapping and achromatic `Oklch` hue guards).
#[must_use]
pub fn interpolate_color(from: Color, to: Color, t: f32, space: ColorSpace) -> Color {
    paint_interpolate_color(from, to, t, space, HueArc::Shorter)
}

/// Interpolates two linear-sRGB [`Color`] values using an explicit [`HueArc`] direction.
#[must_use]
pub fn interpolate_color_with_arc(
    from: Color,
    to: Color,
    t: f32,
    space: ColorSpace,
    arc: HueArc,
) -> Color {
    paint_interpolate_color(from, to, t, space, arc)
}
