//! Constructors and collision-free stable ID assignment for [`Node`].

use std::collections::HashSet;
use std::sync::Arc;

use crate::ir::{NodeId, RgbaImage};

use super::node::Node;
use super::node_types::{NodeKind, Role};
use super::virtual_rows::{VirtualHeights, VirtualRows};

impl Node {
    /// Assigns deterministic collision-free [`NodeId`] values to nodes holding `NodeId(0)`.
    ///
    /// Collects all explicit non-zero IDs first so unnamed nodes never collide with them.
    pub fn assign_stable_ids(&mut self, next: &mut u64) {
        let mut occupied = HashSet::new();
        self.collect_explicit_ids(&mut occupied);
        self.assign_missing_ids(next, &mut occupied);
    }

    fn collect_explicit_ids(&self, occupied: &mut HashSet<u64>) {
        if self.node_id.0 != 0 {
            occupied.insert(self.node_id.0);
        }
        for child in &self.children {
            child.collect_explicit_ids(occupied);
        }
    }

    pub(super) fn assign_missing_ids(&mut self, next: &mut u64, occupied: &mut HashSet<u64>) {
        if self.node_id.0 == 0 {
            loop {
                *next = next.saturating_add(1);
                if occupied.insert(*next) {
                    self.node_id = NodeId(*next);
                    break;
                }
            }
        }
        for child in &mut self.children {
            child.assign_missing_ids(next, occupied);
        }
    }

    #[must_use]
    pub fn on_click<F: Fn(NodeId) + Send + Sync + 'static>(mut self, f: F) -> Self {
        self.on_click = Some(Arc::new(f));
        self
    }
    #[must_use]
    pub fn on_double_click<F: Fn(NodeId) + Send + Sync + 'static>(mut self, f: F) -> Self {
        self.on_double_click = Some(Arc::new(f));
        self
    }
    #[must_use]
    pub fn on_right_click<F: Fn(NodeId) + Send + Sync + 'static>(mut self, f: F) -> Self {
        self.on_right_click = Some(Arc::new(f));
        self
    }
    #[must_use]
    pub fn on_scroll<F: Fn([f32; 2]) + Send + Sync + 'static>(mut self, f: F) -> Self {
        self.on_scroll = Some(Arc::new(f));
        self
    }
    #[must_use]
    pub fn on_input<F: Fn(&str) + Send + Sync + 'static>(mut self, f: F) -> Self {
        self.on_input = Some(Arc::new(f));
        self
    }
    #[must_use]
    pub fn on_change<F: Fn(&str) + Send + Sync + 'static>(mut self, f: F) -> Self {
        self.on_change = Some(Arc::new(f));
        self
    }
    #[must_use]
    pub fn on_key<F: Fn(&super::node_types::KeyEvent) -> bool + Send + Sync + 'static>(
        mut self,
        f: F,
    ) -> Self {
        self.on_key = Some(Arc::new(f));
        self
    }
    #[must_use]
    pub fn on_focus<F: Fn(NodeId) + Send + Sync + 'static>(mut self, f: F) -> Self {
        self.on_focus = Some(Arc::new(f));
        self
    }
    #[must_use]
    pub fn on_blur<F: Fn(NodeId) + Send + Sync + 'static>(mut self, f: F) -> Self {
        self.on_blur = Some(Arc::new(f));
        self
    }
    #[must_use]
    pub const fn virtual_rows(mut self, rows: VirtualRows) -> Self {
        self.virtual_rows = Some(rows);
        self
    }
    #[must_use]
    pub fn virtual_heights(mut self, heights: VirtualHeights) -> Self {
        self.virtual_heights = Some(heights);
        self
    }
    #[must_use]
    pub const fn multiline(mut self, multiline: bool) -> Self {
        self.multiline = multiline;
        self
    }
    #[must_use]
    pub const fn indeterminate(mut self, indeterminate: bool) -> Self {
        self.indeterminate = indeterminate;
        self
    }
    #[must_use]
    pub const fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }
    #[must_use]
    pub const fn required(mut self, required: bool) -> Self {
        self.required = required;
        self
    }
    #[must_use]
    pub const fn invalid(mut self, invalid: bool) -> Self {
        self.invalid = invalid;
        self
    }
    #[must_use]
    pub const fn read_only(mut self, read_only: bool) -> Self {
        self.read_only = read_only;
        self
    }
    #[must_use]
    pub const fn auto_focus(mut self, auto_focus: bool) -> Self {
        self.auto_focus = auto_focus;
        self
    }
    #[must_use]
    pub const fn modal(mut self, modal: bool) -> Self {
        self.modal = modal;
        self
    }
    #[must_use]
    pub fn on_close<F: Fn(NodeId) + Send + Sync + 'static>(mut self, f: F) -> Self {
        self.on_close = Some(Arc::new(f));
        self
    }
    #[must_use]
    pub fn svg(mut self, source: impl Into<String>) -> Self {
        self.svg = Some(source.into());
        self
    }
    #[must_use]
    pub const fn progress_value(mut self, value: f32, max: f32) -> Self {
        self.progress_value = Some(value);
        self.progress_max = if max > 0.0 && max.is_finite() {
            max
        } else {
            1.0
        };
        self
    }
}

#[must_use]
pub fn div() -> Node {
    Node::new_with_role(NodeKind::Container, Role::GenericContainer)
}
#[must_use]
pub fn element(tag: impl Into<String>) -> Node {
    div().tag(tag)
}
#[must_use]
pub fn text(content: impl Into<String>) -> Node {
    let content = content.into();
    let mut node = Node::new_with_role(NodeKind::Text, Role::Label);
    node.label = Some(content.clone());
    node.text = Some(content);
    node
}
#[must_use]
pub fn button(label: impl Into<String>) -> Node {
    let label = label.into();
    let mut node = Node::new_with_role(NodeKind::Button, Role::Button);
    node.label = Some(label.clone());
    node.text = Some(label);
    node.tab_index = Some(0);
    node
}
#[must_use]
pub fn input() -> Node {
    let mut node = Node::new_with_role(NodeKind::Input, Role::TextInput);
    node.tab_index = Some(0);
    node
}
#[must_use]
pub fn textarea() -> Node {
    input().tag("textarea").multiline(true)
}
#[must_use]
pub fn scroll_view() -> Node {
    Node::new_with_role(NodeKind::ScrollView, Role::ScrollView)
}
#[must_use]
pub fn img(image: Arc<RgbaImage>) -> Node {
    element("img").image(image)
}
#[must_use]
pub fn icon(glyph: impl Into<String>) -> Node {
    text(glyph).tag("i")
}
#[must_use]
pub fn svg(source: impl Into<String>) -> Node {
    element("svg").svg(source)
}
#[must_use]
pub fn checkbox(checked: bool) -> Node {
    let mut node = Node::new_with_role(NodeKind::Checkbox, Role::CheckBox);
    node.tag = Some("input".to_owned());
    node.attrs.insert("type".to_owned(), "checkbox".to_owned());
    node.checked = Some(checked);
    node.tab_index = Some(0);
    node
}
#[must_use]
pub fn radio(checked: bool) -> Node {
    let mut node = Node::new_with_role(NodeKind::Radio, Role::Radio);
    node.tag = Some("input".to_owned());
    node.attrs.insert("type".to_owned(), "radio".to_owned());
    node.checked = Some(checked);
    node.tab_index = Some(0);
    node
}
#[must_use]
pub fn progress(value: f32, max: f32) -> Node {
    let mut node = Node::new_with_role(NodeKind::Progress, Role::ProgressIndicator);
    node.tag = Some("progress".to_owned());
    node.progress_value(value, max)
}

impl Node {
    /// Sets hover tooltip text shown after the runtime tooltip delay.
    #[must_use]
    pub fn tooltip(mut self, text: impl Into<String>) -> Self {
        self.tooltip = Some(text.into());
        self
    }
    /// Marks this node as internally draggable with an arbitrary UTF-8 payload tag.
    #[must_use]
    pub fn draggable(mut self, payload: impl Into<String>) -> Self {
        self.draggable_payload = Some(payload.into());
        self
    }
    /// Registers a handler invoked when an internal draggable node is dropped here.
    #[must_use]
    pub fn on_drop<F: Fn(NodeId, &str) + Send + Sync + 'static>(mut self, f: F) -> Self {
        self.on_drop = Some(Arc::new(f));
        self
    }
    /// Registers a handler invoked when external OS files are dropped on this node.
    #[must_use]
    pub fn on_file_drop<F: Fn(&[std::path::PathBuf]) + Send + Sync + 'static>(
        mut self,
        f: F,
    ) -> Self {
        self.on_file_drop = Some(Arc::new(f));
        self
    }
    /// Registers a handler invoked when external OS files hover over this node.
    #[must_use]
    pub fn on_file_hover<F: Fn(&[std::path::PathBuf]) + Send + Sync + 'static>(
        mut self,
        f: F,
    ) -> Self {
        self.on_file_hover = Some(Arc::new(f));
        self
    }
}
