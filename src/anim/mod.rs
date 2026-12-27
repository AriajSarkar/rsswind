//! CSS animation, transition, `@keyframes`, `@property`, `@starting-style`, and reduced-motion engine.

pub mod easing;
pub mod interpolate;
pub mod keyframes;
pub mod presets;
pub mod scheduler;
#[cfg(test)]
#[path = "test/core.rs"]
mod tests;
#[cfg(test)]
#[path = "test/phase7.rs"]
mod tests_phase7;
#[cfg(test)]
#[path = "test/timeline.rs"]
mod tests_timeline;
pub mod timeline;

pub use self::easing::{EasingFunction, StepPosition, lerp_f32};
pub use self::interpolate::{
    AnimValue, PropertySyntax, interpolate_color, interpolate_color_with_arc, interpolate_value,
};
pub use self::keyframes::{KeyframeStop, KeyframesRule, RegisteredProperty, StartingStyle};
pub use self::presets::{
    animate_bounce, animate_ping, animate_pulse, animate_spin, builtin_animation,
    step_smooth_scroll,
};
pub use self::scheduler::AnimationScheduler;
pub use self::timeline::{
    ActiveAnimation, ActiveTransition, AnimationDirection, FillMode, IterationCount, TickOutcome,
};
