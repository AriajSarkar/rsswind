//! Constructors and collision-free stable ID assignment for [`Node`].

use std::collections::HashSet;
use std::sync::Arc;

use crate::ir::{NodeId, RgbaImage};

use super::node::Node;
use super::node_types::{NodeKind, Role};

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
