//! Immutable shared intermediate representation (IR) across CSS, layout, paint, GPU, and UI.

use std::sync::Arc;

mod color;
mod effects;
mod geometry;
mod style;

pub use self::color::{Color, ColorSpace, Gradient, GradientStop};
pub use self::effects::{
    BoxShadow, DropShadow, MaskSpec, OverflowWrap, RgbaImage, ScrollbarStyle, ScrollbarWidth,
    TextAaMode, TextAlign, TextOverflow, TextShadow, TextStyle, WhiteSpace,
};
pub use self::geometry::{
    BorderSide, Borders, CornerRadii, EdgeSizes, LineStyle, NodeId, Outline, Rect, Transform2D,
};
pub use self::style::{
    AlignMode, BoxSizing, ComputedStyle, ContainerType, CursorKind, DisplayMode, FlexDirection,
    JustifyMode, ObjectFit, OverflowMode, PositionMode, TransitionSpec,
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
