//! Integration between `crate::anim::AnimationScheduler` and `AppState`.

use std::collections::BTreeMap;

use crate::anim::{ActiveTransition, AnimValue, EasingFunction};
use crate::ir::{ComputedStyle, NodeId};

use super::runtime::AppState;

/// Applies a single interpolated [`AnimValue`] onto a node's [`ComputedStyle`].
pub(super) fn apply_anim_value(style: &mut ComputedStyle, prop: &str, value: AnimValue) {
    match (prop, value) {
        ("opacity", AnimValue::Number(n)) => style.opacity = n.clamp(0.0, 1.0),
        (
            "background-color",
            AnimValue::Color {
                value,
                ..
            },
        ) => {
            style.background = value;
        }
        (
            "color",
            AnimValue::Color {
                value,
                ..
            },
        ) => {
            style.text.color = value;
        }
        ("width", AnimValue::Length(px)) => style.width = Some(px.max(0.0)),
        ("height", AnimValue::Length(px)) => style.height = Some(px.max(0.0)),
        ("translate-x", AnimValue::Length(px)) => style.transform.translate_x = px,
        ("translate-y", AnimValue::Length(px)) => style.transform.translate_y = px,
        ("scale-x", AnimValue::Number(n)) => style.transform.scale_x = n,
        ("scale-y", AnimValue::Number(n)) => style.transform.scale_y = n,
        ("rotate", AnimValue::AngleDeg(deg)) => style.transform.rotate_deg = deg,
        _ => {}
    }
}

/// Reads an animatable property value from a [`ComputedStyle`].
pub(super) fn sample_style_prop(style: &ComputedStyle, prop: &str) -> Option<AnimValue> {
    match prop {
        "opacity" => Some(AnimValue::Number(style.opacity)),
        "background-color" => Some(AnimValue::Color {
            value: style.background,
            space: crate::ir::ColorSpace::LinearSrgb,
        }),
        "color" => Some(AnimValue::Color {
            value: style.text.color,
            space: crate::ir::ColorSpace::LinearSrgb,
        }),
        "width" => style.width.map(AnimValue::Length),
        "height" => style.height.map(AnimValue::Length),
        "translate-x" => Some(AnimValue::Length(style.transform.translate_x)),
        "translate-y" => Some(AnimValue::Length(style.transform.translate_y)),
        "scale-x" => Some(AnimValue::Number(style.transform.scale_x)),
        "scale-y" => Some(AnimValue::Number(style.transform.scale_y)),
        "rotate" => Some(AnimValue::AngleDeg(style.transform.rotate_deg)),
        _ => None,
    }
}

/// Schedules transitions for properties that changed between `prev` and `next` styles.
pub(super) fn queue_style_transitions(
    scheduler: &mut crate::anim::AnimationScheduler,
    id: NodeId,
    prev: &ComputedStyle,
    next: &ComputedStyle,
) {
    if next.transitions.is_empty() {
        return;
    }
    let candidate_props = [
        "opacity",
        "background-color",
        "color",
        "width",
        "height",
        "translate-x",
        "translate-y",
        "scale-x",
        "scale-y",
        "rotate",
    ];
    for spec in &next.transitions {
        if spec.duration_ms <= 0.0 {
            continue;
        }
        let easing = match spec.timing.as_str() {
            "linear" => EasingFunction::Linear,
            "ease-in" => EasingFunction::EaseIn,
            "ease-out" => EasingFunction::EaseOut,
            "ease-in-out" => EasingFunction::EaseInOut,
            _ => EasingFunction::Ease,
        };
        for prop in candidate_props {
            let matches = spec.property == "all" || spec.property == prop;
            if !matches {
                continue;
            }
            if let (Some(from), Some(to)) =
                (sample_style_prop(prev, prop), sample_style_prop(next, prop))
                && from != to
            {
                scheduler.start_transition(ActiveTransition {
                    node: id,
                    property: prop.to_owned(),
                    from,
                    to,
                    elapsed_secs: 0.0,
                    delay_secs: spec.delay_ms.max(0.0) / 1000.0,
                    duration_secs: spec.duration_ms / 1000.0,
                    easing,
                });
            }
        }
    }
}

impl AppState {
    /// Returns `true` when at least one CSS transition or `@keyframes` animation is active.
    #[must_use]
    pub const fn has_active_animations(&self) -> bool {
        self.anim_scheduler.active_count() > 0
    }

    /// Advances active CSS transitions and animations by `dt_ms` milliseconds.
    ///
    /// Returns `true` when any node changed and a redraw should be scheduled.
    pub fn tick_animations(&mut self, dt_ms: f32) -> bool {
        self.anim_scheduler.set_reduced_motion(self.media_env.prefers_reduced_motion);
        let outcome = self.anim_scheduler.tick(dt_ms / 1000.0);
        if !outcome.needs_redraw {
            return false;
        }
        self.anim_overrides.clear();
        for ((id, prop), value) in outcome.resolved_values {
            self.anim_overrides.entry(id).or_default().insert(prop, value);
        }
        self.dirty = true;
        true
    }

    /// Schedules an explicit CSS transition on `id`.
    pub fn start_transition(&mut self, transition: ActiveTransition) {
        self.anim_scheduler.start_transition(transition);
        self.dirty = true;
    }

    /// Schedules an explicit `@keyframes` animation on `id`.
    pub fn start_animation(&mut self, animation: crate::anim::ActiveAnimation) {
        self.anim_scheduler.start_animation(animation);
        self.dirty = true;
    }

    /// Applies any active interpolated animation overrides onto `style`.
    pub(super) fn apply_active_anim_overrides(
        overrides: &BTreeMap<NodeId, BTreeMap<String, AnimValue>>,
        id: NodeId,
        style: &mut ComputedStyle,
    ) {
        if let Some(map) = overrides.get(&id) {
            for (prop, &value) in map {
                apply_anim_value(style, prop, value);
            }
        }
    }
}
