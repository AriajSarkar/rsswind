//! Developer experience utilities: stylesheet hot-reload and style inspector.

pub mod hot_reload;
#[cfg(feature = "shell")]
mod hot_reload_watch;
pub mod inspector;
mod inspector_spec;

#[cfg(test)]
#[path = "test/core.rs"]
mod tests;
#[cfg(test)]
#[path = "test/phase7.rs"]
mod tests_phase7;

pub use self::hot_reload::{CssReloader, StylesheetDiff};
#[cfg(feature = "shell")]
pub use self::hot_reload_watch::StylesheetWatcher;
pub use self::inspector::{
    BoxModel, CascadeWinner, InspectorOverlayBox, InspectorSnapshot, compute_box_model,
    find_cascade_winners, find_node_cascade_winners, inspect_node, overlay_boxes,
};
