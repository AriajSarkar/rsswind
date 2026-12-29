//! Pure window sizing, fractional DPI scaling, IME, dirty-flag, and presenter traits.

use crate::error::Result;
use crate::ir::{CursorKind, Rect};
use crate::ui::AppState;

/// Initial window configuration shared between headless hosts and `winit`.
#[derive(Debug, Clone, PartialEq)]
pub struct WindowConfig {
    pub title: String,
    pub logical_width: f64,
    pub logical_height: f64,
    pub scale_factor: f64,
    /// When `false`, creates a frameless window for custom title bars.
    pub decorations: bool,
}

impl Default for WindowConfig {
    fn default() -> Self {
        Self {
            title: "rsswind".to_owned(),
            logical_width: 1024.0,
            logical_height: 720.0,
            scale_factor: 1.0,
            decorations: true,
        }
    }
}

/// Platform-independent window geometry, IME, cursor, and dirty-redraw state.
///
/// Redraw is strictly gated on `dirty` so idle windows consume 0% CPU.
#[derive(Debug, Clone, PartialEq)]
pub struct WindowState {
    pub physical_size: [u32; 2],
    pub scale_factor: f64,
    pub dirty: bool,
    pub ime_allowed: bool,
    pub ime_enabled: bool,
    pub ime_preedit: Option<(String, Option<(usize, usize)>)>,
    pub last_committed_text: Option<String>,
    pub ime_cursor_area: Option<Rect>,
    pub cursor: CursorKind,
}

impl WindowState {
    /// Initializes window state from a logical size and initial scale factor.
    #[must_use]
    pub fn from_config(config: &WindowConfig) -> Self {
        let scale = sanitize_scale(config.scale_factor);
        Self {
            physical_size: [
                logical_to_physical(config.logical_width, scale),
                logical_to_physical(config.logical_height, scale),
            ],
            scale_factor: scale,
            dirty: true,
            ime_allowed: false,
            ime_enabled: false,
            ime_preedit: None,
            last_committed_text: None,
            ime_cursor_area: None,
            cursor: CursorKind::Default,
        }
    }

    /// Returns the current viewport size in logical pixels under fractional DPI scaling.
    #[must_use]
    #[allow(clippy::cast_possible_truncation)]
    pub fn logical_size(&self) -> [f32; 2] {
        [
            (f64::from(self.physical_size[0]) / self.scale_factor) as f32,
            (f64::from(self.physical_size[1]) / self.scale_factor) as f32,
        ]
    }

    /// Updates physical pixel dimensions and marks the window dirty when changed.
    pub const fn resize(&mut self, width: u32, height: u32) -> bool {
        let next = [width, height];
        if self.physical_size[0] == next[0] && self.physical_size[1] == next[1] {
            return false;
        }
        self.physical_size = next;
        self.dirty = true;
        true
    }

    /// Applies a fractional DPI scale change (`scale_factor_changed`) and flags redraw.
    pub fn scale_factor_changed(&mut self, new_scale: f64) -> bool {
        let next = sanitize_scale(new_scale);
        if (next - self.scale_factor).abs() <= f64::EPSILON {
            return false;
        }
        self.scale_factor = next;
        self.dirty = true;
        true
    }

    /// Marks the surface as needing a redraw.
    pub const fn request_redraw(&mut self) {
        self.dirty = true;
    }

    /// Returns `true` only when a frame must be painted (0% idle CPU when `false`).
    #[must_use]
    pub const fn should_redraw(&self) -> bool {
        self.dirty
    }

    /// Clears the dirty flag after presenting a frame.
    pub const fn clear_dirty(&mut self) {
        self.dirty = false;
    }

    /// Updates the cursor kind and returns `true` if the platform cursor should change.
    pub fn set_cursor(&mut self, cursor: CursorKind) -> bool {
        if self.cursor == cursor {
            return false;
        }
        self.cursor = cursor;
        true
    }

    /// Updates whether OS IME input is allowed for the currently focused node.
    ///
    /// Returns `true` when the flag flipped so callers only invoke OS APIs on change.
    pub fn set_ime_allowed(&mut self, allowed: bool) -> bool {
        if self.ime_allowed == allowed {
            return false;
        }
        self.ime_allowed = allowed;
        if !allowed {
            self.ime_enabled = false;
            self.ime_preedit = None;
        }
        true
    }

    /// Updates IME enabled state.
    pub fn set_ime_enabled(&mut self, enabled: bool) {
        self.ime_enabled = enabled;
        if !enabled {
            self.ime_preedit = None;
        }
        self.dirty = true;
    }

    /// Records an IME preedit composition string and optional byte cursor range.
    pub fn handle_ime_preedit(&mut self, text: String, cursor: Option<(usize, usize)>) {
        self.ime_preedit = if text.is_empty() {
            None
        } else {
            Some((text, cursor))
        };
        self.dirty = true;
    }

    /// Records committed IME text and clears any active preedit string.
    pub fn handle_ime_commit(&mut self, text: String) {
        self.ime_preedit = None;
        self.last_committed_text = Some(text);
        self.dirty = true;
    }

    /// Updates the logical-pixel IME candidate cursor rectangle.
    pub fn set_ime_cursor_area(&mut self, area: Option<Rect>) -> bool {
        if self.ime_cursor_area == area {
            return false;
        }
        self.ime_cursor_area = area;
        true
    }
}

/// Presenter hook allowing `GpuRenderer` (`vello_gpu`) or `vello_cpu` backends to plug in.
pub trait FramePresenter {
    /// Attaches the platform window so surface-backed GPU presenters can initialize.
    ///
    /// # Errors
    ///
    /// Returns [`crate::RsswindError::Gpu`] or [`crate::RsswindError::Shell`] if surface
    /// creation or adapter selection fails.
    #[cfg(feature = "shell")]
    fn attach_window(&mut self, _window: std::sync::Arc<winit::window::Window>) -> Result<()> {
        Ok(())
    }

    /// Notifies the presenter of physical surface dimensions or fractional DPI changes.
    ///
    /// # Errors
    ///
    /// Returns [`crate::RsswindError::Gpu`] or [`crate::RsswindError::InvalidCanvasSize`]
    /// if surface reconfiguration fails.
    fn resize(&mut self, width: u32, height: u32, scale_factor: f64) -> Result<()>;

    /// Renders and presents the current `app` frame when the surface is dirty.
    ///
    /// # Errors
    ///
    /// Returns [`crate::RsswindError::Gpu`] or [`crate::RsswindError::Shell`] if
    /// rendering or presentation fails.
    fn present(&mut self, app: &AppState, width: u32, height: u32, scale_factor: f64)
    -> Result<()>;
}

fn sanitize_scale(scale: f64) -> f64 {
    if scale.is_finite() && scale > 0.0 {
        scale.clamp(0.5, 4.0)
    } else {
        1.0
    }
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn logical_to_physical(logical: f64, scale: f64) -> u32 {
    (logical.max(1.0) * scale).round().clamp(1.0, f64::from(u32::MAX)) as u32
}
