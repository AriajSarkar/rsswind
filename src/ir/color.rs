//! Color representation, modern color-space constructors, and gradient definitions.

use color::{AlphaColor, DisplayP3, LinearSrgb, Oklab, Oklch, Srgb};

/// Interpolation and authoring color space.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum ColorSpace {
    #[default]
    Srgb,
    LinearSrgb,
    Oklab,
    Oklch,
    DisplayP3,
}

/// Color stored in linear-light sRGB `[r, g, b, a]` (unpremultiplied).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color {
    pub const TRANSPARENT: Self = Self::from_linear_srgb(0.0, 0.0, 0.0, 0.0);
    pub const BLACK: Self = Self::from_linear_srgb(0.0, 0.0, 0.0, 1.0);
    pub const WHITE: Self = Self::from_linear_srgb(1.0, 1.0, 1.0, 1.0);

    #[must_use]
    pub const fn from_linear_srgb(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self {
            r,
            g,
            b,
            a,
        }
    }

    #[must_use]
    pub fn from_srgb(r: f32, g: f32, b: f32, a: f32) -> Self {
        let lin = AlphaColor::<Srgb>::new([r, g, b, a]).convert::<LinearSrgb>();
        Self::from_linear_srgb(lin.components[0], lin.components[1], lin.components[2], a)
    }

    #[must_use]
    pub fn from_srgb_u8(r: u8, g: u8, b: u8, a: u8) -> Self {
        let lin = AlphaColor::<Srgb>::from_rgba8(r, g, b, a).convert::<LinearSrgb>();
        Self::from_linear_srgb(
            lin.components[0],
            lin.components[1],
            lin.components[2],
            lin.components[3],
        )
    }

    #[must_use]
    pub fn from_oklab(l: f32, a_axis: f32, b_axis: f32, alpha: f32) -> Self {
        let lin = AlphaColor::<Oklab>::new([l, a_axis, b_axis, alpha]).convert::<LinearSrgb>();
        Self::from_linear_srgb(lin.components[0], lin.components[1], lin.components[2], alpha)
    }

    #[must_use]
    pub fn from_oklch(l: f32, c: f32, h_deg: f32, alpha: f32) -> Self {
        let lin = AlphaColor::<Oklch>::new([l, c, h_deg, alpha]).convert::<LinearSrgb>();
        Self::from_linear_srgb(lin.components[0], lin.components[1], lin.components[2], alpha)
    }

    #[must_use]
    pub fn from_display_p3(r: f32, g: f32, b: f32, a: f32) -> Self {
        let lin = AlphaColor::<DisplayP3>::new([r, g, b, a]).convert::<LinearSrgb>();
        Self::from_linear_srgb(lin.components[0], lin.components[1], lin.components[2], a)
    }

    #[must_use]
    pub const fn to_linear_array(self) -> [f32; 4] {
        [self.r, self.g, self.b, self.a]
    }

    #[must_use]
    pub fn to_rgba8_straight(self) -> [u8; 4] {
        let c = AlphaColor::<LinearSrgb>::new([self.r, self.g, self.b, self.a])
            .convert::<Srgb>()
            .to_rgba8();
        [c.r, c.g, c.b, c.a]
    }

    #[must_use]
    pub fn to_rgba8_premultiplied(self) -> [u8; 4] {
        let c = AlphaColor::<LinearSrgb>::new([self.r, self.g, self.b, self.a])
            .convert::<Srgb>()
            .premultiply()
            .to_rgba8();
        [c.r, c.g, c.b, c.a]
    }
}

impl Default for Color {
    fn default() -> Self {
        Self::TRANSPARENT
    }
}

/// Single color stop in a gradient (`position` typically in `0.0..=1.0`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GradientStop {
    pub color: Color,
    pub position: f32,
}

/// Polar hue interpolation arc shared across CSS color-mix, gradients, and animations.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum HueArc {
    #[default]
    Shorter,
    Longer,
    Increasing,
    Decreasing,
}

/// CSS linear, radial, or conic gradient definition.
#[derive(Debug, Clone, PartialEq)]
pub enum Gradient {
    Linear {
        angle_deg: f32,
        space: ColorSpace,
        hue_arc: HueArc,
        repeating: bool,
        stops: Vec<GradientStop>,
    },
    Radial {
        center: [f32; 2],
        radius: f32,
        radial_circle: bool,
        space: ColorSpace,
        hue_arc: HueArc,
        repeating: bool,
        stops: Vec<GradientStop>,
    },
    Conic {
        from_angle_deg: f32,
        center: [f32; 2],
        space: ColorSpace,
        hue_arc: HueArc,
        repeating: bool,
        stops: Vec<GradientStop>,
    },
}
