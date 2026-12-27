//! Shadows, masking, scrollbar styling, and typography IR types.

use super::{Color, CornerRadii, Gradient, LineStyle};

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

/// Mask evaluation mode (`mask-mode`, CSS Masking 1 / Tailwind v4.1).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum MaskMode {
    #[default]
    Alpha,
    Luminance,
}

/// Mask specification (`mask-*`, Tailwind v4.1).
#[derive(Debug, Clone, Default, PartialEq)]
pub enum MaskSpec {
    #[default]
    None,
    LinearGradient(Gradient),
    RadialGradient(Gradient),
    ConicGradient(Gradient),
    RoundedRect(CornerRadii),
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
    PreWrap,
    PreLine,
}

/// Bitflag constants for [`TextStyle::decoration_line`].
pub const TEXT_DECO_UNDERLINE: u8 = 1;
pub const TEXT_DECO_LINE_THROUGH: u8 = 2;
pub const TEXT_DECO_OVERLINE: u8 = 4;
/// Text casing transformation (`text-transform`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum TextTransform {
    #[default]
    None,
    Uppercase,
    Lowercase,
    Capitalize,
}

/// Word-breaking strategy (`word-break`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum WordBreak {
    #[default]
    Normal,
    BreakAll,
    BreakWord,
}

/// Compositing filter operations shared by `filter` and `backdrop-filter`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FilterOps {
    pub blur: f32,
    pub brightness: f32,
    pub contrast: f32,
    pub grayscale: f32,
    pub saturate: f32,
    pub invert: f32,
    pub sepia: f32,
    pub hue_rotate_deg: f32,
    pub opacity: f32,
}
impl Default for FilterOps {
    fn default() -> Self {
        Self {
            blur: 0.0,
            brightness: 1.0,
            contrast: 1.0,
            grayscale: 0.0,
            saturate: 1.0,
            invert: 0.0,
            sepia: 0.0,
            hue_rotate_deg: 0.0,
            opacity: 1.0,
        }
    }
}
impl FilterOps {
    #[must_use]
    pub fn has_color_matrix(self) -> bool {
        (self.brightness - 1.0).abs() > 1e-4
            || (self.contrast - 1.0).abs() > 1e-4
            || self.grayscale.abs() > 1e-4
            || (self.saturate - 1.0).abs() > 1e-4
            || self.invert.abs() > 1e-4
            || self.sepia.abs() > 1e-4
            || self.hue_rotate_deg.abs() > 1e-4
            || (self.opacity - 1.0).abs() > 1e-4
    }

    #[must_use]
    pub fn is_identity(self) -> bool {
        self.blur.abs() <= 1e-4 && !self.has_color_matrix()
    }
}

/// CSS `mix-blend-mode` / `background-blend-mode` compositing mode (W3C L2 + Apple/Chromium plus-*).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum BlendMode {
    #[default]
    Normal,
    Multiply,
    Screen,
    Overlay,
    Darken,
    Lighten,
    ColorDodge,
    ColorBurn,
    HardLight,
    SoftLight,
    Difference,
    Exclusion,
    Hue,
    Saturation,
    Color,
    Luminosity,
    PlusDarker,
    PlusLighter,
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
    Justify,
}

/// Line-wrapping behavior (`text-wrap`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum TextWrap {
    #[default]
    Wrap,
    Nowrap,
    Balance,
    Pretty,
}

/// Half-leading trimming mode (`text-box-trim`, CSS Inline Layout 3).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum TextBoxTrim {
    #[default]
    None,
    Start,
    End,
    Both,
}

/// Glyph-metric trim edge (`text-box-edge`, CSS Inline Layout 3).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum TextBoxEdge {
    #[default]
    Auto,
    CapAlphabetic,
    ExAlphabetic,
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
    pub text_wrap: TextWrap,
    pub text_box_trim: TextBoxTrim,
    pub text_box_edge: TextBoxEdge,
    pub text_overflow: TextOverflow,
    pub text_align: TextAlign,
    pub decoration_line: u8,
    pub decoration_color: Option<Color>,
    pub decoration_style: LineStyle,
    pub decoration_thickness: Option<f32>,
    pub decoration_thickness_from_font: bool,
    pub decoration_skip_ink: bool,
    pub decoration_offset: Option<f32>,
    pub font_stretch_pct: f32,
    pub list_style_type: super::ListStyleType,
    pub list_style_position: super::ListStylePosition,
    pub hyphens: super::HyphensMode,
    pub text_transform: TextTransform,
    pub word_break: WordBreak,
    pub line_clamp: Option<u16>,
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
            text_wrap: TextWrap::Wrap,
            text_box_trim: TextBoxTrim::None,
            text_box_edge: TextBoxEdge::Auto,
            text_overflow: TextOverflow::Clip,
            text_align: TextAlign::Left,
            decoration_line: 0,
            decoration_color: None,
            decoration_style: LineStyle::Solid,
            decoration_thickness: None,
            decoration_thickness_from_font: false,
            decoration_skip_ink: true,
            decoration_offset: None,
            font_stretch_pct: 100.0,
            list_style_type: super::ListStyleType::None,
            list_style_position: super::ListStylePosition::Outside,
            hyphens: super::HyphensMode::Manual,
            text_transform: TextTransform::None,
            word_break: WordBreak::Normal,
            line_clamp: None,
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
