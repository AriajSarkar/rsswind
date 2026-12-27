//! Built-in Tailwind v4 animation presets (`spin`, `ping`, `pulse`, `bounce`) and smooth-scroll math.

use std::collections::BTreeMap;

use super::easing::EasingFunction;
use super::interpolate::AnimValue;
use super::keyframes::{KeyframeStop, KeyframesRule};
use super::timeline::{ActiveAnimation, AnimationDirection, FillMode, IterationCount};
use crate::ir::NodeId;

fn stop(offset: f32, easing: EasingFunction, pairs: &[(&str, AnimValue)]) -> KeyframeStop {
    let mut values = BTreeMap::new();
    for &(k, v) in pairs {
        values.insert(k.to_owned(), v);
    }
    KeyframeStop::new(offset, easing, values)
}

/// Tailwind `animate-spin`: linear 360° rotation (`1s linear infinite`).
#[must_use]
pub fn animate_spin(node: NodeId) -> ActiveAnimation {
    ActiveAnimation {
        node,
        keyframes: KeyframesRule::new(
            "spin",
            vec![
                stop(0.0, EasingFunction::Linear, &[("rotate", AnimValue::AngleDeg(0.0))]),
                stop(1.0, EasingFunction::Linear, &[("rotate", AnimValue::AngleDeg(360.0))]),
            ],
        ),
        elapsed_secs: 0.0,
        delay_secs: 0.0,
        duration_secs: 1.0,
        easing: EasingFunction::Linear,
        iterations: IterationCount::Infinite,
        direction: AnimationDirection::Normal,
        fill_mode: FillMode::None,
    }
}

/// Tailwind `animate-ping`: radar scale + fade (`1s cubic-bezier(0, 0, 0.2, 1) infinite`).
#[must_use]
pub fn animate_ping(node: NodeId) -> ActiveAnimation {
    let ease = EasingFunction::CubicBezier(0.0, 0.0, 0.2, 1.0);
    ActiveAnimation {
        node,
        keyframes: KeyframesRule::new(
            "ping",
            vec![
                stop(
                    0.0,
                    ease,
                    &[("scale", AnimValue::Number(1.0)), ("opacity", AnimValue::Number(1.0))],
                ),
                stop(
                    0.75,
                    ease,
                    &[("scale", AnimValue::Number(2.0)), ("opacity", AnimValue::Number(0.0))],
                ),
                stop(
                    1.0,
                    ease,
                    &[("scale", AnimValue::Number(2.0)), ("opacity", AnimValue::Number(0.0))],
                ),
            ],
        ),
        elapsed_secs: 0.0,
        delay_secs: 0.0,
        duration_secs: 1.0,
        easing: ease,
        iterations: IterationCount::Infinite,
        direction: AnimationDirection::Normal,
        fill_mode: FillMode::None,
    }
}

/// Tailwind `animate-pulse`: soft opacity throb (`2s cubic-bezier(0.4, 0, 0.6, 1) infinite`).
#[must_use]
pub fn animate_pulse(node: NodeId) -> ActiveAnimation {
    let ease = EasingFunction::CubicBezier(0.4, 0.0, 0.6, 1.0);
    ActiveAnimation {
        node,
        keyframes: KeyframesRule::new(
            "pulse",
            vec![
                stop(0.0, ease, &[("opacity", AnimValue::Number(1.0))]),
                stop(0.5, ease, &[("opacity", AnimValue::Number(0.5))]),
                stop(1.0, ease, &[("opacity", AnimValue::Number(1.0))]),
            ],
        ),
        elapsed_secs: 0.0,
        delay_secs: 0.0,
        duration_secs: 2.0,
        easing: ease,
        iterations: IterationCount::Infinite,
        direction: AnimationDirection::Normal,
        fill_mode: FillMode::None,
    }
}

/// Tailwind `animate-bounce`: vertical bounce (`1s infinite`).
#[must_use]
pub fn animate_bounce(node: NodeId) -> ActiveAnimation {
    let fall = EasingFunction::CubicBezier(0.8, 0.0, 1.0, 1.0);
    let rise = EasingFunction::CubicBezier(0.0, 0.0, 0.2, 1.0);
    ActiveAnimation {
        node,
        keyframes: KeyframesRule::new(
            "bounce",
            vec![
                stop(0.0, fall, &[("translate-y", AnimValue::Percentage(-25.0))]),
                stop(0.5, rise, &[("translate-y", AnimValue::Percentage(0.0))]),
                stop(1.0, fall, &[("translate-y", AnimValue::Percentage(-25.0))]),
            ],
        ),
        elapsed_secs: 0.0,
        delay_secs: 0.0,
        duration_secs: 1.0,
        easing: fall,
        iterations: IterationCount::Infinite,
        direction: AnimationDirection::Normal,
        fill_mode: FillMode::None,
    }
}

/// Looks up a built-in Tailwind v4 animation preset (`spin`, `ping`, `pulse`, `bounce`).
#[must_use]
pub fn builtin_animation(name: &str, node: NodeId) -> Option<ActiveAnimation> {
    match name.trim() {
        "spin" | "animate-spin" => Some(animate_spin(node)),
        "ping" | "animate-ping" => Some(animate_ping(node)),
        "pulse" | "animate-pulse" => Some(animate_pulse(node)),
        "bounce" | "animate-bounce" => Some(animate_bounce(node)),
        _ => None,
    }
}

/// Samples one step of CSS `scroll-behavior: smooth` interpolation toward `target`.
///
/// Returns `(next_offset, done)`. Snaps immediately when `reduced_motion` is true or remaining
/// distance is `< 0.5` logical pixels.
#[must_use]
pub fn step_smooth_scroll(
    current: f32,
    target: f32,
    dt_secs: f32,
    reduced_motion: bool,
) -> (f32, bool) {
    if reduced_motion || !dt_secs.is_finite() || !current.is_finite() || !target.is_finite() {
        return (target, true);
    }
    let delta = target - current;
    if delta.abs() < 0.5 {
        return (target, true);
    }
    // Exponential ease-out (~120–180ms settle feel at 60–144 Hz, frame-rate independent).
    let alpha = 1.0 - (-dt_secs.max(0.0) * 14.0).exp();
    let next = delta.mul_add(alpha.clamp(0.0, 1.0), current);
    if (target - next).abs() < 0.5 {
        (target, true)
    } else {
        (next, false)
    }
}
