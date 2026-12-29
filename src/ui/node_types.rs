//! Callback aliases, semantic roles, widget kinds, keyboard, and window-action types.

use std::sync::Arc;

use crate::ir::NodeId;

/// Callback invoked when an enabled node is clicked, double-clicked, right-clicked, or activated.
pub type ClickHandler = Arc<dyn Fn(NodeId) + Send + Sync>;

/// Callback invoked when a scrollable node updates its clamped scroll offset.
pub type ScrollHandler = Arc<dyn Fn([f32; 2]) + Send + Sync>;

/// Callback invoked when a text-input node's value changes.
pub type InputHandler = Arc<dyn Fn(&str) + Send + Sync>;

/// Callback invoked for key events; returning `true` consumes the event and stops bubbling.
pub type KeyHandler = Arc<dyn Fn(&KeyEvent) -> bool + Send + Sync>;

/// Callback invoked when a node gains or loses focus.
pub type FocusHandler = Arc<dyn Fn(NodeId) + Send + Sync>;

/// Widget kind attached to a UI [`super::Node`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum NodeKind {
    #[default]
    Container,
    Text,
    Button,
    Input,
    ScrollView,
    Checkbox,
    Radio,
    Progress,
}

/// Platform-agnostic semantic accessibility role.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Role {
    #[default]
    GenericContainer,
    Window,
    Group,
    Label,
    Button,
    TextInput,
    ScrollView,
    List,
    ListItem,
    Table,
    Row,
    Cell,
    TabList,
    Tab,
    TabPanel,
    Dialog,
    Menu,
    MenuItem,
    CheckBox,
    Radio,
    ProgressIndicator,
    Tooltip,
}

/// Window-management action requested by a custom frameless titlebar widget.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WindowAction {
    Minimize,
    ToggleMaximize,
    Close,
    DragWindow,
}

/// Caret navigation command for editable text inputs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CaretMove {
    Left,
    Right,
    WordLeft,
    WordRight,
    Up,
    Down,
    Home,
    End,
}

/// Platform-agnostic key identifier passed to [`KeyHandler`] and [`super::AppState::handle_key_event`].
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum KeyCode {
    Tab,
    Enter,
    Space,
    Escape,
    Backspace,
    Delete,
    ArrowLeft,
    ArrowRight,
    ArrowUp,
    ArrowDown,
    Home,
    End,
    PageUp,
    PageDown,
    Char(char),
    Other(String),
}

/// Platform-agnostic key press event.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub struct KeyEvent {
    pub key: KeyCode,
    pub text: Option<String>,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub meta: bool,
}

impl KeyEvent {
    /// Creates an unmodified key press event with optional committed text.
    #[must_use]
    pub fn press(key: KeyCode) -> Self {
        Self {
            key,
            text: None,
            ctrl: false,
            shift: false,
            alt: false,
            meta: false,
        }
    }

    /// Sets the printable text payload associated with this key event.
    #[must_use]
    pub fn with_text(mut self, text: impl Into<String>) -> Self {
        self.text = Some(text.into());
        self
    }

    /// Sets the modifier flags (`ctrl`, `shift`, `alt`, `meta`).
    #[must_use]
    #[allow(clippy::fn_params_excessive_bools)]
    pub const fn with_mods(mut self, ctrl: bool, shift: bool, alt: bool, meta: bool) -> Self {
        self.ctrl = ctrl;
        self.shift = shift;
        self.alt = alt;
        self.meta = meta;
        self
    }
}

/// Callback invoked when an internal draggable payload is dropped onto a target node.
pub type DropHandler = std::sync::Arc<dyn Fn(crate::ir::NodeId, &str) + Send + Sync>;
/// Callback invoked when OS files are hovered or dropped onto a node.
pub type FileDropHandler = std::sync::Arc<dyn Fn(&[std::path::PathBuf]) + Send + Sync>;
