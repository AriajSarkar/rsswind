//! Typed animation value representation and color-space interpolation helpers.

use color::{AlphaColor, DisplayP3, LinearSrgb, Oklab, Oklch, Srgb};

use super::easing::lerp_f32;
use crate::ir::{Color, ColorSpace};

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

/// Interpolates two linear-sRGB [`Color`] values inside the requested [`ColorSpace`].
#[must_use]
pub fn interpolate_color(from: Color, to: Color, t: f32, space: ColorSpace) -> Color {
    let a = AlphaColor::<LinearSrgb>::new(from.to_linear_array());
    let b = AlphaColor::<LinearSrgb>::new(to.to_linear_array());
    let alpha = lerp_f32(from.a, to.a, t);

    let out = match space {
        ColorSpace::LinearSrgb => AlphaColor::<LinearSrgb>::new([
            lerp_f32(from.r, to.r, t),
            lerp_f32(from.g, to.g, t),
            lerp_f32(from.b, to.b, t),
            alpha,
        ]),
        ColorSpace::Srgb => {
            let c0 = a.convert::<Srgb>().components;
            let c1 = b.convert::<Srgb>().components;
            AlphaColor::<Srgb>::new([
                lerp_f32(c0[0], c1[0], t),
                lerp_f32(c0[1], c1[1], t),
                lerp_f32(c0[2], c1[2], t),
                alpha,
            ])
            .convert::<LinearSrgb>()
        }
        ColorSpace::Oklab => {
            let c0 = a.convert::<Oklab>().components;
            let c1 = b.convert::<Oklab>().components;
            AlphaColor::<Oklab>::new([
                lerp_f32(c0[0], c1[0], t),
                lerp_f32(c0[1], c1[1], t),
                lerp_f32(c0[2], c1[2], t),
                alpha,
            ])
            .convert::<LinearSrgb>()
        }
        ColorSpace::Oklch => {
            let c0 = a.convert::<Oklch>().components;
            let c1 = b.convert::<Oklch>().components;
            let hue = lerp_hue_shortest(c0[2], c1[2], t);
            AlphaColor::<Oklch>::new([
                lerp_f32(c0[0], c1[0], t),
                lerp_f32(c0[1], c1[1], t),
                hue,
                alpha,
            ])
            .convert::<LinearSrgb>()
        }
        ColorSpace::DisplayP3 => {
            let c0 = a.convert::<DisplayP3>().components;
            let c1 = b.convert::<DisplayP3>().components;
            AlphaColor::<DisplayP3>::new([
                lerp_f32(c0[0], c1[0], t),
                lerp_f32(c0[1], c1[1], t),
                lerp_f32(c0[2], c1[2], t),
                alpha,
            ])
            .convert::<LinearSrgb>()
        }
    };

    Color::from_linear_srgb(
        out.components[0],
        out.components[1],
        out.components[2],
        out.components[3],
    )
}

fn lerp_hue_shortest(h0: f32, h1: f32, t: f32) -> f32 {
    let mut delta = (h1 - h0).rem_euclid(360.0);
    if delta > 180.0 {
        delta -= 360.0;
    }
    (h0 + delta * t).rem_euclid(360.0)
}
