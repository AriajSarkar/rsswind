//! Layout mode enums and the unified [`ComputedStyle`] record.

use super::{
    Borders, BoxShadow, Color, CornerRadii, DropShadow, EdgeSizes, Gradient, MaskSpec, Outline,
    ScrollbarStyle, TextAaMode, TextStyle, Transform2D,
};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum DisplayMode {
    #[default]
    Block,
    Flex,
    Grid,
    None,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum FlexDirection {
    #[default]
    Row,
    Column,
    RowReverse,
    ColumnReverse,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum AlignMode {
    #[default]
    Stretch,
    Start,
    Center,
    End,
    Baseline,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum JustifyMode {
    #[default]
    Start,
    Center,
    End,
    SpaceBetween,
    SpaceAround,
    SpaceEvenly,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum PositionMode {
    #[default]
    Static,
    Relative,
    Absolute,
    Fixed,
    Sticky,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum OverflowMode {
    #[default]
    Visible,
    Hidden,
    Scroll,
    Auto,
    Clip,
}

/// Container query containment type (`container-type`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum ContainerType {
    #[default]
    Normal,
    InlineSize,
    Size,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum BoxSizing {
    #[default]
    BorderBox,
    ContentBox,
}

/// Replaced-element scaling mode (`object-fit`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum ObjectFit {
    #[default]
    Fill,
    Contain,
    Cover,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum CursorKind {
    #[default]
    Default,
    Pointer,
    Text,
    NotAllowed,
    Grab,
    Grabbing,
    EwResize,
    NsResize,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct TransitionSpec {
    pub property: String,
    pub duration_ms: f32,
    pub delay_ms: f32,
    pub timing: String,
}

/// Fully resolved CSS + Tailwind v4.3.5 style properties for one node.
#[derive(Debug, Clone, PartialEq)]
#[allow(clippy::struct_excessive_bools)]
pub struct ComputedStyle {
    pub display: DisplayMode,
    pub flex_direction: FlexDirection,
    pub flex_wrap: bool,
    pub flex_grow: f32,
    pub flex_shrink: f32,
    pub align_items: AlignMode,
    pub justify_content: JustifyMode,
    pub grid_columns: u16,
    pub gap: [f32; 2],
    pub box_sizing: BoxSizing,
    pub width: Option<f32>,
    pub height: Option<f32>,
    pub min_width: Option<f32>,
    pub min_height: Option<f32>,
    pub max_width: Option<f32>,
    pub max_height: Option<f32>,
    /// Percentage dimensions as normalized fractions (`1.0` = `100%`, `0.5` = `50%`).
    pub width_pct: Option<f32>,
    pub height_pct: Option<f32>,
    pub min_width_pct: Option<f32>,
    pub min_height_pct: Option<f32>,
    pub max_width_pct: Option<f32>,
    pub max_height_pct: Option<f32>,
    pub aspect_ratio: Option<f32>,
    pub padding: EdgeSizes,
    pub margin: EdgeSizes,
    pub inset: [Option<f32>; 4],
    /// Percentage inset `[top, right, bottom, left]` as normalized fractions (`0.5` = `50%`).
    pub inset_pct: [Option<f32>; 4],
    pub position: PositionMode,
    pub z_index: Option<i32>,
    pub isolate: bool,
    pub overflow_x: OverflowMode,
    pub overflow_y: OverflowMode,
    pub background: Color,
    pub gradients: Vec<Gradient>,
    pub borders: Borders,
    pub radii: CornerRadii,
    pub outline: Outline,
    pub box_shadows: Vec<BoxShadow>,
    pub drop_shadows: Vec<DropShadow>,
    pub opacity: f32,
    pub backdrop_blur: f32,
    pub blur: f32,
    pub mask: MaskSpec,
    pub clip_rounded: Option<CornerRadii>,
    pub scrollbar: ScrollbarStyle,
    pub zoom: f32,
    pub transform: Transform2D,
    pub text: TextStyle,
    pub text_aa: TextAaMode,
    pub cursor: CursorKind,
    pub object_fit: ObjectFit,
    pub user_select_none: bool,
    pub pointer_events_none: bool,
    pub container_type: ContainerType,
    pub container_names: Vec<String>,
    pub transitions: Vec<TransitionSpec>,
}

impl Default for ComputedStyle {
    fn default() -> Self {
        Self {
            display: DisplayMode::Block,
            flex_direction: FlexDirection::Row,
            flex_wrap: false,
            flex_grow: 0.0,
            flex_shrink: 1.0,
            align_items: AlignMode::Stretch,
            justify_content: JustifyMode::Start,
            grid_columns: 0,
            gap: [0.0, 0.0],
            box_sizing: BoxSizing::BorderBox,
            width: None,
            height: None,
            min_width: None,
            min_height: None,
            max_width: None,
            max_height: None,
            width_pct: None,
            height_pct: None,
            min_width_pct: None,
            min_height_pct: None,
            max_width_pct: None,
            max_height_pct: None,
            aspect_ratio: None,
            padding: EdgeSizes::ZERO,
            margin: EdgeSizes::ZERO,
            inset: [None; 4],
            inset_pct: [None; 4],
            position: PositionMode::Static,
            z_index: None,
            isolate: false,
            overflow_x: OverflowMode::Visible,
            overflow_y: OverflowMode::Visible,
            background: Color::TRANSPARENT,
            gradients: Vec::new(),
            borders: Borders::default(),
            radii: CornerRadii::ZERO,
            outline: Outline::default(),
            box_shadows: Vec::new(),
            drop_shadows: Vec::new(),
            opacity: 1.0,
            backdrop_blur: 0.0,
            blur: 0.0,
            mask: MaskSpec::None,
            clip_rounded: None,
            scrollbar: ScrollbarStyle::default(),
            zoom: 1.0,
            transform: Transform2D::IDENTITY,
            text: TextStyle::default(),
            text_aa: TextAaMode::GrayscaleStemDarkened,
            cursor: CursorKind::Default,
            object_fit: ObjectFit::Fill,
            user_select_none: false,
            pointer_events_none: false,
            container_type: ContainerType::Normal,
            container_names: Vec::new(),
            transitions: Vec::new(),
        }
    }
}
