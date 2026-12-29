//! Fluent `eventix`-style UI node builder and collision-free stable ID assignment.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use crate::ir::{ComputedStyle, NodeId, RgbaImage};

pub use super::node_types::{
    CaretMove, ClickHandler, DropHandler, FileDropHandler, FocusHandler, InputHandler, KeyCode,
    KeyEvent, KeyHandler, NodeKind, Role, ScrollHandler, WindowAction,
};
use super::virtual_rows::VirtualRows;

/// Declarative UI tree node constructed via fluent builder methods.
#[derive(Clone)]
#[allow(clippy::struct_excessive_bools)]
pub struct Node {
    pub node_id: NodeId,
    pub kind: NodeKind,
    pub tag: Option<String>,
    pub element_id: Option<String>,
    pub classes: Vec<String>,
    pub attrs: BTreeMap<String, String>,
    pub style_inline: Option<String>,
    pub style: ComputedStyle,
    pub has_explicit_style: bool,
    pub text: Option<String>,
    pub image: Option<Arc<RgbaImage>>,
    pub svg: Option<String>,
    pub progress_value: Option<f32>,
    pub progress_max: f32,
    pub value: String,
    pub placeholder: Option<String>,
    pub caret: usize,
    pub selection: Option<(usize, usize)>,
    pub preedit: Option<(String, Option<(usize, usize)>)>,
    pub multiline: bool,
    pub preferred_col: Option<usize>,
    pub indeterminate: bool,
    pub open: bool,
    pub modal: bool,
    pub required: bool,
    pub invalid: bool,
    pub read_only: bool,
    pub auto_focus: bool,
    pub role: Role,
    pub label: Option<String>,
    pub tooltip: Option<String>,
    pub draggable_payload: Option<String>,
    pub tab_index: Option<i32>,
    pub disabled: bool,
    pub checked: Option<bool>,
    pub expanded: Option<bool>,
    pub is_group: bool,
    pub is_peer: bool,
    pub window_action: Option<WindowAction>,
    pub children: Vec<Node>,
    pub on_click: Option<ClickHandler>,
    pub on_double_click: Option<ClickHandler>,
    pub on_right_click: Option<ClickHandler>,
    pub on_scroll: Option<ScrollHandler>,
    pub on_input: Option<InputHandler>,
    pub on_change: Option<InputHandler>,
    pub on_key: Option<KeyHandler>,
    pub on_focus: Option<FocusHandler>,
    pub on_blur: Option<FocusHandler>,
    pub on_close: Option<FocusHandler>,
    pub on_drop: Option<DropHandler>,
    pub on_file_drop: Option<FileDropHandler>,
    pub on_file_hover: Option<FileDropHandler>,
    pub virtual_rows: Option<VirtualRows>,
    pub virtual_heights: Option<super::virtual_rows::VirtualHeights>,
}

impl fmt::Debug for Node {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Node")
            .field("node_id", &self.node_id)
            .field("kind", &self.kind)
            .field("tag", &self.tag)
            .field("element_id", &self.element_id)
            .field("classes", &self.classes)
            .field("children", &self.children.len())
            .finish_non_exhaustive()
    }
}

impl Node {
    pub(super) fn new_with_role(kind: NodeKind, role: Role) -> Self {
        Self {
            node_id: NodeId(0),
            kind,
            tag: None,
            element_id: None,
            classes: Vec::new(),
            attrs: BTreeMap::new(),
            style_inline: None,
            style: ComputedStyle::default(),
            has_explicit_style: false,
            text: None,
            image: None,
            svg: None,
            progress_value: None,
            progress_max: 1.0,
            value: String::new(),
            placeholder: None,
            caret: 0,
            selection: None,
            preedit: None,
            multiline: false,
            preferred_col: None,
            indeterminate: false,
            open: false,
            modal: false,
            required: false,
            invalid: false,
            read_only: false,
            auto_focus: false,
            role,
            label: None,
            tooltip: None,
            draggable_payload: None,
            tab_index: None,
            disabled: false,
            checked: None,
            expanded: None,
            is_group: false,
            is_peer: false,
            window_action: None,
            children: Vec::new(),
            on_click: None,
            on_double_click: None,
            on_right_click: None,
            on_scroll: None,
            on_input: None,
            on_change: None,
            on_key: None,
            on_focus: None,
            on_blur: None,
            on_close: None,
            on_drop: None,
            on_file_drop: None,
            on_file_hover: None,
            virtual_rows: None,
            virtual_heights: None,
        }
    }

    #[must_use]
    pub fn id(mut self, id: impl Into<String>) -> Self {
        self.element_id = Some(id.into());
        self
    }
    #[must_use]
    pub const fn node_id(mut self, id: NodeId) -> Self {
        self.node_id = id;
        self
    }
    #[must_use]
    pub fn tag(mut self, tag: impl Into<String>) -> Self {
        self.tag = Some(tag.into());
        self
    }
    #[must_use]
    pub fn attr(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.attrs.insert(key.into(), value.into());
        self
    }
    #[must_use]
    pub fn style_inline(mut self, css: impl Into<String>) -> Self {
        self.style_inline = Some(css.into());
        self
    }
    #[must_use]
    pub fn class(mut self, classes: &str) -> Self {
        for token in classes.split_whitespace() {
            if token == "group" {
                self.is_group = true;
            } else if token == "peer" {
                self.is_peer = true;
            }
            self.classes.push(token.to_owned());
        }
        self
    }
    #[must_use]
    pub fn style(mut self, style: ComputedStyle) -> Self {
        self.style = style;
        self.has_explicit_style = true;
        self
    }
    #[must_use]
    pub fn image(mut self, image: Arc<RgbaImage>) -> Self {
        self.image = Some(image);
        self
    }
    #[must_use]
    pub fn value(mut self, value: impl Into<String>) -> Self {
        let value = value.into();
        self.caret = value.len();
        self.value = value;
        self.selection = None;
        self
    }
    #[must_use]
    pub fn placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.placeholder = Some(placeholder.into());
        self
    }
    #[must_use]
    pub fn child(mut self, child: Self) -> Self {
        self.children.push(child);
        self
    }
    #[must_use]
    pub fn children(mut self, children: impl IntoIterator<Item = Self>) -> Self {
        self.children.extend(children);
        self
    }
    #[must_use]
    pub const fn role(mut self, role: Role) -> Self {
        self.role = role;
        self
    }
    #[must_use]
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }
    #[must_use]
    pub const fn tab_index(mut self, tab_index: i32) -> Self {
        self.tab_index = Some(tab_index);
        self
    }
    #[must_use]
    pub const fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    #[must_use]
    pub const fn checked(mut self, checked: bool) -> Self {
        self.checked = Some(checked);
        self
    }
    #[must_use]
    pub const fn expanded(mut self, expanded: bool) -> Self {
        self.expanded = Some(expanded);
        self
    }
    #[must_use]
    pub const fn window_action(mut self, action: WindowAction) -> Self {
        self.window_action = Some(action);
        self
    }
}
