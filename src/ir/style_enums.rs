//! Layout mode enums and grid track placement types for [`super::ComputedStyle`].

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum DisplayMode {
    #[default]
    Block,
    Inline,
    InlineBlock,
    Contents,
    FlowRoot,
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
    LastBaseline,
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
    None,
    ScaleDown,
}

/// Element visibility (`visibility`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Visibility {
    #[default]
    Visible,
    Hidden,
    Collapse,
}

/// Explicit CSS Grid track sizing entry (`grid-template-columns` / `grid-template-rows`).
#[derive(Debug, Clone, PartialEq)]
pub enum GridTrack {
    Px(f32),
    Pct(f32),
    Fr(f32),
    Auto,
    MinContent,
    MaxContent,
    MinMax(Box<GridTrack>, Box<GridTrack>),
}

/// Grid item placement (`grid-column` / `grid-row`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct GridSpan {
    pub start: Option<i16>,
    pub end: Option<i16>,
    pub span: Option<u16>,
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

/// CSS intrinsic sizing keywords (`min-content`, `max-content`, `fit-content`, `auto`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum IntrinsicSize {
    #[default]
    Auto,
    MinContent,
    MaxContent,
    FitContent,
}

/// CSS Grid auto-placement flow (`grid-auto-flow`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum GridAutoFlow {
    #[default]
    Row,
    Column,
    RowDense,
    ColumnDense,
}

/// Inline vertical alignment (`vertical-align`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum VerticalAlign {
    #[default]
    Baseline,
    Top,
    Middle,
    Bottom,
    TextTop,
    TextBottom,
}

/// Playback direction for [`AnimationSpec`] (`animation-direction`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum AnimDirection {
    #[default]
    Normal,
    Reverse,
    Alternate,
    AlternateReverse,
}

/// Fill mode for [`AnimationSpec`] (`animation-fill-mode`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum AnimFillMode {
    #[default]
    None,
    Forwards,
    Backwards,
    Both,
}

/// Play state for [`AnimationSpec`] (`animation-play-state`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum AnimPlayState {
    #[default]
    Running,
    Paused,
}

/// Parsed CSS `@keyframes` animation specification (`animation*` properties).
#[derive(Debug, Clone, PartialEq)]
pub struct AnimationSpec {
    pub name: String,
    pub duration_ms: f32,
    pub timing: String,
    pub delay_ms: f32,
    /// `None` represents `infinite`.
    pub iteration_count: Option<u32>,
    pub direction: AnimDirection,
    pub fill_mode: AnimFillMode,
    pub play_state: AnimPlayState,
}

impl Default for AnimationSpec {
    fn default() -> Self {
        Self {
            name: String::new(),
            duration_ms: 0.0,
            timing: "ease".to_owned(),
            delay_ms: 0.0,
            iteration_count: Some(1),
            direction: AnimDirection::Normal,
            fill_mode: AnimFillMode::None,
            play_state: AnimPlayState::Running,
        }
    }
}
