//! Fluent Rust UI builder, hit-testing, and headless application state machine.

pub mod dsl;
pub mod events;
mod hit_targets;
pub mod node;
mod node_builders;
pub mod node_types;
mod query;
pub mod runtime;
mod runtime_accessors;
mod runtime_anim;
mod runtime_events;
mod runtime_input;
mod runtime_populate;
mod runtime_render;
mod runtime_style;
pub mod virtual_rows;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_reconcile;
#[cfg(test)]
mod tests_round3;
#[cfg(test)]
mod tests_runtime;

#[cfg(feature = "shell")]
pub use self::events::to_cursor_icon;
pub use self::events::{
    EventResult, PseudoState, clamp_scroll, compute_group_peer_states, cursor_css_name,
    cycle_focus, hit_test,
};
pub use self::node::{
    CaretMove, ClickHandler, InputHandler, KeyCode, KeyEvent, KeyHandler, Node, NodeKind, Role,
    ScrollHandler, WindowAction,
};
pub use self::node_builders::{button, div, element, icon, img, input, scroll_view, text};
pub use self::runtime::{AppState, FrameStats};
pub use self::virtual_rows::{VirtualRows, VirtualWindow, virtual_slice};
