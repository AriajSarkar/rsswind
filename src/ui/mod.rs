//! Fluent Rust UI builder, hit-testing, and headless application state machine.

pub mod context_menu;
pub mod data_grid;
pub mod dsl;
pub mod events;
mod hit_targets;
mod input_history;
mod interaction_state;
pub mod node;
mod node_builders;
pub mod node_types;
pub mod overlays;
mod query;
pub mod runtime;
mod runtime_accessors;
mod runtime_anim;
mod runtime_anim_parse;
mod runtime_cache;
mod runtime_caret;
mod runtime_caret_draw;
mod runtime_dnd;
mod runtime_events;
mod runtime_focus;
mod runtime_input;
mod runtime_input_ops;
mod runtime_media;
mod runtime_overlays;
mod runtime_pointer_text;
mod runtime_popover;
mod runtime_populate;
mod runtime_pseudo_gen;
mod runtime_render;
mod runtime_resize;
mod runtime_scrollbar;
mod runtime_style;
mod runtime_style_resolve;
mod runtime_virtual;
mod runtime_widgets;
mod scrollbar_snap;
mod virtual_heights;
pub mod virtual_rows;

#[cfg(test)]
#[path = "test/core.rs"]
mod tests;
#[cfg(test)]
#[path = "test/phase2.rs"]
mod tests_phase2;
#[cfg(test)]
#[path = "test/phase5.rs"]
mod tests_phase5;
#[cfg(test)]
#[path = "test/phase7.rs"]
mod tests_phase7;
#[cfg(test)]
#[path = "test/phase7_extra.rs"]
mod tests_phase7_extra;
#[cfg(test)]
#[path = "test/phase8.rs"]
mod tests_phase8;
#[cfg(all(test, any(feature = "media-svg", feature = "media-raster")))]
#[path = "test/phase8_media.rs"]
mod tests_phase8_media;
#[cfg(test)]
#[path = "test/phase9_desktop.rs"]
mod tests_phase9_desktop;
#[cfg(test)]
#[path = "test/phase9_perf.rs"]
mod tests_phase9_perf;
#[cfg(test)]
#[path = "test/reconcile.rs"]
mod tests_reconcile;
#[cfg(test)]
#[path = "test/round3.rs"]
mod tests_round3;
#[cfg(test)]
#[path = "test/runtime.rs"]
mod tests_runtime;

pub use self::context_menu::{ContextMenuItem, ContextMenuState};
pub use self::data_grid::DataGridState;
#[cfg(feature = "shell")]
pub use self::events::to_cursor_icon;
pub use self::events::{
    EventResult, PseudoState, clamp_scroll, compute_group_peer_states, cursor_css_name,
    cycle_focus, hit_test,
};
pub use self::node::{
    CaretMove, ClickHandler, DropHandler, FileDropHandler, FocusHandler, InputHandler, KeyCode,
    KeyEvent, KeyHandler, Node, NodeKind, Role, ScrollHandler, WindowAction,
};
pub use self::node_builders::{
    button, checkbox, div, element, icon, img, input, progress, radio, scroll_view, svg, text,
    textarea,
};
pub use self::overlays::{
    DEFAULT_TOOLTIP_DELAY_MS, MAX_VISIBLE_TOASTS, ToastItem, ToastKind, ToastQueue, TooltipState,
};
pub use self::runtime::{AppState, FrameStats};
pub use self::virtual_heights::VirtualHeights;
pub use self::virtual_rows::{ScrollAlign, VirtualRows, VirtualWindow, virtual_slice};
