//! Active transition/animation scheduler with `prefers-reduced-motion` and 0% idle redraw.

use std::collections::{BTreeMap, BTreeSet};

use super::keyframes::{AnimValue, RegisteredProperty, StartingStyle, interpolate_value};
pub use super::timeline::{
    ActiveAnimation, ActiveTransition, AnimationDirection, FillMode, IterationCount, TickOutcome,
};
use super::timeline::{directed_progress, evaluate_animation_progress, final_animation_progress};
use crate::ir::NodeId;

/// Coordinates active transitions, `@keyframes` animations, and `@property` metadata.
#[derive(Debug, Clone, Default)]
pub struct AnimationScheduler {
    reduced_motion: bool,
    properties: BTreeMap<String, RegisteredProperty>,
    transitions: Vec<ActiveTransition>,
    animations: Vec<ActiveAnimation>,
}

impl AnimationScheduler {
    /// Creates an idle scheduler with reduced motion disabled.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Configures `prefers-reduced-motion: reduce` at construction time.
    #[must_use]
    pub const fn with_reduced_motion(mut self, reduced: bool) -> Self {
        self.reduced_motion = reduced;
        self
    }

    /// Updates `prefers-reduced-motion: reduce`; active items snap on the next tick.
    pub fn set_reduced_motion(&mut self, reduced: bool) {
        self.reduced_motion = reduced;
    }

    /// Returns whether `prefers-reduced-motion: reduce` is active.
    #[must_use]
    pub const fn is_reduced_motion(&self) -> bool {
        self.reduced_motion
    }

    /// Registers a typed `@property` definition.
    pub fn register_property(&mut self, property: RegisteredProperty) {
        self.properties.insert(property.name.clone(), property);
    }

    /// Looks up a previously registered `@property` definition.
    #[must_use]
    pub fn registered_property(&self, name: &str) -> Option<&RegisteredProperty> {
        self.properties.get(name)
    }

    /// Schedules or replaces a transition on `(transition.node, transition.property)`.
    pub fn start_transition(&mut self, mut transition: ActiveTransition) {
        if let Some(prop) = self.properties.get(&transition.property)
            && !(prop.accepts(transition.from) && prop.accepts(transition.to))
        {
            transition.duration_secs = 0.0;
        }
        self.transitions.retain(|existing| {
            !(existing.node == transition.node && existing.property == transition.property)
        });
        self.transitions.push(transition);
    }

    /// Schedules or replaces an animation on `(animation.node, animation.keyframes.name)`.
    pub fn start_animation(&mut self, animation: ActiveAnimation) {
        self.animations.retain(|existing| {
            !(existing.node == animation.node
                && existing.keyframes.name == animation.keyframes.name)
        });
        self.animations.push(animation);
    }

    /// Starts mount entry transitions from `@starting-style` values toward `targets`.
    ///
    /// Returns the number of transitions queued.
    pub fn mount_starting_style(
        &mut self,
        node: NodeId,
        starting: &StartingStyle,
        targets: &BTreeMap<String, AnimValue>,
    ) -> usize {
        let mut started = 0_usize;
        for (property, &from) in &starting.values {
            let Some(&to) = targets.get(property) else {
                continue;
            };
            self.start_transition(ActiveTransition {
                node,
                property: property.clone(),
                from,
                to,
                elapsed_secs: 0.0,
                delay_secs: starting.delay_secs,
                duration_secs: starting.duration_secs,
                easing: starting.easing,
            });
            started += 1;
        }
        started
    }

    /// Removes all transitions and animations targeting `node`.
    pub fn clear_node(&mut self, node: NodeId) {
        self.transitions.retain(|item| item.node != node);
        self.animations.retain(|item| item.node != node);
    }

    /// Returns total currently scheduled transitions and animations.
    #[must_use]
    pub const fn active_count(&self) -> usize {
        self.transitions.len() + self.animations.len()
    }

    /// Advances active transitions and animations by `dt_secs`.
    ///
    /// When idle, immediately returns [`TickOutcome`] with `needs_redraw == false`.
    /// When `prefers-reduced-motion: reduce` is enabled, snaps all active entries to
    /// their end state and clears the active tables.
    pub fn tick(&mut self, dt_secs: f32) -> TickOutcome {
        if self.transitions.is_empty() && self.animations.is_empty() {
            return TickOutcome::default();
        }

        let dt = if dt_secs.is_finite() {
            dt_secs.max(0.0)
        } else {
            0.0
        };
        let mut dirty = BTreeSet::new();
        let mut resolved = BTreeMap::new();

        if self.reduced_motion {
            for tr in self.transitions.drain(..) {
                dirty.insert(tr.node);
                resolved.insert((tr.node, tr.property), tr.to);
            }
            for anim in self.animations.drain(..) {
                dirty.insert(anim.node);
                let end_progress = final_animation_progress(anim.iterations, anim.direction);
                for (prop, value) in anim.keyframes.sample(end_progress) {
                    resolved.insert((anim.node, prop), value);
                }
            }
            return TickOutcome {
                active_count: 0,
                needs_redraw: true,
                dirty_nodes: dirty.into_iter().collect(),
                resolved_values: resolved,
            };
        }

        self.step_transitions(dt, &mut dirty, &mut resolved);
        self.step_animations(dt, &mut dirty, &mut resolved);

        TickOutcome {
            active_count: self.active_count(),
            needs_redraw: true,
            dirty_nodes: dirty.into_iter().collect(),
            resolved_values: resolved,
        }
    }

    fn step_transitions(
        &mut self,
        dt: f32,
        dirty: &mut BTreeSet<NodeId>,
        resolved: &mut BTreeMap<(NodeId, String), AnimValue>,
    ) {
        let mut remaining = Vec::with_capacity(self.transitions.len());
        for mut tr in self.transitions.drain(..) {
            tr.elapsed_secs += dt;
            dirty.insert(tr.node);

            if tr.elapsed_secs < tr.delay_secs {
                resolved.insert((tr.node, tr.property.clone()), tr.from);
                remaining.push(tr);
                continue;
            }
            let active_time = tr.elapsed_secs - tr.delay_secs;
            if tr.duration_secs <= f32::EPSILON || active_time >= tr.duration_secs {
                resolved.insert((tr.node, tr.property), tr.to);
                continue;
            }
            let progress = (active_time / tr.duration_secs).clamp(0.0, 1.0);
            let eased = tr.easing.sample(progress);
            let value = interpolate_value(tr.from, tr.to, eased).unwrap_or(tr.to);
            resolved.insert((tr.node, tr.property.clone()), value);
            remaining.push(tr);
        }
        self.transitions = remaining;
    }

    fn step_animations(
        &mut self,
        dt: f32,
        dirty: &mut BTreeSet<NodeId>,
        resolved: &mut BTreeMap<(NodeId, String), AnimValue>,
    ) {
        let mut remaining = Vec::with_capacity(self.animations.len());
        for mut anim in self.animations.drain(..) {
            anim.elapsed_secs += dt;
            dirty.insert(anim.node);

            if anim.elapsed_secs < anim.delay_secs {
                if matches!(anim.fill_mode, FillMode::Backwards | FillMode::Both) {
                    let start = directed_progress(0.0, 0, anim.direction);
                    for (prop, value) in anim.keyframes.sample(start) {
                        resolved.insert((anim.node, prop), value);
                    }
                }
                remaining.push(anim);
                continue;
            }

            let active_time = anim.elapsed_secs - anim.delay_secs;
            if let Some((progress, done)) = evaluate_animation_progress(&anim, active_time) {
                for (prop, value) in anim.keyframes.sample(progress) {
                    resolved.insert((anim.node, prop), value);
                }
                if !done {
                    remaining.push(anim);
                }
            }
        }
        self.animations = remaining;
    }
}
