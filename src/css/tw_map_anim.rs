//! CSS `animation*` and `transition-*` longhand/shorthand declaration parsers.

use crate::ir::{
    AnimDirection, AnimFillMode, AnimPlayState, AnimationSpec, ComputedStyle, TransitionSpec,
};

use super::effects_parse::split_top_level_ws;
use super::units::parse_time_ms;

/// Applies `animation` or `animation-*` longhand declarations onto `style.animations`.
pub(super) fn apply_animation_decl(
    style: &mut ComputedStyle,
    prop: &str,
    val: &str,
) -> Result<bool, &'static str> {
    match prop {
        "animation" => style.animations = parse_animations(val)?,
        "animation-name" => {
            if val.eq_ignore_ascii_case("none") {
                style.animations.clear();
            } else {
                let names: Vec<&str> =
                    val.split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
                style.animations = names
                    .into_iter()
                    .map(|n| AnimationSpec {
                        name: n.to_owned(),
                        ..AnimationSpec::default()
                    })
                    .collect();
            }
        }
        "animation-duration" => apply_anim_list(style, val, |a, tok| {
            a.duration_ms = parse_time_ms(tok).ok_or("invalid animation-duration")?;
            Ok(())
        })?,
        "animation-delay" => apply_anim_list(style, val, |a, tok| {
            a.delay_ms = parse_time_ms(tok).ok_or("invalid animation-delay")?;
            Ok(())
        })?,
        "animation-timing-function" => apply_anim_list(style, val, |a, tok| {
            tok.clone_into(&mut a.timing);
            Ok(())
        })?,
        "animation-iteration-count" => apply_anim_list(style, val, |a, tok| {
            a.iteration_count = parse_iteration_count(tok)?;
            Ok(())
        })?,
        "animation-direction" => apply_anim_list(style, val, |a, tok| {
            a.direction = parse_anim_direction(tok).ok_or("invalid animation-direction")?;
            Ok(())
        })?,
        "animation-fill-mode" => apply_anim_list(style, val, |a, tok| {
            a.fill_mode = parse_anim_fill_mode(tok).ok_or("invalid animation-fill-mode")?;
            Ok(())
        })?,
        "animation-play-state" => apply_anim_list(style, val, |a, tok| {
            a.play_state = parse_anim_play_state(tok).ok_or("invalid animation-play-state")?;
            Ok(())
        })?,
        _ => return Ok(false),
    }
    Ok(true)
}

/// Applies `transition-property`, `transition-timing-function`, `transition-delay`.
pub(super) fn apply_transition_longhand(
    style: &mut ComputedStyle,
    prop: &str,
    val: &str,
) -> Result<bool, &'static str> {
    match prop {
        "transition-property" => {
            if val.eq_ignore_ascii_case("none") {
                style.transitions.clear();
            } else {
                let props: Vec<&str> =
                    val.split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
                if style.transitions.is_empty() {
                    style.transitions = props
                        .into_iter()
                        .map(|p| TransitionSpec {
                            property: p.to_owned(),
                            duration_ms: 0.0,
                            delay_ms: 0.0,
                            timing: "ease".to_owned(),
                        })
                        .collect();
                } else {
                    for (i, tr) in style.transitions.iter_mut().enumerate() {
                        if let Some(p) = props.get(i).or_else(|| props.last()) {
                            (*p).clone_into(&mut tr.property);
                        }
                    }
                }
            }
        }
        "transition-timing-function" => {
            let items: Vec<&str> =
                val.split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
            ensure_transition_slot(&mut style.transitions);
            for (i, tr) in style.transitions.iter_mut().enumerate() {
                if let Some(t) = items.get(i).or_else(|| items.last()) {
                    (*t).clone_into(&mut tr.timing);
                }
            }
        }
        "transition-delay" => {
            let items: Vec<&str> =
                val.split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
            ensure_transition_slot(&mut style.transitions);
            for (i, tr) in style.transitions.iter_mut().enumerate() {
                if let Some(raw) = items.get(i).or_else(|| items.last()) {
                    tr.delay_ms = parse_time_ms(raw).ok_or("invalid transition-delay")?;
                }
            }
        }
        _ => return Ok(false),
    }
    Ok(true)
}

fn ensure_transition_slot(transitions: &mut Vec<TransitionSpec>) {
    if transitions.is_empty() {
        transitions.push(TransitionSpec {
            property: "all".to_owned(),
            duration_ms: 0.0,
            delay_ms: 0.0,
            timing: "ease".to_owned(),
        });
    }
}

fn apply_anim_list(
    style: &mut ComputedStyle,
    val: &str,
    mut f: impl FnMut(&mut AnimationSpec, &str) -> Result<(), &'static str>,
) -> Result<(), &'static str> {
    let items: Vec<&str> = val.split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
    if items.is_empty() {
        return Err("empty animation property");
    }
    if style.animations.is_empty() {
        style.animations.push(AnimationSpec::default());
    }
    for (i, anim) in style.animations.iter_mut().enumerate() {
        if let Some(tok) = items.get(i).or_else(|| items.last()) {
            f(anim, tok)?;
        }
    }
    Ok(())
}

fn parse_animations(val: &str) -> Result<Vec<AnimationSpec>, &'static str> {
    if val.eq_ignore_ascii_case("none") {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for item in super::color_parse::split_top_level_commas(val) {
        let mut spec = AnimationSpec::default();
        let mut times_seen = 0_u8;
        for tok in split_top_level_ws(&item) {
            if let Some(ms) = parse_time_ms(tok) {
                if times_seen == 0 {
                    spec.duration_ms = ms;
                } else {
                    spec.delay_ms = ms;
                }
                times_seen += 1;
            } else if let Some(d) = parse_anim_direction(tok) {
                spec.direction = d;
            } else if let Some(f) = parse_anim_fill_mode(tok) {
                spec.fill_mode = f;
            } else if let Some(p) = parse_anim_play_state(tok) {
                spec.play_state = p;
            } else if tok.eq_ignore_ascii_case("infinite") {
                spec.iteration_count = None;
            } else if let Ok(n) = tok.parse::<u32>() {
                spec.iteration_count = Some(n);
            } else if is_timing_fn(tok) {
                tok.clone_into(&mut spec.timing);
            } else if spec.name.is_empty() {
                tok.clone_into(&mut spec.name);
            } else {
                return Err("invalid animation shorthand token");
            }
        }
        if !spec.name.is_empty() {
            out.push(spec);
        }
    }
    Ok(out)
}

fn is_timing_fn(tok: &str) -> bool {
    let lower = tok.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "linear" | "ease" | "ease-in" | "ease-out" | "ease-in-out" | "step-start" | "step-end"
    ) || lower.starts_with("cubic-bezier(")
        || lower.starts_with("steps(")
}

fn parse_iteration_count(tok: &str) -> Result<Option<u32>, &'static str> {
    if tok.eq_ignore_ascii_case("infinite") {
        return Ok(None);
    }
    tok.parse::<u32>().map(Some).map_err(|_| "invalid animation-iteration-count")
}

fn parse_anim_direction(tok: &str) -> Option<AnimDirection> {
    match tok.to_ascii_lowercase().as_str() {
        "normal" => Some(AnimDirection::Normal),
        "reverse" => Some(AnimDirection::Reverse),
        "alternate" => Some(AnimDirection::Alternate),
        "alternate-reverse" => Some(AnimDirection::AlternateReverse),
        _ => None,
    }
}

fn parse_anim_fill_mode(tok: &str) -> Option<AnimFillMode> {
    match tok.to_ascii_lowercase().as_str() {
        "none" => Some(AnimFillMode::None),
        "forwards" => Some(AnimFillMode::Forwards),
        "backwards" => Some(AnimFillMode::Backwards),
        "both" => Some(AnimFillMode::Both),
        _ => None,
    }
}

fn parse_anim_play_state(tok: &str) -> Option<AnimPlayState> {
    match tok.to_ascii_lowercase().as_str() {
        "running" => Some(AnimPlayState::Running),
        "paused" => Some(AnimPlayState::Paused),
        _ => None,
    }
}
