//! Unit tests for easing curves, `@keyframes`, `@property`, `@starting-style`, and scheduler.

use std::collections::BTreeMap;

use super::*;
use crate::ir::{Color, ColorSpace, NodeId};

#[test]
fn cubic_bezier_endpoints_and_monotonicity() {
    let curves = [
        EasingFunction::Linear,
        EasingFunction::Ease,
        EasingFunction::EaseIn,
        EasingFunction::EaseOut,
        EasingFunction::EaseInOut,
        EasingFunction::CubicBezier(0.2, 0.0, 0.0, 1.0),
        EasingFunction::CubicBezier(0.8, 0.0, 0.2, 1.0),
        EasingFunction::CubicBezier(0.0, 0.0, 0.0, 1.0),
    ];

    for curve in curves {
        assert!((curve.sample(0.0) - 0.0).abs() <= 1e-6);
        assert!((curve.sample(1.0) - 1.0).abs() <= 1e-6);
        let mut prev = curve.sample(0.0);
        for step in 1..=100 {
            let t = f32::from(u8::try_from(step).unwrap_or(100)) / 100.0;
            let value = curve.sample(t);
            assert!(value + 1e-5 >= prev, "curve {curve:?} decreased at t={t}: {prev} -> {value}");
            prev = value;
        }
    }

    assert_eq!(
        EasingFunction::parse("cubic-bezier(0.25, 0.1, 0.25, 1.0)"),
        Some(EasingFunction::CubicBezier(0.25, 0.1, 0.25, 1.0))
    );
}

#[test]
fn steps_start_and_end_positions() {
    let end = EasingFunction::Steps(4, StepPosition::End);
    assert!((end.sample(0.0) - 0.0).abs() <= 1e-6);
    assert!((end.sample(0.24) - 0.0).abs() <= 1e-6);
    assert!((end.sample(0.25) - 0.25).abs() <= 1e-6);
    assert!((end.sample(0.99) - 0.75).abs() <= 1e-6);
    assert!((end.sample(1.0) - 1.0).abs() <= 1e-6);

    let start = EasingFunction::Steps(4, StepPosition::Start);
    assert!((start.sample(0.0) - 0.0).abs() <= 1e-6);
    assert!((start.sample(0.01) - 0.25).abs() <= 1e-6);
    assert!((start.sample(0.51) - 0.75).abs() <= 1e-6);
    assert!((start.sample(1.0) - 1.0).abs() <= 1e-6);

    assert_eq!(
        EasingFunction::parse("steps(4, start)"),
        Some(EasingFunction::Steps(4, StepPosition::Start))
    );
}

#[test]
fn keyframes_midpoint_interpolation() {
    let mut from = BTreeMap::new();
    from.insert("opacity".to_owned(), AnimValue::Number(0.0));
    from.insert("width".to_owned(), AnimValue::Length(100.0));

    let mut to = BTreeMap::new();
    to.insert("opacity".to_owned(), AnimValue::Number(1.0));
    to.insert("width".to_owned(), AnimValue::Length(300.0));

    let rule = KeyframesRule::new(
        "expand",
        vec![
            KeyframeStop::new(1.0, EasingFunction::Linear, to),
            KeyframeStop::new(0.0, EasingFunction::Linear, from),
        ],
    );

    let mid = rule.sample(0.5);
    assert_eq!(mid.get("opacity"), Some(&AnimValue::Number(0.5)));
    assert_eq!(mid.get("width"), Some(&AnimValue::Length(200.0)));
}

#[test]
fn property_color_and_length_interpolation() {
    let red = Color::from_srgb(1.0, 0.0, 0.0, 1.0);
    let blue = Color::from_srgb(0.0, 0.0, 1.0, 1.0);
    let prop = RegisteredProperty::new(
        "--accent",
        PropertySyntax::Color,
        false,
        AnimValue::Color {
            value: red,
            space: ColorSpace::Oklab,
        },
    );
    assert!(prop.accepts(AnimValue::Color {
        value: blue,
        space: ColorSpace::Srgb,
    }));
    assert!(!prop.accepts(AnimValue::Length(12.0)));

    let oklab_mid = interpolate_color(red, blue, 0.5, ColorSpace::Oklab);
    let srgb_mid = interpolate_color(red, blue, 0.5, ColorSpace::Srgb);
    assert!(oklab_mid.r > 0.0 && oklab_mid.b > 0.0);
    assert_ne!(oklab_mid.to_rgba8_straight(), srgb_mid.to_rgba8_straight());

    let length_mid = interpolate_value(AnimValue::Length(10.0), AnimValue::Length(50.0), 0.25);
    assert_eq!(length_mid, Some(AnimValue::Length(20.0)));
    assert_eq!(interpolate_value(AnimValue::Length(10.0), AnimValue::Number(1.0), 0.5), None);
}

#[test]
fn starting_style_entry_transition_and_idle_redraw() {
    let mut scheduler = AnimationScheduler::new();
    let idle = scheduler.tick(0.016);
    assert_eq!(idle.active_count, 0);
    assert!(!idle.needs_redraw);
    assert_eq!(idle.dirty_nodes, [NodeId(0); 0]);

    let mut initial = BTreeMap::new();
    initial.insert("opacity".to_owned(), AnimValue::Number(0.0));
    let mut target = BTreeMap::new();
    target.insert("opacity".to_owned(), AnimValue::Number(1.0));
    let starting = StartingStyle::new(initial, 1.0, 0.0, EasingFunction::Linear);

    let node = NodeId(42);
    assert_eq!(scheduler.mount_starting_style(node, &starting, &target), 1);

    let half = scheduler.tick(0.5);
    assert!(half.needs_redraw);
    assert_eq!(half.active_count, 1);
    assert_eq!(half.dirty_nodes, vec![node]);
    assert_eq!(
        half.resolved_values.get(&(node, "opacity".to_owned())),
        Some(&AnimValue::Number(0.5))
    );

    let done = scheduler.tick(0.5);
    assert!(done.needs_redraw);
    assert_eq!(done.active_count, 0);
    assert_eq!(
        done.resolved_values.get(&(node, "opacity".to_owned())),
        Some(&AnimValue::Number(1.0))
    );

    let after = scheduler.tick(0.016);
    assert!(!after.needs_redraw);
    assert_eq!(after.active_count, 0);
}

#[test]
fn prefers_reduced_motion_snaps_to_end_state() {
    let mut scheduler = AnimationScheduler::new().with_reduced_motion(true);
    let node = NodeId(7);
    scheduler.start_transition(ActiveTransition {
        node,
        property: "translate-x".to_owned(),
        from: AnimValue::Length(0.0),
        to: AnimValue::Length(120.0),
        elapsed_secs: 0.0,
        delay_secs: 0.5,
        duration_secs: 2.0,
        easing: EasingFunction::EaseInOut,
    });

    let outcome = scheduler.tick(0.016);
    assert!(outcome.needs_redraw);
    assert_eq!(outcome.active_count, 0);
    assert_eq!(outcome.dirty_nodes, vec![node]);
    assert_eq!(
        outcome.resolved_values.get(&(node, "translate-x".to_owned())),
        Some(&AnimValue::Length(120.0))
    );

    let idle = scheduler.tick(0.016);
    assert!(!idle.needs_redraw);
}
