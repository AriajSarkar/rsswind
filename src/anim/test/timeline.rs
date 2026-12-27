//! Extended tests for animation direction, fill mode, easing, pause/retarget, and `Oklch`.

use std::collections::BTreeMap;

use super::*;
use crate::ir::{Color, ColorSpace, NodeId};

fn opacity_kf(name: &str, stop_easing: EasingFunction) -> KeyframesRule {
    let mut s0 = BTreeMap::new();
    s0.insert("opacity".to_owned(), AnimValue::Number(0.0));
    let mut s1 = BTreeMap::new();
    s1.insert("opacity".to_owned(), AnimValue::Number(1.0));
    KeyframesRule::new(
        name,
        vec![KeyframeStop::new(0.0, stop_easing, s0), KeyframeStop::new(1.0, stop_easing, s1)],
    )
}

#[test]
fn steps_jump_none_and_jump_both() {
    assert_eq!(EasingFunction::parse("steps(1, jump-none)"), None);
    let none = EasingFunction::parse("steps(4, jump-none)");
    assert_eq!(none, Some(EasingFunction::Steps(4, StepPosition::JumpNone)));
    if let Some(curve) = none {
        assert!((curve.sample(0.0) - 0.0).abs() <= 1e-6);
        assert!((curve.sample(0.24) - 0.0).abs() <= 1e-6);
        assert!((curve.sample(0.26) - (1.0 / 3.0)).abs() <= 1e-4);
        assert!((curve.sample(0.76) - 1.0).abs() <= 1e-6);
    }
    let both = EasingFunction::parse("steps(4, jump-both)");
    assert_eq!(both, Some(EasingFunction::Steps(4, StepPosition::JumpBoth)));
    if let Some(curve) = both {
        assert!((curve.sample(0.01) - 0.2).abs() <= 1e-4);
        assert!((curve.sample(0.76) - 0.8).abs() <= 1e-4);
    }
}

#[test]
fn animation_directions_iterations_fill_modes_and_pause() {
    let node = NodeId(10);
    let mut sched = AnimationScheduler::new();
    // Reverse + Both during delay holds 1.0; Alternate flips odd cycles; Forwards holds end.
    sched.start_animation(ActiveAnimation {
        node,
        keyframes: opacity_kf("alt", EasingFunction::Linear),
        elapsed_secs: 0.0,
        delay_secs: 0.5,
        duration_secs: 1.0,
        easing: EasingFunction::Linear,
        iterations: IterationCount::Finite(2),
        direction: AnimationDirection::Alternate,
        fill_mode: FillMode::Both,
    });
    let in_delay = sched.tick(0.25);
    assert_eq!(
        in_delay.resolved_values.get(&(node, "opacity".to_owned())),
        Some(&AnimValue::Number(0.0))
    );
    // Pause stops advancing elapsed time and skips redraw.
    assert!(sched.set_animation_paused(node, "alt", true));
    let paused = sched.tick(0.5);
    assert!(!paused.needs_redraw);
    assert_eq!(paused.active_count, 1);
    assert!(sched.set_animation_paused(node, "alt", false));
    // Advance past delay into cycle 0 midpoint (t=0.5 -> 0.5), then cycle 1 midpoint (reverse -> 0.5), then end (0.0).
    let c0 = sched.tick(0.75);
    assert_eq!(
        c0.resolved_values.get(&(node, "opacity".to_owned())),
        Some(&AnimValue::Number(0.5))
    );
    let c1 = sched.tick(1.0);
    assert_eq!(
        c1.resolved_values.get(&(node, "opacity".to_owned())),
        Some(&AnimValue::Number(0.5))
    );
    let done = sched.tick(1.0);
    assert_eq!(done.active_count, 0);
    assert_eq!(
        done.resolved_values.get(&(node, "opacity".to_owned())),
        Some(&AnimValue::Number(0.0))
    );

    // Reverse + Finite(1) + FillMode::None produces no post-end value.
    sched.start_animation(ActiveAnimation {
        node,
        keyframes: opacity_kf("rev", EasingFunction::Linear),
        elapsed_secs: 0.0,
        delay_secs: 0.0,
        duration_secs: 0.0,
        easing: EasingFunction::Linear,
        iterations: IterationCount::Finite(0),
        direction: AnimationDirection::Reverse,
        fill_mode: FillMode::None,
    });
    let zero_none = sched.tick(0.016);
    assert_eq!(zero_none.resolved_values.get(&(node, "opacity".to_owned())), None);
    assert_eq!(zero_none.active_count, 0);

    // Infinite + AlternateReverse starts at 1.0 and keeps running.
    sched.start_animation(ActiveAnimation {
        node,
        keyframes: opacity_kf("inf", EasingFunction::Linear),
        elapsed_secs: 0.0,
        delay_secs: 0.0,
        duration_secs: 1.0,
        easing: EasingFunction::Linear,
        iterations: IterationCount::Infinite,
        direction: AnimationDirection::AlternateReverse,
        fill_mode: FillMode::None,
    });
    let r = sched.tick(0.25);
    assert_eq!(r.active_count, 1);
    assert_eq!(
        r.resolved_values.get(&(node, "opacity".to_owned())),
        Some(&AnimValue::Number(0.75))
    );
    assert!(sched.cancel_animation(node, "inf"));
    assert_eq!(sched.active_count(), 0);
}

#[test]
fn keyframes_avoid_double_easing_and_support_sparse_stops() {
    // Stop easing is Linear so animation-level EaseIn applies ONCE per interval, not squared!
    let kf = opacity_kf("ease", EasingFunction::Linear);
    let mut sched = AnimationScheduler::new();
    let node = NodeId(3);
    sched.start_animation(ActiveAnimation {
        node,
        keyframes: kf,
        elapsed_secs: 0.0,
        delay_secs: 0.0,
        duration_secs: 1.0,
        easing: EasingFunction::EaseIn,
        iterations: IterationCount::Finite(1),
        direction: AnimationDirection::Normal,
        fill_mode: FillMode::Forwards,
    });
    let tick = sched.tick(0.5);
    let expected = EasingFunction::EaseIn.sample(0.5);
    let val = tick.resolved_values.get(&(node, "opacity".to_owned()));
    assert!(
        matches!(val, Some(AnimValue::Number(actual)) if (actual - expected).abs() < 1e-4),
        "expected Number({expected}), got {val:?}"
    );

    // Sparse stops: property present only at 0.0 and 1.0 while midpoint sets width only.
    let mut s0 = BTreeMap::new();
    s0.insert("opacity".to_owned(), AnimValue::Number(0.0));
    let mut sm = BTreeMap::new();
    sm.insert("width".to_owned(), AnimValue::Length(50.0));
    let mut s1 = BTreeMap::new();
    s1.insert("opacity".to_owned(), AnimValue::Number(1.0));
    let sparse = KeyframesRule::new(
        "sparse",
        vec![
            KeyframeStop::new(0.0, EasingFunction::Linear, s0),
            KeyframeStop::new(0.5, EasingFunction::Linear, sm),
            KeyframeStop::new(1.0, EasingFunction::Linear, s1),
        ],
    );
    assert_eq!(sparse.sample_property("opacity", 0.5), Some(AnimValue::Number(0.5)));
    assert_eq!(sparse.sample_property("width", 0.2), Some(AnimValue::Length(50.0)));
}

#[test]
fn transition_retarget_negative_delay_property_mismatch_and_oklch_achromatic() {
    let node = NodeId(9);
    let mut sched = AnimationScheduler::new();
    sched.register_property(RegisteredProperty::new(
        "--w",
        PropertySyntax::Length,
        false,
        AnimValue::Length(0.0),
    ));
    // Mismatched @property syntax snaps duration to 0.
    sched.start_transition(ActiveTransition {
        node,
        property: "--w".to_owned(),
        from: AnimValue::Number(1.0),
        to: AnimValue::Number(2.0),
        elapsed_secs: 0.0,
        delay_secs: 0.0,
        duration_secs: 5.0,
        easing: EasingFunction::Linear,
    });
    let snap = sched.tick(0.016);
    assert_eq!(snap.active_count, 0);
    assert_eq!(snap.resolved_values.get(&(node, "--w".to_owned())), Some(&AnimValue::Number(2.0)));

    // Negative delay jumps immediately into transition; retarget continues from live value.
    sched.start_transition(ActiveTransition {
        node,
        property: "x".to_owned(),
        from: AnimValue::Length(0.0),
        to: AnimValue::Length(100.0),
        elapsed_secs: 0.0,
        delay_secs: -0.5,
        duration_secs: 1.0,
        easing: EasingFunction::Linear,
    });
    let t1 = sched.tick(0.0);
    assert_eq!(t1.resolved_values.get(&(node, "x".to_owned())), Some(&AnimValue::Length(50.0)));
    assert_eq!(sched.current_value(node, "x"), Some(AnimValue::Length(50.0)));
    sched.retarget_transition(ActiveTransition {
        node,
        property: "x".to_owned(),
        from: AnimValue::Length(0.0),
        to: AnimValue::Length(0.0),
        elapsed_secs: 0.0,
        delay_secs: 0.0,
        duration_secs: 1.0,
        easing: EasingFunction::Linear,
    });
    let t2 = sched.tick(0.5);
    assert_eq!(t2.resolved_values.get(&(node, "x".to_owned())), Some(&AnimValue::Length(25.0)));

    // Negative @starting-style delay preserved; clear_node drops active items.
    let mut init = BTreeMap::new();
    init.insert("a".to_owned(), AnimValue::Number(0.0));
    assert_eq!(StartingStyle::new(init, 1.0, -0.25, EasingFunction::Linear).delay_secs, -0.25);
    sched.clear_node(node);
    assert_eq!(sched.active_count(), 0);

    // Oklch gray -> red stays finite with no NaN / spurious rainbow hue.
    let gray = Color::from_srgb(0.5, 0.5, 0.5, 1.0);
    let red = Color::from_srgb(1.0, 0.0, 0.0, 1.0);
    let mid = interpolate_color(gray, red, 0.5, ColorSpace::Oklch);
    assert!(mid.r.is_finite() && mid.g.is_finite() && mid.b.is_finite());
    assert!(mid.r > mid.g && mid.r > mid.b);
}
