//! Ergonomic Tailwind-first UI builders (`div("flex gap-3 p-4")`, `button("Pause", "bg-blue-500")`).
//!
//! Keeps [`mod@crate::ui`] constructors unchanged while offering concise JSX/Tailwind-like helpers.

use std::sync::Arc;

use crate::ir::RgbaImage;
use crate::ui::{self, Node};

/// Creates a flex/layout container node with Tailwind utility classes.
#[must_use]
pub fn div(classes: &str) -> Node {
    ui::div().class(classes)
}

/// Creates a text node with content and Tailwind utility classes.
#[must_use]
pub fn text(content: impl Into<String>, classes: &str) -> Node {
    ui::text(content).class(classes)
}

/// Alias of [`text`] matching HTML `<span>` muscle memory.
#[must_use]
pub fn span(content: impl Into<String>, classes: &str) -> Node {
    text(content, classes)
}

/// Alias of [`text`] matching HTML `<p>` muscle memory.
#[must_use]
pub fn p(content: impl Into<String>, classes: &str) -> Node {
    text(content, classes)
}

/// Creates an `<h1>` heading node with Tailwind utility classes.
#[must_use]
pub fn h1(content: impl Into<String>, classes: &str) -> Node {
    ui::text(content).tag("h1").class(classes)
}

/// Creates a button node with a label and Tailwind utility classes.
///
/// Extra elements (such as nested [`p`] or icon containers) can still be appended with `.child(...)`.
#[must_use]
pub fn button(label: impl Into<String>, classes: &str) -> Node {
    ui::button(label).class(classes)
}

/// Creates a container-only button with no default label string (compose purely via `.child(...)`).
#[must_use]
pub fn button_box(classes: &str) -> Node {
    ui::button("").class(classes)
}

/// Creates a text-input node with Tailwind utility classes.
#[must_use]
pub fn input(classes: &str) -> Node {
    ui::input().class(classes)
}

/// Creates a scrollable container node with Tailwind utility classes.
#[must_use]
pub fn scroll_view(classes: &str) -> Node {
    ui::scroll_view().class(classes)
}

#[must_use]
pub fn header(classes: &str) -> Node {
    ui::element("header").class(classes)
}
#[must_use]
pub fn aside(classes: &str) -> Node {
    ui::element("aside").class(classes)
}
#[must_use]
pub fn nav(classes: &str) -> Node {
    ui::element("nav").class(classes)
}
#[must_use]
pub fn main(classes: &str) -> Node {
    ui::element("main").class(classes)
}
#[must_use]
pub fn footer(classes: &str) -> Node {
    ui::element("footer").class(classes)
}
#[must_use]
pub fn table(classes: &str) -> Node {
    ui::element("table").class(classes)
}
#[must_use]
pub fn thead(classes: &str) -> Node {
    ui::element("thead").class(classes)
}
#[must_use]
pub fn tbody(classes: &str) -> Node {
    ui::element("tbody").class(classes)
}
#[must_use]
pub fn tr(classes: &str) -> Node {
    ui::element("tr").class(classes)
}
#[must_use]
pub fn th(classes: &str) -> Node {
    ui::element("th").class(classes)
}
#[must_use]
pub fn td(classes: &str) -> Node {
    ui::element("td").class(classes)
}
#[must_use]
pub fn img(image: Arc<RgbaImage>, classes: &str) -> Node {
    ui::img(image).class(classes)
}
#[must_use]
pub fn icon(glyph: impl Into<String>, classes: &str) -> Node {
    ui::icon(glyph).class(classes)
}
