//! Pure `winit` input conversion and window-action execution helpers.

use winit::event::MouseScrollDelta;
use winit::event_loop::ActiveEventLoop;
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::window::Window;

use crate::ui::{KeyCode, KeyEvent, WindowAction};

const WHEEL_LINE_PIXELS: f32 = 32.0;

/// Converts a `winit::event::MouseScrollDelta` into logical `[dx, dy]` scroll-offset deltas.
///
/// Per `winit 0.30` docs, positive `LineDelta`/`PixelDelta` values indicate the **content** should
/// move right/down (revealing more content left/up). Therefore negating both variants yields
/// consistent natural scroll-offset signs:
/// - scrolling the wheel **down** (`LineDelta(0.0, -1.0)`) **increases** `scroll_y` (`+32.0`),
/// - scrolling the wheel **up** (`LineDelta(0.0, 1.0)`) **decreases** `scroll_y` (`-32.0`),
/// - scrolling the wheel **right** (`LineDelta(-1.0, 0.0)`) **increases** `scroll_x` (`+32.0`),
/// - `PixelDelta` applies the same sign convention after dividing by `scale_factor`.
#[must_use]
pub fn scroll_delta_to_offset(delta: MouseScrollDelta, scale_factor: f64) -> [f32; 2] {
    let scale = if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor.clamp(0.5, 4.0)
    } else {
        1.0
    };
    let (dx, dy) = match delta {
        MouseScrollDelta::LineDelta(x, y) => (-x * WHEEL_LINE_PIXELS, -y * WHEEL_LINE_PIXELS),
        MouseScrollDelta::PixelDelta(pos) => {
            let logical = pos.to_logical::<f32>(scale);
            (-logical.x, -logical.y)
        }
    };
    [normalize_zero(dx), normalize_zero(dy)]
}

fn normalize_zero(value: f32) -> f32 {
    if value == 0.0 {
        0.0
    } else {
        value
    }
}

/// Converts a pressed `winit::event::KeyEvent` plus current modifiers into a [`KeyEvent`].
#[must_use]
pub fn convert_winit_key(event: &winit::event::KeyEvent, modifiers: ModifiersState) -> KeyEvent {
    let key = match &event.logical_key {
        Key::Named(NamedKey::Tab) => KeyCode::Tab,
        Key::Named(NamedKey::Enter) => KeyCode::Enter,
        Key::Named(NamedKey::Space) => KeyCode::Space,
        Key::Named(NamedKey::Escape) => KeyCode::Escape,
        Key::Named(NamedKey::Backspace) => KeyCode::Backspace,
        Key::Named(NamedKey::Delete) => KeyCode::Delete,
        Key::Named(NamedKey::ArrowLeft) => KeyCode::ArrowLeft,
        Key::Named(NamedKey::ArrowRight) => KeyCode::ArrowRight,
        Key::Named(NamedKey::ArrowUp) => KeyCode::ArrowUp,
        Key::Named(NamedKey::ArrowDown) => KeyCode::ArrowDown,
        Key::Named(NamedKey::Home) => KeyCode::Home,
        Key::Named(NamedKey::End) => KeyCode::End,
        Key::Named(NamedKey::PageUp) => KeyCode::PageUp,
        Key::Named(NamedKey::PageDown) => KeyCode::PageDown,
        Key::Character(s) => {
            let mut chars = s.chars();
            if let (Some(ch), None) = (chars.next(), chars.next()) {
                KeyCode::Char(ch)
            } else {
                KeyCode::Other(s.to_string())
            }
        }
        other => KeyCode::Other(format!("{other:?}")),
    };
    let text = event.text.as_deref().filter(|s| !s.is_empty()).map(str::to_owned);
    KeyEvent {
        key,
        text,
        ctrl: modifiers.control_key(),
        shift: modifiers.shift_key(),
        alt: modifiers.alt_key(),
        meta: modifiers.super_key(),
    }
}

/// Applies queued frameless-window actions against the live `winit` window and event loop.
pub fn execute_window_action(action: WindowAction, window: &Window, event_loop: &ActiveEventLoop) {
    match action {
        WindowAction::Minimize => window.set_minimized(true),
        WindowAction::ToggleMaximize => window.set_maximized(!window.is_maximized()),
        WindowAction::Close => event_loop.exit(),
        WindowAction::DragWindow => {
            let _ = window.drag_window();
        }
    }
}

/// Syncs platform cursor icon and IME candidate rectangle onto `window`.
pub fn sync_platform_window_hints(
    window: &Window,
    state: &mut super::window::WindowState,
    cursor: crate::ir::CursorKind,
) {
    if state.set_cursor(cursor) {
        window.set_cursor(crate::ui::to_cursor_icon(state.cursor));
    }
    if let Some(area) = state.ime_cursor_area {
        window.set_ime_cursor_area(
            winit::dpi::LogicalPosition::new(f64::from(area.x), f64::from(area.y)),
            winit::dpi::LogicalSize::new(
                f64::from(area.width.max(1.0)),
                f64::from(area.height.max(1.0)),
            ),
        );
    }
}

/// Runs the `winit` event loop with a [`super::winit_host::ShellHost`].
///
/// # Errors
///
/// Returns [`crate::RsswindError::Shell`] if event-loop creation or execution fails.
pub fn run_shell_host<P: super::window::FramePresenter>(
    config: super::window::WindowConfig,
    app: crate::ui::AppState,
    presenter: P,
) -> crate::error::Result<()> {
    let event_loop =
        winit::event_loop::EventLoop::<super::winit_host::ShellEvent>::with_user_event()
            .build()
            .map_err(|err| crate::RsswindError::Shell {
                message: format!("failed to build event loop: {err}"),
            })?;
    let proxy = event_loop.create_proxy();
    let mut host = super::winit_host::ShellHost::new(config, app, presenter, proxy);
    event_loop.run_app(&mut host).map_err(|err| crate::RsswindError::Shell {
        message: format!("event loop failed: {err}"),
    })?;
    if let Some(err) = host.last_error().cloned() {
        return Err(err);
    }
    Ok(())
}

/// Drains queued window actions from `app` and executes them against `window`.
pub(super) fn drain_actions_for(
    app: &mut crate::ui::AppState,
    window: Option<&Window>,
    event_loop: &ActiveEventLoop,
) {
    if let Some(win) = window {
        for action in app.take_window_actions() {
            execute_window_action(action, win, event_loop);
        }
    }
}

/// Builds and pushes an updated AccessKit tree snapshot if `adapter` is attached.
pub(super) fn push_a11y_for(
    adapter: Option<&mut accesskit_winit::Adapter>,
    app: &crate::ui::AppState,
) {
    if let Some(ad) = adapter {
        let tree = super::a11y::build_a11y_tree(app.root(), app.resolved(), app.focused());
        ad.update_if_active(|| super::a11y_accesskit::to_accesskit_update(&tree));
    }
}

/// Applies an incoming `winit::event::Ime` update to `app` and `state`.
pub(super) fn handle_ime_event(
    ime: winit::event::Ime,
    app: &mut crate::ui::AppState,
    state: &mut super::window::WindowState,
) -> bool {
    match ime {
        winit::event::Ime::Enabled => {
            state.set_ime_enabled(true);
            false
        }
        winit::event::Ime::Preedit(text, cursor) => {
            let changed = app.set_preedit(text.clone(), cursor);
            state.handle_ime_preedit(text, cursor);
            changed
        }
        winit::event::Ime::Commit(text) => {
            let res = app.insert_text(&text);
            state.handle_ime_commit(text);
            res.needs_redraw
        }
        winit::event::Ime::Disabled => {
            let changed = app.set_preedit(String::new(), None);
            state.set_ime_enabled(false);
            changed
        }
    }
}

/// Syncs `app`'s viewport media-query dimensions from the current [`super::window::WindowState`].
pub fn sync_media_viewport(app: &mut crate::ui::AppState, state: &super::window::WindowState) {
    let [lw, lh] = state.logical_size();
    let mut env = app.media_env().clone();
    if (env.viewport_width - lw).abs() > 0.01 || (env.viewport_height - lh).abs() > 0.01 {
        env.viewport_width = lw;
        env.viewport_height = lh;
        app.set_media_env(env);
    }
}

/// Syncs `app`'s focused input caret rect onto `window` for OS IME candidate placement.
pub(super) fn sync_ime_cursor_area(
    window: &Window,
    state: &mut super::window::WindowState,
    app: &crate::ui::AppState,
) {
    if state.set_ime_cursor_area(app.focused_input_caret_rect())
        && let Some(area) = state.ime_cursor_area
    {
        window.set_ime_cursor_area(
            winit::dpi::LogicalPosition::new(f64::from(area.x), f64::from(area.y)),
            winit::dpi::LogicalSize::new(
                f64::from(area.width.max(1.0)),
                f64::from(area.height.max(1.0)),
            ),
        );
    }
}

/// Clears stuck modifiers and transient pointer states (`active`, `hovered`) on focus loss.
pub(super) fn handle_focus_lost(
    app: &mut crate::ui::AppState,
    state: &mut super::window::WindowState,
    modifiers: &mut ModifiersState,
) {
    *modifiers = ModifiersState::empty();
    if app.clear_transient_pointer_state().needs_redraw {
        state.request_redraw();
    }
}

/// Handles `Resized` and `ScaleFactorChanged` updates on `app`, `state`, and `presenter`.
pub(super) fn handle_viewport_change<P: super::window::FramePresenter>(
    app: &mut crate::ui::AppState,
    state: &mut super::window::WindowState,
    presenter: &mut P,
    last_error: &mut Option<crate::error::RsswindError>,
) {
    sync_media_viewport(app, state);
    let [w, h] = state.physical_size;
    *last_error = presenter.resize(w, h, state.scale_factor).err();
    app.mark_dirty();
}

/// Builds the display list, syncs the OS IME candidate rect, and presents one frame.
pub(super) fn render_and_present_frame<P: super::window::FramePresenter>(
    app: &mut crate::ui::AppState,
    state: &mut super::window::WindowState,
    window: Option<&Window>,
    presenter: &mut P,
) -> Option<crate::error::RsswindError> {
    let [w, h] = state.physical_size;
    #[allow(clippy::cast_possible_truncation)]
    let dpi_scale = state.scale_factor as f32;
    let _ = app.take_dirty();
    let res = app.ensure_display_list(w, h, dpi_scale, crate::ir::Color::TRANSPARENT);
    let err = if let Err(err) = res {
        Some(err)
    } else {
        if let Some(win) = window {
            sync_ime_cursor_area(win, state, app);
        }
        presenter.present(app, w, h, state.scale_factor).err()
    };
    state.clear_dirty();
    err
}

/// Advances animations and sets `winit` `ControlFlow` (`WaitUntil` while active, `Wait` when idle).
pub(super) fn tick_animations_and_control_flow(
    app: &mut crate::ui::AppState,
    state: &mut super::window::WindowState,
    last_anim_tick: &mut Option<std::time::Instant>,
    event_loop: &ActiveEventLoop,
) {
    if app.has_active_animations() {
        let now = std::time::Instant::now();
        let dt_ms = last_anim_tick
            .map_or(16.6, |prev| now.saturating_duration_since(prev).as_secs_f32() * 1000.0);
        *last_anim_tick = Some(now);
        if app.tick_animations(dt_ms) {
            state.request_redraw();
        }
        event_loop.set_control_flow(winit::event_loop::ControlFlow::WaitUntil(
            now + std::time::Duration::from_millis(16),
        ));
    } else {
        *last_anim_tick = None;
        event_loop.set_control_flow(winit::event_loop::ControlFlow::Wait);
    }
}
