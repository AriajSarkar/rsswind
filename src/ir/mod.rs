//! Immutable shared intermediate representation (IR) across CSS, layout, paint, GPU, and UI.

use std::sync::Arc;

mod color;
mod effects;
mod geometry;
mod interaction;
mod phase8;
mod style;
mod style_enums;

pub use self::color::{Color, ColorSpace, Gradient, GradientStop, HueArc};
pub use self::effects::{
    BlendMode, BoxShadow, DropShadow, FilterOps, MaskMode, MaskSpec, OverflowWrap, RgbaImage,
    TEXT_DECO_LINE_THROUGH, TEXT_DECO_OVERLINE, TEXT_DECO_UNDERLINE, TextAaMode, TextAlign,
    TextBoxEdge, TextBoxTrim, TextOverflow, TextShadow, TextStyle, TextTransform, TextWrap,
    WhiteSpace, WordBreak,
};
pub use self::geometry::{
    BorderSide, Borders, CornerRadii, EdgeSizes, LineStyle, NodeId, Outline, Rect, Transform2D,
};
pub use self::interaction::{
    BackgroundClip, OverscrollBehavior, ResizeMode, ScrollBehavior, ScrollSnapAlign,
    ScrollSnapType, ScrollbarStyle, ScrollbarWidth, UserSelect,
};
pub use self::phase8::{
    AppearanceMode, BgAttachment, BgRepeat, BgSize, ForcedColorAdjust, HyphensMode,
    ListStylePosition, ListStyleType, MaskComposite, RingSpec, WillChange,
};
pub use self::style::{
    AlignMode, AnimDirection, AnimFillMode, AnimPlayState, AnimationSpec, BoxSizing, ComputedStyle,
    ContainerType, CursorKind, DisplayMode, FlexDirection, GridAutoFlow, GridSpan, GridTrack,
    IntrinsicSize, JustifyMode, ObjectFit, OverflowMode, PositionMode, TransitionSpec,
    VerticalAlign, Visibility,
};

/// Resolved layout and style output consumed by paint, hit-testing, and accessibility.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedNode {
    pub id: NodeId,
    pub parent: Option<NodeId>,
    pub bounds: Rect,
    pub clip_rect: Option<Rect>,
    pub scroll_offset: [f32; 2],
    pub content_size: [f32; 2],
    pub style: ComputedStyle,
    pub text: Option<String>,
    pub image: Option<Arc<RgbaImage>>,
    pub children: Vec<NodeId>,
}

/// Entry in CSS stacking order for painting and hit-testing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StackingItem {
    pub node_id: NodeId,
    pub z_index: i32,
    pub creates_context: bool,
    pub paint_order: u32,
    pub bounds: Rect,
    pub clip_rect: Option<Rect>,
}

/// Severity level for CSS/layout diagnostics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DiagnosticSeverity {
    Warning,
    Unsupported,
}

/// Explicit warning emitted for unsupported CSS properties or values (never silently fail black).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub severity: DiagnosticSeverity,
    pub property: String,
    pub value: String,
    pub message: String,
}
