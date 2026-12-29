//! Per-window runtime state entry backing multi-window [`super::winit_host::ShellHost`].

use std::sync::Arc;
use std::time::Instant;

use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoopProxy};
use winit::keyboard::ModifiersState;
use winit::window::{Theme, Window};

use crate::error::{Result, RsswindError};
use crate::ui::AppState;

use super::a11y::{apply_a11y_outcome, build_a11y_tree};
use super::a11y_accesskit::{dispatch_accesskit_action, window_attributes_for_accesskit};
use super::input_map::{
    convert_winit_key, drain_actions_for_multi, handle_focus_lost, handle_ime_event,
    handle_viewport_change, push_a11y_for, render_and_present_frame, scroll_delta_to_offset,
    sync_platform_window_hints, tick_window_timers,
};
use super::window::{FramePresenter, WindowConfig, WindowState};
use super::winit_host::{ShellEvent, sync_ime_allowed};

/// Self-contained per-window state for multi-window `winit` hosting.
pub(super) struct WindowEntry<P: FramePresenter> {
    pub(super) state: WindowState,
    pub(super) app: AppState,
    pub(super) presenter: P,
    pub(super) window: Arc<Window>,
    pub(super) accesskit: accesskit_winit::Adapter,
    modifiers: ModifiersState,
    pointer_logical: [f32; 2],
    last_anim_tick: Option<Instant>,
    pub(super) last_error: Option<RsswindError>,
}

impl<P: FramePresenter> WindowEntry<P> {
    pub(super) fn spawn(
        config: &WindowConfig,
        mut app: AppState,
        mut presenter: P,
        event_loop: &ActiveEventLoop,
        proxy: &EventLoopProxy<ShellEvent>,
    ) -> Result<Self> {
        let mut state = WindowState::from_config(config);
        let attrs = window_attributes_for_accesskit(
            &config.title,
            config.logical_width,
            config.logical_height,
        )
        .with_decorations(config.decorations);
        let window =
            Arc::new(event_loop.create_window(attrs).map_err(|err| RsswindError::Shell {
                message: format!("failed to create window: {err}"),
            })?);
        let accesskit =
            accesskit_winit::Adapter::with_event_loop_proxy(event_loop, &window, proxy.clone());
        if let Some(theme) = window.theme() {
            app.set_prefers_dark(theme == Theme::Dark);
        }
        sync_ime_allowed(&window, &mut state, &app);
        presenter.attach_window(Arc::clone(&window))?;
        window.set_visible(true);
        let scale = window.scale_factor();
        let size = window.inner_size();
        state.scale_factor_changed(scale);
        state.resize(size.width, size.height);
        let last_error = presenter.resize(size.width, size.height, state.scale_factor).err();
        state.request_redraw();
        Ok(Self {
            state,
            app,
            presenter,
            window,
            accesskit,
            modifiers: ModifiersState::empty(),
            pointer_logical: [0.0, 0.0],
            last_anim_tick: None,
            last_error,
        })
    }

    pub(super) fn handle_accesskit(&mut self, ev: accesskit_winit::WindowEvent) -> bool {
        match ev {
            accesskit_winit::WindowEvent::InitialTreeRequested => {
                push_a11y_for(Some(&mut self.accesskit), &self.app);
                false
            }
            accesskit_winit::WindowEvent::ActionRequested(req) => {
                let tree =
                    build_a11y_tree(self.app.root(), self.app.resolved(), self.app.focused());
                let outcome = dispatch_accesskit_action(&tree, &req);
                let changed = apply_a11y_outcome(&mut self.app, outcome);
                self.mark_if_changed(changed, true);
                sync_ime_allowed(&self.window, &mut self.state, &self.app);
                drain_actions_for_multi(&mut self.app, Some(&self.window))
            }
            accesskit_winit::WindowEvent::AccessibilityDeactivated => false,
        }
    }

    /// Processes a single `WindowEvent`, returning `true` if this window should close.
    pub(super) fn handle_window_event(&mut self, event: WindowEvent) -> bool {
        self.accesskit.process_event(&self.window, &event);
        match event {
            WindowEvent::CloseRequested => return true,
            WindowEvent::Resized(s) if self.state.resize(s.width, s.height) => {
                handle_viewport_change(
                    &mut self.app,
                    &mut self.state,
                    &mut self.presenter,
                    &mut self.last_error,
                );
            }
            WindowEvent::ScaleFactorChanged {
                scale_factor,
                ..
            } if self.state.scale_factor_changed(scale_factor) => {
                handle_viewport_change(
                    &mut self.app,
                    &mut self.state,
                    &mut self.presenter,
                    &mut self.last_error,
                );
            }
            WindowEvent::ThemeChanged(theme) => {
                self.app.set_prefers_dark(theme == Theme::Dark);
                self.state.request_redraw();
            }
            WindowEvent::ModifiersChanged(m) => self.modifiers = m.state(),
            WindowEvent::Focused(false) => {
                handle_focus_lost(&mut self.app, &mut self.state, &mut self.modifiers);
            }
            WindowEvent::CursorLeft {
                ..
            } => {
                let d = self.app.pointer_leave().needs_redraw;
                self.mark_if_changed(d, false);
                self.sync_hints();
            }
            WindowEvent::HoveredFile(path) => {
                let d = self.app.file_hovered(path).needs_redraw;
                self.mark_if_changed(d, false);
            }
            WindowEvent::HoveredFileCancelled => {
                let d = self.app.file_hover_cancelled().needs_redraw;
                self.mark_if_changed(d, false);
            }
            WindowEvent::DroppedFile(path) => {
                let d = self.app.file_dropped(path).needs_redraw;
                self.mark_if_changed(d, true);
            }
            WindowEvent::Ime(ime) => {
                let d = handle_ime_event(ime, &mut self.app, &mut self.state);
                self.mark_if_changed(d, true);
            }
            WindowEvent::CursorMoved {
                ..
            }
            | WindowEvent::MouseInput {
                ..
            }
            | WindowEvent::MouseWheel {
                ..
            } => return self.handle_pointer_event(&event),
            WindowEvent::KeyboardInput {
                event,
                ..
            } if event.state == ElementState::Pressed => {
                let key_ev = convert_winit_key(&event, self.modifiers);
                let d = self.app.handle_key_event(&key_ev).needs_redraw;
                self.mark_if_changed(d, true);
                sync_ime_allowed(&self.window, &mut self.state, &self.app);
                return drain_actions_for_multi(&mut self.app, Some(&self.window));
            }
            WindowEvent::RedrawRequested if self.state.should_redraw() || self.app.is_dirty() => {
                self.last_error = render_and_present_frame(
                    &mut self.app,
                    &mut self.state,
                    Some(&self.window),
                    &mut self.presenter,
                );
            }
            _ => {}
        }
        false
    }

    fn handle_pointer_event(&mut self, event: &WindowEvent) -> bool {
        match event {
            WindowEvent::CursorMoved {
                position,
                ..
            } => {
                let p = position.to_logical::<f32>(self.state.scale_factor);
                self.pointer_logical = [p.x, p.y];
                let d = self.app.pointer_move(p.x, p.y).needs_redraw;
                self.mark_if_changed(d, false);
                self.sync_hints();
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => {
                let [x, y] = self.pointer_logical;
                let res = if *state == ElementState::Pressed {
                    self.app.pointer_down_with_mods(x, y, self.modifiers.shift_key())
                } else {
                    self.app.pointer_up(x, y)
                };
                self.mark_if_changed(res.needs_redraw, true);
                sync_ime_allowed(&self.window, &mut self.state, &self.app);
                return drain_actions_for_multi(&mut self.app, Some(&self.window));
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Right,
                ..
            } => {
                let [x, y] = self.pointer_logical;
                let d = self.app.pointer_right_click(x, y).needs_redraw;
                self.mark_if_changed(d, false);
            }
            WindowEvent::MouseWheel {
                delta,
                ..
            } => {
                let [dx, dy] = scroll_delta_to_offset(*delta, self.state.scale_factor);
                let [x, y] = self.pointer_logical;
                let d = self.app.wheel_scroll(x, y, dx, dy).needs_redraw;
                self.mark_if_changed(d, false);
            }
            _ => {}
        }
        false
    }

    pub(super) fn tick_timers(&mut self) -> Option<Instant> {
        let deadline = tick_window_timers(&mut self.app, &mut self.state, &mut self.last_anim_tick);
        if self.state.should_redraw() || self.app.is_dirty() {
            self.window.request_redraw();
        }
        deadline
    }

    fn sync_hints(&mut self) {
        sync_platform_window_hints(&self.window, &mut self.state, self.app.cursor());
    }

    fn mark_if_changed(&mut self, changed: bool, push_a11y: bool) {
        if changed {
            self.state.request_redraw();
            if push_a11y {
                push_a11y_for(Some(&mut self.accesskit), &self.app);
            }
        }
    }
}
