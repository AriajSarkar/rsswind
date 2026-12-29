//! Platform windowing, accessibility, input, and clipboard integration.

pub mod a11y;
#[cfg(feature = "shell")]
mod a11y_accesskit;
pub mod clipboard;
#[cfg(feature = "shell")]
pub mod gpu_presenter;
#[cfg(feature = "shell")]
pub mod input_map;
pub mod window;
#[cfg(feature = "shell")]
mod window_entry;
#[cfg(feature = "shell")]
pub mod winit_host;

#[cfg(test)]
#[path = "test/core.rs"]
mod tests;
#[cfg(test)]
#[path = "test/phase2.rs"]
mod tests_phase2;
#[cfg(all(test, feature = "shell"))]
#[path = "test/phase7.rs"]
mod tests_phase7;
#[cfg(all(test, feature = "shell"))]
#[path = "test/phase8.rs"]
mod tests_phase8;
#[cfg(all(test, feature = "shell"))]
#[path = "test/phase9_desktop.rs"]
mod tests_phase9_desktop;

pub use self::a11y::{
    A11yActionOutcome, A11yLive, A11yNode, A11yTree, apply_a11y_outcome, attach_live_announcement,
    build_a11y_tree, dispatch_a11y_click,
};
#[cfg(feature = "shell")]
pub use self::a11y_accesskit::{
    dispatch_accesskit_action, to_accesskit_role, to_accesskit_update,
    window_attributes_for_accesskit,
};
pub use self::clipboard::{
    ClipboardHandle, read_clipboard_image_rgba, read_clipboard_text, write_clipboard_html,
    write_clipboard_image_rgba, write_clipboard_text,
};
#[cfg(feature = "shell")]
pub use self::gpu_presenter::ShellPresenter;
#[cfg(feature = "shell")]
pub use self::input_map::{
    convert_winit_key, execute_window_action, execute_window_action_multi, scroll_delta_to_offset,
};
pub use self::window::{FramePresenter, WindowConfig, WindowState};
#[cfg(feature = "shell")]
pub use self::winit_host::{ShellEvent, ShellHost, run_shell};
pub use crate::ui::WindowAction;
