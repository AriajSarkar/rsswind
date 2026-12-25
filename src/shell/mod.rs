//! Platform windowing, accessibility, input, and clipboard integration.

pub mod a11y;
pub mod clipboard;
#[cfg(feature = "shell")]
pub mod gpu_presenter;
#[cfg(feature = "shell")]
pub mod input_map;
pub mod window;
#[cfg(feature = "shell")]
pub mod winit_host;

#[cfg(test)]
mod tests;

pub use self::a11y::{
    A11yActionOutcome, A11yNode, A11yTree, apply_a11y_outcome, build_a11y_tree, dispatch_a11y_click,
};
#[cfg(feature = "shell")]
pub use self::a11y::{
    dispatch_accesskit_action, to_accesskit_role, to_accesskit_update,
    window_attributes_for_accesskit,
};
pub use self::clipboard::{read_clipboard_text, write_clipboard_text};
#[cfg(feature = "shell")]
pub use self::gpu_presenter::ShellPresenter;
#[cfg(feature = "shell")]
pub use self::input_map::{convert_winit_key, execute_window_action, scroll_delta_to_offset};
pub use self::window::{FramePresenter, WindowConfig, WindowState};
#[cfg(feature = "shell")]
pub use self::winit_host::{ShellEvent, ShellHost, run_shell};
pub use crate::ui::WindowAction;
