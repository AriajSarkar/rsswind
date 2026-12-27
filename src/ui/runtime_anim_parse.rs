//! Easing, keyframe offset, and CSS declaration (including `transform`) parsers for animations.

use std::collections::BTreeMap;

use crate::anim::{AnimValue, EasingFunction};
use crate::css::{UnitContext, parse_color, parse_transform};
use crate::ir::{Color, ComputedStyle};

pub(super) const ANIMATABLE_PROPS: [&str; 13] = [
    "opacity",
    "background-color",
    "color",
    "width",
    "height",
    "translate-x",
    "translate-y",
    "translate-x-pct",
    "translate-y-pct",
    "scale-x",
    "scale-y",
    "rotate",
    "skew-x",
];

pub(super) const TRANSFORM_PROPS: [&str; 9] = [
    "translate-x",
    "translate-y",
    "translate-x-pct",
    "translate-y-pct",
    "scale-x",
    "scale-y",
    "rotate",
    "skew-x",
    "skew-y",
];

pub(super) fn apply_anim_value(style: &mut ComputedStyle, prop: &str, value: AnimValue) {
    match (prop, value) {
        ("opacity", AnimValue::Number(n)) => style.opacity = n.clamp(0.0, 1.0),
        (
            "background-color",
            AnimValue::Color {
                value,
                ..
            },
        ) => style.background = value,
        (
            "color",
            AnimValue::Color {
                value,
                ..
            },
        ) => style.text.color = value,
        ("width", AnimValue::Length(px)) => style.width = Some(px.max(0.0)),
        ("height", AnimValue::Length(px)) => style.height = Some(px.max(0.0)),
        ("translate-x", AnimValue::Length(px)) => style.transform.translate_x = px,
        ("translate-x", AnimValue::Percentage(p)) => style.transform.translate_x_pct = p / 100.0,
        ("translate-y", AnimValue::Length(px)) => style.transform.translate_y = px,
        ("translate-y", AnimValue::Percentage(p)) => style.transform.translate_y_pct = p / 100.0,
        ("translate-x-pct", AnimValue::Number(p)) => style.transform.translate_x_pct = p,
        ("translate-y-pct", AnimValue::Number(p)) => style.transform.translate_y_pct = p,
        ("scale", AnimValue::Number(n)) => {
            style.transform.scale_x = n;
            style.transform.scale_y = n;
        }
        ("scale-x", AnimValue::Number(n)) => style.transform.scale_x = n,
        ("scale-y", AnimValue::Number(n)) => style.transform.scale_y = n,
        ("rotate", AnimValue::AngleDeg(deg)) => style.transform.rotate_deg = deg,
        ("skew-x", AnimValue::AngleDeg(deg)) => style.transform.skew_x_deg = deg,
        ("skew-y", AnimValue::AngleDeg(deg)) => style.transform.skew_y_deg = deg,
        _ => {}
    }
}

pub(super) fn sample_style_prop(style: &ComputedStyle, prop: &str) -> Option<AnimValue> {
    match prop {
        "opacity" => Some(AnimValue::Number(style.opacity)),
        "background-color" => Some(AnimValue::Color {
            value: style.background,
            space: crate::ir::ColorSpace::LinearSrgb,
        }),
        "color" => Some(AnimValue::Color {
            value: style.text.color,
            space: crate::ir::ColorSpace::LinearSrgb,
        }),
        "width" => style.width.map(AnimValue::Length),
        "height" => style.height.map(AnimValue::Length),
        "translate-x" => Some(AnimValue::Length(style.transform.translate_x)),
        "translate-y" => Some(AnimValue::Length(style.transform.translate_y)),
        "translate-x-pct" => Some(AnimValue::Number(style.transform.translate_x_pct)),
        "translate-y-pct" => Some(AnimValue::Number(style.transform.translate_y_pct)),
        "scale-x" => Some(AnimValue::Number(style.transform.scale_x)),
        "scale-y" => Some(AnimValue::Number(style.transform.scale_y)),
        "rotate" => Some(AnimValue::AngleDeg(style.transform.rotate_deg)),
        "skew-x" => Some(AnimValue::AngleDeg(style.transform.skew_x_deg)),
        "skew-y" => Some(AnimValue::AngleDeg(style.transform.skew_y_deg)),
        _ => None,
    }
}

pub(super) fn parse_easing(timing: &str) -> EasingFunction {
    EasingFunction::parse(timing).unwrap_or(EasingFunction::Ease)
}

pub(super) fn parse_keyframe_offset(raw: &str) -> f32 {
    match raw.trim().to_ascii_lowercase().as_str() {
        "from" => 0.0,
        "to" => 1.0,
        other => other
            .strip_suffix('%')
            .and_then(|s| s.trim().parse::<f32>().ok())
            .map_or(0.0, |p| (p / 100.0).clamp(0.0, 1.0)),
    }
}

pub(super) fn insert_anim_decl(out: &mut BTreeMap<String, AnimValue>, prop: &str, val: &str) {
    let trimmed = val.trim();
    match prop {
        "opacity" => {
            if let Ok(n) = trimmed.parse::<f32>() {
                out.insert(prop.to_owned(), AnimValue::Number(n));
            }
        }
        "width" | "height" => {
            if let Ok(px) = trimmed.strip_suffix("px").unwrap_or(trimmed).trim().parse::<f32>() {
                out.insert(prop.to_owned(), AnimValue::Length(px));
            }
        }
        "background-color" | "color" => {
            if let Some(value) = parse_color(trimmed, Color::BLACK) {
                out.insert(
                    prop.to_owned(),
                    AnimValue::Color {
                        value,
                        space: crate::ir::ColorSpace::LinearSrgb,
                    },
                );
            }
        }
        "transform" => {
            if let Some(tf) = parse_transform(trimmed, UnitContext::default()) {
                out.insert("translate-x".to_owned(), AnimValue::Length(tf.translate_x));
                out.insert("translate-y".to_owned(), AnimValue::Length(tf.translate_y));
                out.insert("translate-x-pct".to_owned(), AnimValue::Number(tf.translate_x_pct));
                out.insert("translate-y-pct".to_owned(), AnimValue::Number(tf.translate_y_pct));
                out.insert("scale-x".to_owned(), AnimValue::Number(tf.scale_x));
                out.insert("scale-y".to_owned(), AnimValue::Number(tf.scale_y));
                out.insert("rotate".to_owned(), AnimValue::AngleDeg(tf.rotate_deg));
                out.insert("skew-x".to_owned(), AnimValue::AngleDeg(tf.skew_x_deg));
                out.insert("skew-y".to_owned(), AnimValue::AngleDeg(tf.skew_y_deg));
            }
        }
        _ => {}
    }
}

pub(super) fn transition_matches_prop(spec_prop: &str, prop: &str) -> bool {
    match spec_prop {
        "all" => true,
        "transform" => TRANSFORM_PROPS.contains(&prop),
        "background" => prop == "background-color",
        other => other == prop,
    }
}
