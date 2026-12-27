//! Visual, typography, effect, and transition declaration mapping into `ComputedStyle`.

use std::collections::BTreeMap;

use crate::ir::{Color, ComputedStyle, Diagnostic, LineStyle, MaskMode, UserSelect};

use super::color_relative::parse_color_in_scheme;
use super::effects_parse::{
    parse_box_shadows, parse_filter_full, parse_text_shadows, parse_transform,
};
use super::gradient_parse::{parse_gradient, parse_mask};
use super::palette::resolve_vars_cow;
use super::tw_map_anim::{apply_animation_decl, apply_transition_longhand};
use super::tw_map_box::{
    BORDER_BOTTOM, BORDER_LEFT, BORDER_RIGHT, BORDER_TOP, apply_border_or_outline,
};
use super::tw_map_ext::parse_filter_ops;
use super::tw_map_layout::apply_layout_decl;
use super::tw_map_misc::{
    apply_transition_duration, parse_cursor, parse_transitions, push_unsupported,
};
use super::tw_map_scroll::apply_box_and_text_fx;
pub use super::tw_map_scroll::apply_tw_ring;
use super::tw_map_text::{apply_text_decl, apply_text_decoration_decl};
use super::units::{UnitContext, parse_length, parse_number};

/// Applies a single resolved CSS declaration onto `style`, emitting explicit diagnostics on error.
pub fn apply_declaration(
    style: &mut ComputedStyle,
    property: &str,
    raw_value: &str,
    vars: &BTreeMap<String, String>,
    ctx: UnitContext,
    rtl: bool,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let _ = apply_decl_tracked(style, property, raw_value, vars, ctx, rtl, false, diagnostics);
}

/// Applies one declaration and returns the bitmask of border sides with explicit color.
#[allow(clippy::too_many_arguments)]
pub(super) fn apply_decl_tracked(
    style: &mut ComputedStyle,
    property: &str,
    raw_value: &str,
    vars: &BTreeMap<String, String>,
    ctx: UnitContext,
    rtl: bool,
    prefers_dark: bool,
    diagnostics: &mut Vec<Diagnostic>,
) -> u8 {
    let prop = property.trim().to_ascii_lowercase();
    if prop.starts_with("--") {
        return 0;
    }
    let resolved = resolve_vars_cow(raw_value, vars);
    let val = resolved.trim();
    match apply_layout_decl(style, &prop, val, vars, ctx, rtl) {
        Ok(true) => return 0,
        Ok(false) => {}
        Err(msg) => {
            push_unsupported(diagnostics, property, raw_value, msg);
            return 0;
        }
    }
    match apply_visual_decl(style, &prop, val, vars, ctx, rtl, prefers_dark) {
        Ok(mask) => mask,
        Err(msg) => {
            push_unsupported(diagnostics, property, raw_value, msg);
            0
        }
    }
}

/// Defaults border sides that have visible width/style and no explicit color to `currentColor`.
pub(super) fn apply_default_border_colors(style: &mut ComputedStyle, mask: u8) {
    let cur = style.text.color;
    for (bit, side) in [
        (BORDER_TOP, &mut style.borders.top),
        (BORDER_RIGHT, &mut style.borders.right),
        (BORDER_BOTTOM, &mut style.borders.bottom),
        (BORDER_LEFT, &mut style.borders.left),
    ] {
        if side.style != LineStyle::None && side.width > 0.0 && (mask & bit) == 0 {
            side.color = cur;
        }
    }
}

fn apply_visual_decl(
    style: &mut ComputedStyle,
    prop: &str,
    val: &str,
    vars: &BTreeMap<String, String>,
    ctx: UnitContext,
    rtl: bool,
    prefers_dark: bool,
) -> Result<u8, &'static str> {
    if apply_text_decl(style, prop, val, ctx)? {
        return Ok(0);
    }
    let cur = style.text.color;
    let dark = style.color_scheme_dark.unwrap_or(prefers_dark);
    let col = |s: &str, msg: &'static str| parse_color_in_scheme(s, cur, vars, dark).ok_or(msg);
    match prop {
        "background-color" => style.background = col(val, "invalid bg color")?,
        "background" => match parse_gradient(val, cur, vars) {
            Some(g) => style.gradients = vec![g],
            None => style.background = col(val, "invalid bg")?,
        },
        "background-image" if val == "none" => {
            style.gradients.clear();
            style.bg_image_url = None;
        }
        "background-image" => {
            if let Some(url) = super::tw_map_phase8::extract_bg_url(val) {
                style.bg_image_url = Some(url);
                style.gradients.clear();
            } else {
                style.gradients =
                    vec![parse_gradient(val, cur, vars).ok_or("unsupported gradient")?];
            }
        }
        "background-clip" => {
            style.background_clip =
                super::tw_map_phase8::parse_bg_box(val).ok_or("invalid background-clip")?;
        }
        "color" => style.text.color = col(val, "invalid color")?,
        "fill" => style.fill = (val != "none").then(|| col(val, "invalid fill")).transpose()?,
        "stroke" => {
            style.stroke = (val != "none").then(|| col(val, "invalid stroke")).transpose()?;
        }
        "stroke-width" => {
            style.stroke_width = Some(parse_length(val, ctx).ok_or("invalid stroke-width")?);
        }
        "caret-color" => {
            style.caret_color =
                (val != "auto").then(|| col(val, "invalid caret-color")).transpose()?;
        }
        "accent-color" => {
            style.accent_color =
                (val != "auto").then(|| col(val, "invalid accent-color")).transpose()?;
        }
        "text-indent" => {
            style.text_indent = parse_length(val, ctx).ok_or("invalid text-indent")?;
        }
        "color-scheme" => {
            let l = val.to_ascii_lowercase();
            style.color_scheme_dark = match (l.contains("dark"), l.contains("light")) {
                (true, false) => Some(true),
                (false, true) => Some(false),
                _ => None,
            };
        }
        "opacity" => style.opacity = parse_number(val).ok_or("invalid opacity")?.clamp(0.0, 1.0),
        "user-select" => {
            style.user_select = match val {
                "auto" => UserSelect::Auto,
                "none" => UserSelect::None,
                "text" => UserSelect::Text,
                "all" => UserSelect::All,
                _ => return Err("invalid user-select"),
            };
            style.user_select_none = style.user_select == UserSelect::None;
        }
        "pointer-events" => style.pointer_events_none = val == "none",
        _ if apply_text_decoration_decl(style, prop, val, cur, vars, ctx)?
            || apply_box_and_text_fx(style, prop, val)?
            || apply_effects_decl(style, prop, val, cur, vars, ctx)? => {}
        _ => return apply_border_or_outline(style, prop, val, vars, ctx, rtl),
    }
    Ok(0)
}

fn apply_effects_decl(
    style: &mut ComputedStyle,
    prop: &str,
    val: &str,
    cur: Color,
    vars: &BTreeMap<String, String>,
    ctx: UnitContext,
) -> Result<bool, &'static str> {
    match prop {
        "text-shadow" => {
            style.text.shadows = parse_text_shadows(val, cur, vars, ctx).ok_or("invalid shadow")?;
        }
        "box-shadow" => {
            let shadows = parse_box_shadows(val, cur, vars, ctx).ok_or("invalid box-shadow")?;
            style.inset_shadows = shadows.iter().copied().filter(|s| s.inset).collect();
            style.box_shadows = shadows;
        }
        "filter" => {
            let (blur, drops, ops, ok) = parse_filter_full(val, cur, vars, ctx);
            if !ok {
                return Err("unsupported filter function");
            }
            style.blur = blur;
            style.drop_shadows = drops;
            style.filters = ops;
        }
        "backdrop-filter" => {
            let ops = parse_filter_ops(val, ctx).ok_or("unsupported backdrop")?;
            style.backdrop_blur = ops.blur;
            style.backdrop_filters = ops;
        }
        "mask" | "mask-image" => {
            style.mask = parse_mask(val, cur, vars).ok_or("unsupported mask-image")?;
        }
        "mask-mode" => {
            style.mask_mode = match val {
                "alpha" | "match-source" => MaskMode::Alpha,
                "luminance" => MaskMode::Luminance,
                _ => return Err("invalid mask-mode"),
            };
        }
        "transform" => {
            let (ox, oy) = (style.transform.origin_x, style.transform.origin_y);
            let persp = style.transform.perspective_px;
            let mut tf = parse_transform(val, ctx).ok_or("unsupported transform")?;
            tf.origin_x = ox;
            tf.origin_y = oy;
            if tf.perspective_px == 0.0 {
                tf.perspective_px = persp;
            }
            style.transform = tf;
        }
        "cursor" => style.cursor = parse_cursor(val).ok_or("unsupported cursor")?,
        "transition" => style.transitions = parse_transitions(val)?,
        "transition-duration" => apply_transition_duration(style, val)?,
        "border-collapse" | "table-layout" | "-webkit-font-smoothing" | "transition-behavior" => {}
        _ => {
            if super::tw_map_phase8::apply_phase8_decl(style, prop, val, ctx)?
                || apply_animation_decl(style, prop, val)?
                || apply_transition_longhand(style, prop, val)?
            {
                return Ok(true);
            }
            return Ok(false);
        }
    }
    Ok(true)
}
