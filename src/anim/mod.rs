//! CSS animation, transition, `@keyframes`, `@property`, `@starting-style`, and reduced-motion engine.

pub mod easing;
pub mod interpolate;
pub mod keyframes;
pub mod scheduler;
#[cfg(test)]
mod tests;
pub mod timeline;

pub use self::easing::{EasingFunction, StepPosition, lerp_f32};
pub use self::interpolate::{AnimValue, PropertySyntax, interpolate_color, interpolate_value};
pub use self::keyframes::{KeyframeStop, KeyframesRule, RegisteredProperty, StartingStyle};
pub use self::scheduler::AnimationScheduler;
pub use self::timeline::{
    ActiveAnimation, ActiveTransition, AnimationDirection, FillMode, IterationCount, TickOutcome,
};
