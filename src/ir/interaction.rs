//! Scroll, scrollbar, selection, resize, and background-clip IR types.

use super::Color;

/// Scrollbar thickness preset (`scrollbar-width`, Tailwind v4.3).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum ScrollbarWidth {
    #[default]
    Auto,
    Thin,
    None,
}

/// Overlay scrollbar styling (`scrollbar-*` and `::-webkit-scrollbar*`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ScrollbarStyle {
    pub width: ScrollbarWidth,
    pub thumb_color: Option<Color>,
    pub hover_thumb_color: Option<Color>,
    pub track_color: Option<Color>,
    pub gutter_stable: bool,
}

/// Text selection behavior (`user-select`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum UserSelect {
    #[default]
    Auto,
    None,
    Text,
    All,
}

/// Scroll chaining boundary behavior (`overscroll-behavior`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum OverscrollBehavior {
    #[default]
    Auto,
    Contain,
    None,
}

/// Programmatic/anchor scrolling animation mode (`scroll-behavior`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum ScrollBehavior {
    #[default]
    Auto,
    Smooth,
}

/// Scroll snapping axis and strictness (`scroll-snap-type`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum ScrollSnapType {
    #[default]
    None,
    XMandatory,
    XProximity,
    YMandatory,
    YProximity,
    BothMandatory,
    BothProximity,
}

/// Child snap alignment inside a scroll-snap container (`scroll-snap-align`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum ScrollSnapAlign {
    #[default]
    None,
    Start,
    End,
    Center,
}

/// Interactive resize handle mode (`resize`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum ResizeMode {
    #[default]
    None,
    Horizontal,
    Vertical,
    Both,
}

/// Background painting box (`background-clip`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum BackgroundClip {
    #[default]
    BorderBox,
    PaddingBox,
    ContentBox,
    Text,
}
