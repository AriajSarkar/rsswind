//! Timeline types and playback-progress math for active CSS transitions and animations.

use std::collections::BTreeMap;

use super::easing::EasingFunction;
use super::keyframes::{AnimValue, KeyframesRule};
use crate::ir::NodeId;

/// Repeat count for a CSS `@keyframes` animation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IterationCount {
    /// Plays a fixed number of iterations.
    Finite(u32),
    /// Loops indefinitely until removed or snapped by reduced motion.
    Infinite,
}

impl Default for IterationCount {
    fn default() -> Self {
        Self::Finite(1)
    }
}

/// Playback direction across iterations of a CSS animation.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum AnimationDirection {
    #[default]
    Normal,
    Reverse,
    Alternate,
    AlternateReverse,
}

/// Value retention policy outside the active playback interval.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum FillMode {
    #[default]
    None,
    Forwards,
    Backwards,
    Both,
}

/// Active CSS property transition targeting one node and property.
#[derive(Debug, Clone, PartialEq)]
pub struct ActiveTransition {
    pub node: NodeId,
    pub property: String,
    pub from: AnimValue,
    pub to: AnimValue,
    pub elapsed_secs: f32,
    pub delay_secs: f32,
    pub duration_secs: f32,
    pub easing: EasingFunction,
}

/// Active CSS `@keyframes` animation targeting one node.
#[derive(Debug, Clone, PartialEq)]
pub struct ActiveAnimation {
    pub node: NodeId,
    pub keyframes: KeyframesRule,
    pub elapsed_secs: f32,
    pub delay_secs: f32,
    pub duration_secs: f32,
    pub easing: EasingFunction,
    pub iterations: IterationCount,
    pub direction: AnimationDirection,
    pub fill_mode: FillMode,
}

/// Result returned by [`super::AnimationScheduler::tick`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TickOutcome {
    /// Number of transitions and animations still active after this tick.
    pub active_count: usize,
    /// `false` when idle so the event loop performs zero unnecessary redraws.
    pub needs_redraw: bool,
    /// Deduplicated sorted node IDs touched during this tick.
    pub dirty_nodes: Vec<NodeId>,
    /// Sampled property values keyed by `(node, property)`.
    pub resolved_values: BTreeMap<(NodeId, String), AnimValue>,
}

pub(crate) fn evaluate_animation_progress(
    anim: &ActiveAnimation,
    active_time: f32,
) -> Option<(f32, bool)> {
    let finite_count = match anim.iterations {
        IterationCount::Finite(count) => Some(count),
        IterationCount::Infinite => None,
    };
    if finite_count == Some(0) || anim.duration_secs <= f32::EPSILON {
        return if matches!(anim.fill_mode, FillMode::Forwards | FillMode::Both) {
            Some((final_animation_progress(anim.iterations, anim.direction), true))
        } else {
            None
        };
    }

    let total_cycles = f64::from(active_time) / f64::from(anim.duration_secs);
    if let Some(count) = finite_count
        && total_cycles >= f64::from(count)
    {
        return if matches!(anim.fill_mode, FillMode::Forwards | FillMode::Both) {
            Some((final_animation_progress(anim.iterations, anim.direction), true))
        } else {
            None
        };
    }

    let cycle_floor = total_cycles.floor();
    let local = total_cycles - cycle_floor;
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "non-negative cycle index parity"
    )]
    let cycle_index = cycle_floor as u64;
    // Return raw directed progress; `KeyframesRule::sample_with_default_easing` applies
    // `anim.easing` per keyframe interval so stops are never double-eased.
    #[expect(clippy::cast_possible_truncation, reason = "fractional cycle is in 0.0..1.0")]
    Some((directed_progress(local as f32, cycle_index, anim.direction), false))
}

pub(crate) fn directed_progress(raw: f32, cycle_index: u64, direction: AnimationDirection) -> f32 {
    let reversed = match direction {
        AnimationDirection::Normal => false,
        AnimationDirection::Reverse => true,
        AnimationDirection::Alternate => !cycle_index.is_multiple_of(2),
        AnimationDirection::AlternateReverse => cycle_index.is_multiple_of(2),
    };
    if reversed {
        1.0 - raw
    } else {
        raw
    }
}

pub(crate) fn final_animation_progress(
    iterations: IterationCount,
    direction: AnimationDirection,
) -> f32 {
    match iterations {
        IterationCount::Infinite => 1.0,
        IterationCount::Finite(0) => directed_progress(0.0, 0, direction),
        IterationCount::Finite(count) => directed_progress(1.0, u64::from(count - 1), direction),
    }
}
