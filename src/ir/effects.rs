//! Shadows, masking, scrollbar styling, and typography IR types.

use super::{Color, CornerRadii, Gradient};

/// Outer or inset rounded-rectangle box shadow.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct BoxShadow {
    pub offset_x: f32,
    pub offset_y: f32,
    pub blur: f32,
    pub spread: f32,
    pub color: Color,
    pub inset: bool,
}

/// Text glyph shadow (`text-shadow-*`, Tailwind v4.1).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct TextShadow {
    pub offset_x: f32,
    pub offset_y: f32,
    pub blur: f32,
    pub color: Color,
}

/// Colored alpha-silhouette drop shadow (`drop-shadow-*`, Tailwind v4.1).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct DropShadow {
    pub offset_x: f32,
    pub offset_y: f32,
    pub blur: f32,
    pub color: Color,
}

/// Alpha mask specification (`mask-*`, Tailwind v4.1).
#[derive(Debug, Clone, Default, PartialEq)]
pub enum MaskSpec {
    #[default]
    None,
    LinearGradient(Gradient),
    RadialGradient(Gradient),
    ConicGradient(Gradient),
    RoundedRect(CornerRadii),
}

/// Scrollbar thickness preset (`scrollbar-width`, Tailwind v4.3).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum ScrollbarWidth {
    #[default]
    Auto,
    Thin,
    None,
}

/// Overlay scrollbar styling (`scrollbar-*`, Tailwind v4.3).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ScrollbarStyle {
    pub width: ScrollbarWidth,
    pub thumb_color: Option<Color>,
    pub track_color: Option<Color>,
    pub gutter_stable: bool,
}

/// Line-breaking strategy (`overflow-wrap`, Tailwind v4.1).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum OverflowWrap {
    #[default]
    Normal,
    BreakWord,
    Anywhere,
}

/// Line-wrapping / whitespace handling (`white-space`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum WhiteSpace {
    #[default]
    Normal,
    Nowrap,
    Pre,
}

/// Overflow truncation behavior (`text-overflow`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum TextOverflow {
    #[default]
    Clip,
    Ellipsis,
}

/// Horizontal inline text alignment (`text-align`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum TextAlign {
    #[default]
    Left,
    Center,
    Right,
}

/// Decoded RGBA8 pixel buffer for raster images and app icons.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RgbaImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Resolved typography properties passed to `parley` and text painting.
#[derive(Debug, Clone, PartialEq)]
pub struct TextStyle {
    pub font_size: f32,
    pub line_height: Option<f32>,
    pub font_weight: u16,
    pub italic: bool,
    pub font_family: Option<String>,
    pub letter_spacing: f32,
    pub tab_size: f32,
    pub overflow_wrap: OverflowWrap,
    pub white_space: WhiteSpace,
    pub text_overflow: TextOverflow,
    pub text_align: TextAlign,
    pub features: Vec<([u8; 4], u32)>,
    pub color: Color,
    pub shadows: Vec<TextShadow>,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self {
            font_size: 16.0,
            line_height: None,
            font_weight: 400,
            italic: false,
            font_family: None,
            letter_spacing: 0.0,
            tab_size: 8.0,
            overflow_wrap: OverflowWrap::Normal,
            white_space: WhiteSpace::Normal,
            text_overflow: TextOverflow::Clip,
            text_align: TextAlign::Left,
            features: Vec::new(),
            color: Color::BLACK,
            shadows: Vec::new(),
        }
    }
}

/// Glyph anti-aliasing and stem-darkening mode.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum TextAaMode {
    #[default]
    GrayscaleStemDarkened,
    LcdSubpixelOpaque,
}
