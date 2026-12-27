//! Integration between `crate::anim::AnimationScheduler` and `AppState`.

use std::collections::{BTreeMap, HashSet};

use crate::anim::{
    ActiveAnimation, ActiveTransition, AnimValue, AnimationDirection, FillMode, IterationCount,
    KeyframeStop, KeyframesRule,
};
use crate::css::Stylesheet;
use crate::ir::{AnimDirection, AnimFillMode, AnimPlayState, ComputedStyle, NodeId};

use super::runtime::AppState;
use super::runtime_anim_parse::{
    ANIMATABLE_PROPS, apply_anim_value, insert_anim_decl, parse_easing, parse_keyframe_offset,
    sample_style_prop, transition_matches_prop,
};

/// Starts CSS `@keyframes` animations declared via `style.animations` once per `(node, name)`.
pub(super) fn queue_style_animations(
    scheduler: &mut crate::anim::AnimationScheduler,
    started: &mut HashSet<(NodeId, String)>,
    sheet: &Stylesheet,
    id: NodeId,
    style: &ComputedStyle,
) {
    if style.animations.is_empty() {
        return;
    }
    for spec in &style.animations {
        if spec.name.is_empty() || !started.insert((id, spec.name.clone())) {
            continue;
        }
        let Some(rule) = sheet.keyframes.iter().find(|k| k.name == spec.name) else {
            if let Some(mut preset) = crate::anim::builtin_animation(&spec.name, id) {
                if spec.duration_ms > 0.0 {
                    preset.duration_secs = spec.duration_ms / 1000.0;
                }
                preset.delay_secs = spec.delay_ms / 1000.0;
                if let Some(n) = spec.iteration_count {
                    preset.iterations = IterationCount::Finite(n);
                }
                preset.direction = map_anim_direction(spec.direction);
                preset.fill_mode = map_anim_fill_mode(spec.fill_mode);
                scheduler.start_animation(preset);
                if spec.play_state == AnimPlayState::Paused {
                    scheduler.set_animation_paused(id, &spec.name, true);
                }
            }
            continue;
        };
        let mut stops = Vec::new();
        for stop in &rule.stops {
            let mut values = BTreeMap::new();
            let mut stop_easing = parse_easing(&spec.timing);
            for decl in &stop.declarations {
                if decl.property == "animation-timing-function" {
                    stop_easing = parse_easing(&decl.value);
                } else {
                    insert_anim_decl(&mut values, &decl.property, &decl.value);
                }
            }
            if !values.is_empty() {
                stops.push(KeyframeStop {
                    offset: parse_keyframe_offset(&stop.offset),
                    values,
                    easing: stop_easing,
                });
            }
        }
        if stops.is_empty() {
            continue;
        }
        let iterations =
            spec.iteration_count.map_or(IterationCount::Infinite, IterationCount::Finite);
        let direction = map_anim_direction(spec.direction);
        let fill_mode = map_anim_fill_mode(spec.fill_mode);
        scheduler.start_animation(ActiveAnimation {
            node: id,
            keyframes: KeyframesRule {
                name: rule.name.clone(),
                stops,
            },
            elapsed_secs: 0.0,
            delay_secs: spec.delay_ms / 1000.0,
            duration_secs: (spec.duration_ms / 1000.0).max(0.0),
            easing: parse_easing(&spec.timing),
            iterations,
            direction,
            fill_mode,
        });
        if spec.play_state == AnimPlayState::Paused {
            scheduler.set_animation_paused(id, &spec.name, true);
        }
    }
}

const fn map_anim_direction(direction: AnimDirection) -> AnimationDirection {
    match direction {
        AnimDirection::Normal => AnimationDirection::Normal,
        AnimDirection::Reverse => AnimationDirection::Reverse,
        AnimDirection::Alternate => AnimationDirection::Alternate,
        AnimDirection::AlternateReverse => AnimationDirection::AlternateReverse,
    }
}

const fn map_anim_fill_mode(fill_mode: AnimFillMode) -> FillMode {
    match fill_mode {
        AnimFillMode::None => FillMode::None,
        AnimFillMode::Forwards => FillMode::Forwards,
        AnimFillMode::Backwards => FillMode::Backwards,
        AnimFillMode::Both => FillMode::Both,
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
    for spec in &next.transitions {
        if spec.duration_ms <= 0.0 {
            continue;
        }
        let easing = parse_easing(&spec.timing);
        for prop in ANIMATABLE_PROPS.into_iter().chain(["skew-y"]) {
            if !transition_matches_prop(&spec.property, prop) {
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
    /// Returns `true` when at least one CSS transition, `@keyframes` animation, or smooth scroll is active.
    #[must_use]
    pub fn has_active_animations(&self) -> bool {
        self.anim_scheduler.active_count() > 0 || !self.interaction.smooth_scroll_targets.is_empty()
    }

    /// Advances active CSS transitions, animations, and smooth scrolling by `dt_ms` milliseconds.
    ///
    /// Returns `true` when any node changed and a redraw should be scheduled.
    pub fn tick_animations(&mut self, dt_ms: f32) -> bool {
        self.anim_scheduler.set_reduced_motion(self.media_env.prefers_reduced_motion);
        let scroll_changed = self.tick_smooth_scroll(dt_ms);
        let outcome = self.anim_scheduler.tick(dt_ms / 1000.0);
        if outcome.needs_redraw {
            self.anim_overrides.clear();
            for ((id, prop), value) in outcome.resolved_values {
                self.anim_overrides.entry(id).or_default().insert(prop, value);
            }
            self.dirty = true;
            return true;
        }
        scroll_changed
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
