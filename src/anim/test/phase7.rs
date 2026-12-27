//! Phase 7 animation tests: Tailwind v4 presets, `prefers-reduced-motion` stop easing,
//! and frame-rate-independent smooth scrolling.

use super::easing::EasingFunction;
use super::keyframes::{AnimValue, KeyframeStop, KeyframesRule};
use super::presets::{builtin_animation, step_smooth_scroll};
use super::scheduler::AnimationScheduler;
use super::timeline::{ActiveAnimation, AnimationDirection, FillMode, IterationCount};
use crate::ir::NodeId;
use std::collections::BTreeMap;

#[test]
fn builtin_tailwind_animation_presets_sample_expected_values() {
    let mut sched = AnimationScheduler::new();
    let n = NodeId(7);
    assert!(builtin_animation("nonexistent", n).is_none());
    let spin_opt = builtin_animation("animate-spin", n);
    assert!(spin_opt.is_some(), "missing spin preset");
    let Some(spin) = spin_opt else {
        return;
    };
    sched.start_animation(spin);
    let mid = sched.tick(0.5);
    assert_eq!(
        mid.resolved_values.get(&(n, "rotate".to_owned())),
        Some(&AnimValue::AngleDeg(180.0))
    );

    sched.clear_node(n);
    let pulse_opt = builtin_animation("pulse", n);
    assert!(pulse_opt.is_some(), "missing pulse preset");
    let Some(pulse) = pulse_opt else {
        return;
    };
    sched.start_animation(pulse);
    let p_mid = sched.tick(1.0);
    let p_op = p_mid.resolved_values.get(&(n, "opacity".to_owned()));
    assert!(
        matches!(p_op, Some(AnimValue::Number(op)) if (*op - 0.5).abs() < 0.05),
        "expected pulse midpoint ~0.5, got {p_op:?}"
    );

    assert!(builtin_animation("ping", n).is_some());
    assert!(builtin_animation("bounce", n).is_some());
    let bounce = builtin_animation("animate-bounce", n);
    assert_eq!(
        bounce.and_then(|b| b
            .keyframes
            .stops
            .first()
            .and_then(|s| s.values.get("translate-y").copied())),
        Some(AnimValue::Percentage(-25.0))
    );
}

#[test]
fn reduced_motion_uses_default_easing_for_final_snapshot() {
    let n = NodeId(9);
    let mut v0 = BTreeMap::new();
    v0.insert("opacity".to_owned(), AnimValue::Number(0.0));
    let mut v1 = BTreeMap::new();
    v1.insert("opacity".to_owned(), AnimValue::Number(1.0));
    let anim = ActiveAnimation {
        node: n,
        keyframes: KeyframesRule::new(
            "custom",
            vec![
                KeyframeStop::new(0.0, EasingFunction::Linear, v0),
                KeyframeStop::new(1.0, EasingFunction::Linear, v1),
            ],
        ),
        elapsed_secs: 0.0,
        delay_secs: 0.0,
        duration_secs: 1.0,
        easing: EasingFunction::EaseOut,
        iterations: IterationCount::Finite(1),
        direction: AnimationDirection::Normal,
        fill_mode: FillMode::Forwards,
    };
    let mut sched = AnimationScheduler::new().with_reduced_motion(true);
    sched.start_animation(anim);
    let snap = sched.tick(0.016);
    assert_eq!(snap.active_count, 0);
    assert_eq!(snap.resolved_values.get(&(n, "opacity".to_owned())), Some(&AnimValue::Number(1.0)));
}

#[test]
fn smooth_scroll_steps_smoothly_and_snaps_on_reduced_motion() {
    let (snapped, done) = step_smooth_scroll(0.0, 240.0, 0.016, true);
    assert!((snapped - 240.0).abs() < 1e-4 && done);
    let (step1, done1) = step_smooth_scroll(0.0, 240.0, 0.016, false);
    assert!(step1 > 0.0 && step1 < 240.0 && !done1);
    let mut cur = step1;
    let mut settled = false;
    for _ in 0..80 {
        let (next, d) = step_smooth_scroll(cur, 240.0, 0.016, false);
        cur = next;
        if d {
            settled = true;
            break;
        }
    }
    assert!(settled && (cur - 240.0).abs() < 1e-4);
}
