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

/// Typed zero-overhead Tailwind v4 palette family tokens for autocomplete-friendly builders.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TwPalette {
    Slate,
    Gray,
    Zinc,
    Neutral,
    Stone,
    Red,
    Orange,
    Amber,
    Yellow,
    Lime,
    Green,
    Emerald,
    Teal,
    Cyan,
    Sky,
    Blue,
    Indigo,
    Violet,
    Purple,
    Fuchsia,
    Pink,
    Rose,
}

impl TwPalette {
    /// Returns the lowercase Tailwind CSS v4 family name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Slate => "slate",
            Self::Gray => "gray",
            Self::Zinc => "zinc",
            Self::Neutral => "neutral",
            Self::Stone => "stone",
            Self::Red => "red",
            Self::Orange => "orange",
            Self::Amber => "amber",
            Self::Yellow => "yellow",
            Self::Lime => "lime",
            Self::Green => "green",
            Self::Emerald => "emerald",
            Self::Teal => "teal",
            Self::Cyan => "cyan",
            Self::Sky => "sky",
            Self::Blue => "blue",
            Self::Indigo => "indigo",
            Self::Violet => "violet",
            Self::Purple => "purple",
            Self::Fuchsia => "fuchsia",
            Self::Pink => "pink",
            Self::Rose => "rose",
        }
    }

    /// Resolves this palette family and shade directly to a linear-light [`crate::ir::Color`].
    #[must_use]
    pub fn color(self, shade: u16) -> Option<crate::ir::Color> {
        crate::css::palette_color(self.as_str(), shade)
    }

    /// Formats a `bg-<family>-<shade>` Tailwind utility class string.
    #[must_use]
    pub fn bg(self, shade: u16) -> String {
        format!("bg-{}-{shade}", self.as_str())
    }

    /// Formats a `text-<family>-<shade>` Tailwind utility class string.
    #[must_use]
    pub fn text(self, shade: u16) -> String {
        format!("text-{}-{shade}", self.as_str())
    }

    /// Formats a `border-<family>-<shade>` Tailwind utility class string.
    #[must_use]
    pub fn border(self, shade: u16) -> String {
        format!("border-{}-{shade}", self.as_str())
    }
}

/// Joins non-empty Tailwind class fragments with single spaces.
#[must_use]
pub fn cx(parts: &[&str]) -> String {
    let mut out = String::new();
    for &part in parts {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(trimmed);
    }
    out
}
