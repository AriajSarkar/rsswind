//! `@keyframes` stop lookup, `@property` registration, and `@starting-style` data.

use std::collections::BTreeMap;

use super::easing::EasingFunction;
pub use super::interpolate::{AnimValue, PropertySyntax, interpolate_color, interpolate_value};

/// Registered `@property` custom property definition.
#[derive(Debug, Clone, PartialEq)]
pub struct RegisteredProperty {
    /// Custom property name (e.g. `--accent`).
    pub name: String,
    /// Declared value syntax for typed interpolation.
    pub syntax: PropertySyntax,
    /// Whether the property inherits down the tree.
    pub inherits: bool,
    /// Initial value used when unset or invalid.
    pub initial: AnimValue,
}

impl RegisteredProperty {
    /// Creates a new registered `@property` descriptor.
    #[must_use]
    pub fn new(
        name: impl Into<String>,
        syntax: PropertySyntax,
        inherits: bool,
        initial: AnimValue,
    ) -> Self {
        Self {
            name: name.into(),
            syntax,
            inherits,
            initial,
        }
    }

    /// Returns `true` when `value` matches this property's declared syntax.
    #[must_use]
    pub fn accepts(&self, value: AnimValue) -> bool {
        value.syntax() == self.syntax
    }
}

/// Single stop inside a `@keyframes` rule (`offset` clamped to `0.0..=1.0`).
#[derive(Debug, Clone, PartialEq)]
pub struct KeyframeStop {
    /// Normalized stop offset (`0.0` for `from`/`0%`, `1.0` for `to`/`100%`).
    pub offset: f32,
    /// Easing applied from this stop toward the next stop.
    pub easing: EasingFunction,
    /// Property declarations active at this stop.
    pub values: BTreeMap<String, AnimValue>,
}

impl KeyframeStop {
    /// Creates a keyframe stop with normalized `offset`.
    #[must_use]
    pub const fn new(
        offset: f32,
        easing: EasingFunction,
        values: BTreeMap<String, AnimValue>,
    ) -> Self {
        Self {
            offset: offset.clamp(0.0, 1.0),
            easing,
            values,
        }
    }
}

/// Named `@keyframes` rule supporting sparse per-property interpolation.
#[derive(Debug, Clone, PartialEq)]
pub struct KeyframesRule {
    /// Rule name referenced by `animation-name`.
    pub name: String,
    /// Stops sorted in ascending `offset` order.
    pub stops: Vec<KeyframeStop>,
}

impl KeyframesRule {
    /// Builds a sorted [`KeyframesRule`] with offsets clamped to `0.0..=1.0`.
    #[must_use]
    pub fn new(name: impl Into<String>, mut stops: Vec<KeyframeStop>) -> Self {
        for stop in &mut stops {
            stop.offset = stop.offset.clamp(0.0, 1.0);
        }
        stops.sort_by(|a, b| a.offset.total_cmp(&b.offset));
        Self {
            name: name.into(),
            stops,
        }
    }

    /// Samples every property declared in the rule at normalized progress `t` in `0.0..=1.0`.
    #[must_use]
    pub fn sample(&self, t: f32) -> BTreeMap<String, AnimValue> {
        self.sample_with_default_easing(t, EasingFunction::Linear)
    }

    /// Samples every property using `default_easing` per keyframe segment when a stop has
    /// `EasingFunction::Linear` (avoids double-easing across the whole iteration).
    #[must_use]
    pub fn sample_with_default_easing(
        &self,
        t: f32,
        default_easing: EasingFunction,
    ) -> BTreeMap<String, AnimValue> {
        let progress = if t.is_finite() {
            t.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let mut names = Vec::new();
        for stop in &self.stops {
            for key in stop.values.keys() {
                if !names.contains(key) {
                    names.push(key.clone());
                }
            }
        }

        let mut out = BTreeMap::new();
        for prop in names {
            if let Some(value) = self.sample_property_with_easing(&prop, progress, default_easing) {
                out.insert(prop, value);
            }
        }
        out
    }

    /// Samples a single property at normalized progress `t` in `0.0..=1.0`.
    #[must_use]
    pub fn sample_property(&self, property: &str, t: f32) -> Option<AnimValue> {
        self.sample_property_with_easing(property, t, EasingFunction::Linear)
    }

    /// Samples a single property using `default_easing` when `from_stop.easing` is `Linear`.
    #[must_use]
    pub fn sample_property_with_easing(
        &self,
        property: &str,
        t: f32,
        default_easing: EasingFunction,
    ) -> Option<AnimValue> {
        let progress = if t.is_finite() {
            t.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let mut prev: Option<(&KeyframeStop, AnimValue)> = None;
        let mut next: Option<(&KeyframeStop, AnimValue)> = None;

        for stop in &self.stops {
            let Some(&value) = stop.values.get(property) else {
                continue;
            };
            if stop.offset <= progress {
                prev = Some((stop, value));
            } else {
                next = Some((stop, value));
                break;
            }
        }

        match (prev, next) {
            (Some((_, from)), None) => Some(from),
            (None, Some((_, to))) => Some(to),
            (Some((from_stop, from)), Some((to_stop, to))) => {
                let span = to_stop.offset - from_stop.offset;
                if span <= f32::EPSILON {
                    return Some(to);
                }
                let local_t = ((progress - from_stop.offset) / span).clamp(0.0, 1.0);
                let curve = if from_stop.easing == EasingFunction::Linear {
                    default_easing
                } else {
                    from_stop.easing
                };
                let eased = curve.sample(local_t);
                Some(interpolate_value(from, to, eased).unwrap_or(from))
            }
            (None, None) => None,
        }
    }
}

/// Mount-time `@starting-style` initial values and transition parameters.
#[derive(Debug, Clone, PartialEq)]
pub struct StartingStyle {
    /// Initial property values applied on the first frame before transitioning to target values.
    pub values: BTreeMap<String, AnimValue>,
    /// Transition duration in seconds.
    pub duration_secs: f32,
    /// Transition delay in seconds.
    pub delay_secs: f32,
    /// Easing curve used for the entry transition.
    pub easing: EasingFunction,
}

impl StartingStyle {
    /// Creates a `@starting-style` entry descriptor (negative `delay_secs` starts mid-transition).
    #[must_use]
    pub const fn new(
        values: BTreeMap<String, AnimValue>,
        duration_secs: f32,
        delay_secs: f32,
        easing: EasingFunction,
    ) -> Self {
        Self {
            values,
            duration_secs: duration_secs.max(0.0),
            delay_secs,
            easing,
        }
    }
}
