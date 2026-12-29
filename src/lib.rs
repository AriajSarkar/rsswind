//! `rsswind` — direct GPU-rendered CSS and Tailwind CSS v4 UI engine for Rust.
//!
//! Architecture & parser/engine boundary:
//! - Core (always enabled): lightweight pure-Rust CSS parser/cascade (`cssparser 0.38.0`),
//!   modern color conversions (`color 0.3.3`), layout (`taffy 0.17.0` + `parley 0.14.0`), and
//!   deterministic CPU rendering (`vello_cpu 0.5.0`). Servo `stylo` is intentionally kept out
//!   of core to preserve fast builds and compact binary sizes.
//! - Feature `gpu`: hardware GPU rendering via `vello_gpu 0.5.0` aligned to `wgpu 30.x` (single
//!   `wgpu` and `vello_common` major version across the graph) plus `pollster`.
//! - Feature `shell`: platform windowing (`winit 0.30.13`), accessibility (`accesskit 0.25.2` +
//!   `accesskit_winit 0.34.3`), clipboard (`arboard 3.7.0` with `wayland-data-control`), cursor
//!   icons (`cursor-icon 1.2.0`), and stylesheet watching (`notify 9.0.1`).
//! - Feature `bundled-fonts`: opt-in application hook; no font binaries are bundled in git.

#![deny(unsafe_code)]

pub mod anim;
pub mod css;
pub mod dx;
pub mod error;
pub mod gpu;
pub mod ir;
pub mod layout;
pub mod paint;
pub mod shell;
pub mod tw;
pub mod ui;

pub use error::{Result, RsswindError};
pub use ir::{
    Color, ColorSpace, ComputedStyle, Diagnostic, DiagnosticSeverity, NodeId, Rect, ResolvedNode,
    StackingItem,
};
#[cfg(feature = "macros")]
pub use rsswind_macros::{css_classes, tw};

/// Convenience imports for authoring Tailwind-first `rsswind` UIs and `styles.rs` theme sheets.
pub mod prelude {
    pub use crate::css::{
        MediaEnv, Stylesheet, ThemeSheet, parse_stylesheet, parse_stylesheet_file,
    };
    pub use crate::error::{Result, RsswindError};
    pub use crate::tw::{button, button_box, div, input, p, scroll_view, span, text};
    pub use crate::ui;
    pub use crate::ui::{AppState, Node, Role, VirtualRows, virtual_slice};
}
