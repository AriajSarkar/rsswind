//! Multi-window `winit 0.30.13` `ApplicationHandler` shell with AccessKit, DPI, IME, and `DnD`.

use std::collections::HashMap;
use std::time::Instant;

use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoopProxy};
use winit::window::WindowId;

use crate::error::{Result, RsswindError};
use crate::ui::AppState;

use super::clipboard::ClipboardHandle;
pub use super::input_map::{convert_winit_key, execute_window_action, scroll_delta_to_offset};
use super::window::FramePresenter;
use super::window::WindowConfig;
use super::window_entry::WindowEntry;

/// Custom event delivered through the `winit` event loop proxy.
#[derive(Debug)]
pub enum ShellEvent {
    AccessKit(accesskit_winit::Event),
    ExternalDirty,
}

impl From<accesskit_winit::Event> for ShellEvent {
    fn from(event: accesskit_winit::Event) -> Self {
        Self::AccessKit(event)
    }
}

/// Multi-window event-driven `winit` shell redrawing strictly when dirty (0% idle CPU).
pub struct ShellHost<P: FramePresenter> {
    pending_windows: Vec<(WindowConfig, AppState, P)>,
    windows: HashMap<WindowId, WindowEntry<P>>,
    clipboard: ClipboardHandle,
    proxy: EventLoopProxy<ShellEvent>,
    last_error: Option<RsswindError>,
}

impl<P: FramePresenter> ShellHost<P> {
    /// Creates a new `winit` shell host backed by the given primary window config and presenter.
    #[must_use]
    pub fn new(
        config: WindowConfig,
        app: AppState,
        presenter: P,
        proxy: EventLoopProxy<ShellEvent>,
    ) -> Self {
        Self {
            pending_windows: vec![(config, app, presenter)],
            windows: HashMap::new(),
            clipboard: ClipboardHandle::new(),
            proxy,
            last_error: None,
        }
    }

    /// Queues an additional window to be spawned on `resumed` or the next `about_to_wait` pass.
    pub fn queue_window(&mut self, config: WindowConfig, app: AppState, presenter: P) {
        self.pending_windows.push((config, app, presenter));
    }

    /// Returns the number of currently open OS windows managed by this host.
    #[must_use]
    pub fn window_count(&self) -> usize {
        self.windows.len()
    }

    /// Returns a mutable reference to the host's persistent platform clipboard handle.
    pub const fn clipboard_mut(&mut self) -> &mut ClipboardHandle {
        &mut self.clipboard
    }

    /// Returns the most recent presenter or window error, if any occurred.
    #[must_use]
    pub const fn last_error(&self) -> Option<&RsswindError> {
        self.last_error.as_ref()
    }

    fn spawn_pending(&mut self, event_loop: &ActiveEventLoop) {
        for (config, app, presenter) in self.pending_windows.drain(..) {
            match WindowEntry::spawn(&config, app, presenter, event_loop, &self.proxy) {
                Ok(entry) => {
                    if self.last_error.is_none() {
                        self.last_error.clone_from(&entry.last_error);
                    }
                    self.windows.insert(entry.window.id(), entry);
                }
                Err(err) => {
                    self.last_error = Some(err);
                    if self.windows.is_empty() {
                        event_loop.exit();
                    }
                }
            }
        }
    }

    fn close_window(&mut self, id: WindowId, event_loop: &ActiveEventLoop) {
        if let Some(removed) = self.windows.remove(&id)
            && removed.last_error.is_some()
        {
            self.last_error = removed.last_error;
        }
        if self.windows.is_empty() && self.pending_windows.is_empty() {
            event_loop.exit();
        }
    }
}

impl<P: FramePresenter> ApplicationHandler<ShellEvent> for ShellHost<P> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        self.spawn_pending(event_loop);
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: ShellEvent) {
        match event {
            ShellEvent::ExternalDirty => {
                for entry in self.windows.values_mut() {
                    entry.state.request_redraw();
                }
            }
            ShellEvent::AccessKit(ak_event) => {
                let target_id = ak_event.window_id;
                let should_close = self
                    .windows
                    .get_mut(&target_id)
                    .is_some_and(|entry| entry.handle_accesskit(ak_event.window_event));
                if should_close {
                    self.close_window(target_id, event_loop);
                }
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let should_close =
            self.windows.get_mut(&id).is_some_and(|entry| entry.handle_window_event(event));
        if let Some(entry) = self.windows.get(&id)
            && entry.last_error.is_some()
        {
            self.last_error.clone_from(&entry.last_error);
        }
        if should_close {
            self.close_window(id, event_loop);
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if !self.pending_windows.is_empty() {
            self.spawn_pending(event_loop);
        }
        let mut earliest: Option<Instant> = None;
        for entry in self.windows.values_mut() {
            if let Some(d) = entry.tick_timers() {
                earliest = Some(earliest.map_or(d, |prev| prev.min(d)));
            }
        }
        if let Some(deadline) = earliest {
            event_loop.set_control_flow(ControlFlow::WaitUntil(deadline));
        } else {
            event_loop.set_control_flow(ControlFlow::Wait);
        }
    }
}

/// Syncs OS IME permission (`set_ime_allowed`) strictly when focus enters/leaves an editable input.
pub(super) fn sync_ime_allowed(
    window: &winit::window::Window,
    state: &mut super::window::WindowState,
    app: &AppState,
) {
    if state.set_ime_allowed(app.focused_is_input()) {
        window.set_ime_allowed(state.ime_allowed);
    }
}

/// Runs the `winit` event loop with a [`ShellHost`].
///
/// # Errors
///
/// Returns [`RsswindError::Shell`] if event-loop creation or execution fails.
pub fn run_shell<P: FramePresenter>(
    config: WindowConfig,
    app: AppState,
    presenter: P,
) -> Result<()> {
    let event_loop = winit::event_loop::EventLoop::<ShellEvent>::with_user_event()
        .build()
        .map_err(|err| RsswindError::Shell {
            message: format!("failed to build event loop: {err}"),
        })?;
    let proxy = event_loop.create_proxy();
    let mut host = ShellHost::new(config, app, presenter, proxy);
    event_loop.run_app(&mut host).map_err(|err| RsswindError::Shell {
        message: format!("event loop failed: {err}"),
    })?;
    if let Some(err) = host.last_error().cloned() {
        return Err(err);
    }
    Ok(())
}
