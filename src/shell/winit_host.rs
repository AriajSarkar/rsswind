//! `winit 0.30.13` `ApplicationHandler` shell with AccessKit, DPI, IME, input, and GPU presenting.

use std::sync::Arc;

use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoopProxy};
use winit::keyboard::ModifiersState;
use winit::window::{Window, WindowId};

use crate::error::{Result, RsswindError};
use crate::ui::AppState;

use super::a11y::{
    apply_a11y_outcome, build_a11y_tree, dispatch_accesskit_action, window_attributes_for_accesskit,
};
pub use super::input_map::{convert_winit_key, execute_window_action, scroll_delta_to_offset};
use super::input_map::{
    drain_actions_for, handle_ime_event, push_a11y_for, sync_media_viewport,
    sync_platform_window_hints,
};
use super::window::{FramePresenter, WindowConfig, WindowState};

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

/// Event-driven `winit` window shell redrawing strictly when dirty (0% idle CPU).
pub struct ShellHost<P: FramePresenter> {
    config: WindowConfig,
    state: WindowState,
    app: AppState,
    presenter: P,
    proxy: EventLoopProxy<ShellEvent>,
    window: Option<Arc<Window>>,
    accesskit: Option<accesskit_winit::Adapter>,
    modifiers: ModifiersState,
    pointer_logical: [f32; 2],
    last_anim_tick: Option<std::time::Instant>,
    last_error: Option<RsswindError>,
}

impl<P: FramePresenter> ShellHost<P> {
    /// Creates a new `winit` shell host backed by the given `app` and `presenter`.
    #[must_use]
    pub fn new(
        config: WindowConfig,
        app: AppState,
        presenter: P,
        proxy: EventLoopProxy<ShellEvent>,
    ) -> Self {
        let state = WindowState::from_config(&config);
        Self {
            config,
            state,
            app,
            presenter,
            proxy,
            window: None,
            accesskit: None,
            modifiers: ModifiersState::empty(),
            pointer_logical: [0.0, 0.0],
            last_anim_tick: None,
            last_error: None,
        }
    }

    /// Returns the most recent presenter or window error, if any occurred.
    #[must_use]
    pub const fn last_error(&self) -> Option<&RsswindError> {
        self.last_error.as_ref()
    }

    fn sync_platform_hints(&mut self) {
        if let Some(window) = &self.window {
            sync_platform_window_hints(window, &mut self.state, self.app.cursor());
        }
    }

    fn drain_window_actions(&mut self, event_loop: &ActiveEventLoop) {
        drain_actions_for(&mut self.app, self.window.as_deref(), event_loop);
    }

    fn push_a11y_update(&mut self) {
        push_a11y_for(self.accesskit.as_mut(), &self.app);
    }

    fn resize_presenter(&mut self, width: u32, height: u32) {
        if let Err(err) = self.presenter.resize(width, height, self.state.scale_factor) {
            self.last_error = Some(err);
        }
    }

    fn mark_if_changed(&mut self, changed: bool, push_a11y: bool) {
        if changed {
            self.state.request_redraw();
            if push_a11y {
                self.push_a11y_update();
            }
        }
    }
}

impl<P: FramePresenter> ApplicationHandler<ShellEvent> for ShellHost<P> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = window_attributes_for_accesskit(
            &self.config.title,
            self.config.logical_width,
            self.config.logical_height,
        )
        .with_decorations(self.config.decorations);
        let window = match event_loop.create_window(attrs) {
            Ok(win) => Arc::new(win),
            Err(err) => {
                self.last_error = Some(RsswindError::Shell {
                    message: format!("failed to create window: {err}"),
                });
                event_loop.exit();
                return;
            }
        };
        let adapter = accesskit_winit::Adapter::with_event_loop_proxy(
            event_loop,
            &window,
            self.proxy.clone(),
        );
        window.set_ime_allowed(true);
        if let Err(err) = self.presenter.attach_window(Arc::clone(&window)) {
            self.last_error = Some(err);
            event_loop.exit();
            return;
        }
        window.set_visible(true);
        let scale = window.scale_factor();
        let size = window.inner_size();
        self.state.scale_factor_changed(scale);
        self.state.resize(size.width, size.height);
        self.resize_presenter(size.width, size.height);
        self.window = Some(window);
        self.accesskit = Some(adapter);
        self.state.request_redraw();
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: ShellEvent) {
        match event {
            ShellEvent::ExternalDirty => self.state.request_redraw(),
            ShellEvent::AccessKit(ak_event) => match ak_event.window_event {
                accesskit_winit::WindowEvent::InitialTreeRequested => self.push_a11y_update(),
                accesskit_winit::WindowEvent::ActionRequested(req) => {
                    let tree =
                        build_a11y_tree(self.app.root(), self.app.resolved(), self.app.focused());
                    let outcome = dispatch_accesskit_action(&tree, &req);
                    let changed = apply_a11y_outcome(&mut self.app, outcome);
                    self.mark_if_changed(changed, true);
                    self.drain_window_actions(event_loop);
                }
                accesskit_winit::WindowEvent::AccessibilityDeactivated => {}
            },
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        if let (Some(adapter), Some(window)) = (&mut self.accesskit, &self.window) {
            adapter.process_event(window, &event);
        }
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) if self.state.resize(size.width, size.height) => {
                sync_media_viewport(&mut self.app, &self.state);
                self.resize_presenter(size.width, size.height);
                self.app.mark_dirty();
            }
            WindowEvent::ScaleFactorChanged {
                scale_factor,
                ..
            } if self.state.scale_factor_changed(scale_factor) => {
                sync_media_viewport(&mut self.app, &self.state);
                let [w, h] = self.state.physical_size;
                self.resize_presenter(w, h);
                self.app.mark_dirty();
            }
            WindowEvent::ModifiersChanged(mods) => self.modifiers = mods.state(),
            WindowEvent::Ime(ime) => {
                let dirty = handle_ime_event(ime, &mut self.app, &mut self.state);
                self.mark_if_changed(dirty, true);
            }
            WindowEvent::CursorMoved {
                position,
                ..
            } => {
                let p = position.to_logical::<f32>(self.state.scale_factor);
                self.pointer_logical = [p.x, p.y];
                let dirty = self.app.pointer_move(p.x, p.y).needs_redraw;
                self.mark_if_changed(dirty, false);
                self.sync_platform_hints();
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => {
                let [x, y] = self.pointer_logical;
                let res = match state {
                    ElementState::Pressed => self.app.pointer_down(x, y),
                    ElementState::Released => self.app.pointer_up(x, y),
                };
                self.mark_if_changed(res.needs_redraw, true);
                self.drain_window_actions(event_loop);
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Right,
                ..
            } => {
                let [x, y] = self.pointer_logical;
                let dirty = self.app.pointer_right_click(x, y).needs_redraw;
                self.mark_if_changed(dirty, false);
            }
            WindowEvent::MouseWheel {
                delta,
                ..
            } => {
                let [dx, dy] = scroll_delta_to_offset(delta, self.state.scale_factor);
                let [x, y] = self.pointer_logical;
                let dirty = self.app.wheel_scroll(x, y, dx, dy).needs_redraw;
                self.mark_if_changed(dirty, false);
            }
            WindowEvent::KeyboardInput {
                event,
                ..
            } if event.state == ElementState::Pressed => {
                let key_ev = convert_winit_key(&event, self.modifiers);
                let dirty = self.app.handle_key_event(&key_ev).needs_redraw;
                self.mark_if_changed(dirty, true);
                self.drain_window_actions(event_loop);
            }
            WindowEvent::RedrawRequested if self.state.should_redraw() || self.app.is_dirty() => {
                let [w, h] = self.state.physical_size;
                #[allow(clippy::cast_possible_truncation)]
                let dpi_scale = self.state.scale_factor as f32;
                let _ = self.app.take_dirty();
                if let Err(err) =
                    self.app.ensure_display_list(w, h, dpi_scale, crate::ir::Color::TRANSPARENT)
                {
                    self.last_error = Some(err);
                } else if let Err(err) =
                    self.presenter.present(&self.app, w, h, self.state.scale_factor)
                {
                    self.last_error = Some(err);
                }
                self.state.clear_dirty();
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        super::input_map::tick_animations_and_control_flow(
            &mut self.app,
            &mut self.state,
            &mut self.last_anim_tick,
            event_loop,
        );
        if (self.state.should_redraw() || self.app.is_dirty())
            && let Some(window) = &self.window
        {
            window.request_redraw();
        }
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
    super::input_map::run_shell_host(config, app, presenter)
}
