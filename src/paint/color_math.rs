//! Linear-light sRGB, Oklab/Oklch conversions, gamut mapping, and hue-arc interpolation.

use color::{AlphaColor, DisplayP3, HueDirection, LinearSrgb, Oklab, Oklch, Srgb};

use crate::ir::{Color, ColorSpace};

pub use super::gradient::{paint_gradient_rect, sample_gradient, sample_stops};

/// Hue interpolation arc direction per CSS Color 4.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum HueArc {
    /// Shortest angular arc (CSS default).
    #[default]
    Shorter,
    /// Longest angular arc.
    Longer,
    /// Always step in increasing hue direction.
    Increasing,
    /// Always step in decreasing hue direction.
    Decreasing,
}

impl HueArc {
    /// Converts this arc direction to `color::HueDirection`.
    #[must_use]
    pub const fn to_color_direction(self) -> HueDirection {
        match self {
            Self::Shorter => HueDirection::Shorter,
            Self::Longer => HueDirection::Longer,
            Self::Increasing => HueDirection::Increasing,
            Self::Decreasing => HueDirection::Decreasing,
        }
    }
}

/// Converts a single sRGB channel (`0.0..=1.0`) to linear light.
#[must_use]
pub fn srgb_to_linear_channel(v: f32) -> f32 {
    let x = v.clamp(0.0, 1.0);
    if x <= 0.040_45 {
        x / 12.92
    } else {
        ((x + 0.055) / 1.055).powf(2.4)
    }
}

/// Converts a linear-light channel (`0.0..=1.0`) to sRGB-encoded value.
#[must_use]
pub fn linear_to_srgb_channel(v: f32) -> f32 {
    let x = v.clamp(0.0, 1.0);
    if x <= 0.003_130_8 {
        x * 12.92
    } else {
        1.055 * x.powf(1.0 / 2.4) - 0.055
    }
}

/// Converts an 8-bit sRGB channel to linear light (`0.0..=1.0`).
#[must_use]
pub fn srgb_u8_to_linear(v: u8) -> f32 {
    srgb_to_linear_channel(f32::from(v) / 255.0)
}

/// Quantizes a linear-light channel (`0.0..=1.0`) to 8-bit sRGB.
#[must_use]
pub fn linear_to_srgb_u8(v: f32) -> u8 {
    let encoded = linear_to_srgb_channel(v) * 255.0 + 0.5;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    {
        encoded.clamp(0.0, 255.0) as u8
    }
}

/// Converts an IR [`Color`] (linear sRGB) to `Oklab` `[L, a, b, alpha]`.
#[must_use]
pub fn color_to_oklab(c: Color) -> [f32; 4] {
    AlphaColor::<LinearSrgb>::new(c.to_linear_array()).convert::<Oklab>().components
}

/// Converts an IR [`Color`] (linear sRGB) to `Oklch` `[L, C, h_deg, alpha]`.
#[must_use]
pub fn color_to_oklch(c: Color) -> [f32; 4] {
    AlphaColor::<LinearSrgb>::new(c.to_linear_array()).convert::<Oklch>().components
}

/// Converts `Oklab` `[L, a, b, alpha]` to gamut-mapped linear sRGB [`Color`].
#[must_use]
pub fn oklab_to_gamut_color(lightness: f32, a_axis: f32, b_axis: f32, alpha: f32) -> Color {
    let oklch = AlphaColor::<Oklab>::new([lightness, a_axis, b_axis, alpha]).convert::<Oklch>();
    let [ok_l, chroma, hue, out_alpha] = oklch.components;
    gamut_map_oklch(ok_l, chroma, hue, out_alpha)
}

/// Maps an `Oklch` color into linear sRGB gamut via chroma binary search.
#[must_use]
pub fn gamut_map_oklch(l: f32, c: f32, h_deg: f32, alpha: f32) -> Color {
    let l_clamped = l.clamp(0.0, 1.0);
    let a_clamped = alpha.clamp(0.0, 1.0);
    if l_clamped <= 0.0 {
        return Color::from_linear_srgb(0.0, 0.0, 0.0, a_clamped);
    }
    if l_clamped >= 1.0 {
        return Color::from_linear_srgb(1.0, 1.0, 1.0, a_clamped);
    }
    let initial = oklch_to_linear_raw(l_clamped, c.max(0.0), h_deg, a_clamped);
    if in_srgb_gamut(initial) {
        return initial;
    }
    let mut lo = 0.0_f32;
    let mut hi = c.max(0.0);
    for _ in 0..14 {
        let mid = f32::midpoint(lo, hi);
        if in_srgb_gamut(oklch_to_linear_raw(l_clamped, mid, h_deg, a_clamped)) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let mapped = oklch_to_linear_raw(l_clamped, lo, h_deg, a_clamped);
    Color::from_linear_srgb(
        mapped.r.clamp(0.0, 1.0),
        mapped.g.clamp(0.0, 1.0),
        mapped.b.clamp(0.0, 1.0),
        a_clamped,
    )
}

fn oklch_to_linear_raw(l: f32, c: f32, h_deg: f32, alpha: f32) -> Color {
    let lin = AlphaColor::<Oklch>::new([l, c, h_deg, alpha]).convert::<LinearSrgb>();
    Color::from_linear_srgb(lin.components[0], lin.components[1], lin.components[2], alpha)
}

fn in_srgb_gamut(c: Color) -> bool {
    const EPS: f32 = 1e-4;
    c.r >= -EPS
        && c.r <= 1.0 + EPS
        && c.g >= -EPS
        && c.g <= 1.0 + EPS
        && c.b >= -EPS
        && c.b <= 1.0 + EPS
}

/// Interpolates hue angles in degrees according to [`HueArc`].
#[must_use]
pub fn interpolate_hue(h1_deg: f32, h2_deg: f32, t: f32, arc: HueArc) -> f32 {
    let mut a = h1_deg.rem_euclid(360.0);
    let mut b = h2_deg.rem_euclid(360.0);
    let diff = b - a;
    match arc {
        HueArc::Shorter if diff > 180.0 => a += 360.0,
        HueArc::Shorter if diff < -180.0 => b += 360.0,
        HueArc::Longer if diff > 0.0 && diff < 180.0 => a += 360.0,
        HueArc::Longer if diff > -180.0 && diff <= 0.0 => b += 360.0,
        HueArc::Increasing if b < a => b += 360.0,
        HueArc::Decreasing if a < b => a += 360.0,
        _ => {}
    }
    (a + (b - a) * t).rem_euclid(360.0)
}

/// Interpolates between two IR [`Color`] values in `space` using `arc` for polar spaces.
#[must_use]
pub fn interpolate_color(
    start: Color,
    end: Color,
    amount: f32,
    space: ColorSpace,
    arc: HueArc,
) -> Color {
    let frac = amount.clamp(0.0, 1.0);
    if frac <= 0.0 {
        return start;
    }
    if frac >= 1.0 {
        return end;
    }
    match space {
        ColorSpace::Srgb => {
            let ca = AlphaColor::<LinearSrgb>::new(start.to_linear_array()).convert::<Srgb>();
            let cb = AlphaColor::<LinearSrgb>::new(end.to_linear_array()).convert::<Srgb>();
            clamp_color(ca.lerp_rect(cb, frac).convert::<LinearSrgb>().components)
        }
        ColorSpace::LinearSrgb => Color::from_linear_srgb(
            start.r + (end.r - start.r) * frac,
            start.g + (end.g - start.g) * frac,
            start.b + (end.b - start.b) * frac,
            start.a + (end.a - start.a) * frac,
        ),
        ColorSpace::Oklab => {
            let la = AlphaColor::<LinearSrgb>::new(start.to_linear_array()).convert::<Oklab>();
            let lb = AlphaColor::<LinearSrgb>::new(end.to_linear_array()).convert::<Oklab>();
            let mix = la.lerp_rect(lb, frac).components;
            oklab_to_gamut_color(mix[0], mix[1], mix[2], mix[3])
        }
        ColorSpace::Oklch => {
            let [l1, c1, h1, a1] = color_to_oklch(start);
            let [l2, c2, h2, a2] = color_to_oklch(end);
            let hue = if c1 <= 1e-4 {
                h2
            } else if c2 <= 1e-4 {
                h1
            } else {
                interpolate_hue(h1, h2, frac, arc)
            };
            gamut_map_oklch(
                l1 + (l2 - l1) * frac,
                c1 + (c2 - c1) * frac,
                hue,
                a1 + (a2 - a1) * frac,
            )
        }
        ColorSpace::DisplayP3 => {
            let pa = AlphaColor::<LinearSrgb>::new(start.to_linear_array()).convert::<DisplayP3>();
            let pb = AlphaColor::<LinearSrgb>::new(end.to_linear_array()).convert::<DisplayP3>();
            clamp_color(pa.lerp_rect(pb, frac).convert::<LinearSrgb>().components)
        }
    }
}

fn clamp_color(c: [f32; 4]) -> Color {
    Color::from_linear_srgb(
        c[0].clamp(0.0, 1.0),
        c[1].clamp(0.0, 1.0),
        c[2].clamp(0.0, 1.0),
        c[3].clamp(0.0, 1.0),
    )
}

/// Composites a straight linear-light `src` color with `coverage` over straight RGBA8 `dst`.
pub fn blend_pixel_linear(dst: &mut [u8], src: Color, coverage: f32) {
    let sa = (src.a * coverage).clamp(0.0, 1.0);
    if sa <= 0.0 || dst.len() < 4 {
        return;
    }
    let da = f32::from(dst[3]) / 255.0;
    let out_a = sa + da * (1.0 - sa);
    if out_a <= 1e-6 {
        dst[0..4].fill(0);
        return;
    }
    let inv = 1.0 - sa;
    let out_r = (src.r.clamp(0.0, 1.0) * sa + srgb_u8_to_linear(dst[0]) * da * inv) / out_a;
    let out_g = (src.g.clamp(0.0, 1.0) * sa + srgb_u8_to_linear(dst[1]) * da * inv) / out_a;
    let out_b = (src.b.clamp(0.0, 1.0) * sa + srgb_u8_to_linear(dst[2]) * da * inv) / out_a;
    dst[0] = linear_to_srgb_u8(out_r);
    dst[1] = linear_to_srgb_u8(out_g);
    dst[2] = linear_to_srgb_u8(out_b);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    {
        dst[3] = (out_a * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
    }
}
