//! Visual, typography, effect, and transition declaration mapping into `ComputedStyle`.

use std::collections::BTreeMap;

use crate::ir::{
    BoxShadow, Color, ComputedStyle, Diagnostic, LineStyle, ObjectFit, OverflowWrap, TextAlign,
    TextOverflow, WhiteSpace,
};

use super::color::parse_color_with_vars;
use super::effects_parse::{
    parse_backdrop_blur, parse_box_shadows, parse_filter, parse_font_features, parse_text_shadows,
    parse_transform,
};
use super::gradient_parse::{parse_gradient, parse_mask};
use super::palette::resolve_vars_cow;
use super::tw_map_box::{
    BORDER_BOTTOM, BORDER_LEFT, BORDER_RIGHT, BORDER_TOP, apply_border_or_outline,
};
use super::tw_map_layout::apply_layout_decl;
use super::tw_map_misc::{
    apply_transition_duration, parse_cursor, parse_font_weight, parse_transitions, push_unsupported,
};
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
    let _ = apply_decl_tracked(style, property, raw_value, vars, ctx, rtl, diagnostics);
}

/// Applies one declaration and returns the bitmask of border sides with explicit color.
pub(super) fn apply_decl_tracked(
    style: &mut ComputedStyle,
    property: &str,
    raw_value: &str,
    vars: &BTreeMap<String, String>,
    ctx: UnitContext,
    rtl: bool,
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
    match apply_visual_decl(style, &prop, val, vars, ctx, rtl) {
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

/// Converts Tailwind `--tw-ring-width` / `--tw-ring-color` / `--tw-ring-offset-width` into shadows.
pub fn apply_tw_ring(style: &mut ComputedStyle, vars: &BTreeMap<String, String>, ctx: UnitContext) {
    let Some(width) = vars
        .get("--tw-ring-width")
        .and_then(|r| parse_length(&resolve_vars_cow(r, vars), ctx))
        .filter(|w| *w > 0.0)
    else {
        return;
    };
    let color = vars
        .get("--tw-ring-color")
        .and_then(|c| parse_color_with_vars(c, style.text.color, vars))
        .unwrap_or_else(|| Color::from_srgb_u8(59, 130, 246, 128));
    let offset = vars
        .get("--tw-ring-offset-width")
        .and_then(|o| parse_length(&resolve_vars_cow(o, vars), ctx))
        .unwrap_or(0.0);
    if offset > 0.0 {
        let offset_col = vars
            .get("--tw-ring-offset-color")
            .and_then(|c| parse_color_with_vars(c, Color::WHITE, vars))
            .unwrap_or(Color::WHITE);
        style.box_shadows.push(BoxShadow {
            offset_x: 0.0,
            offset_y: 0.0,
            blur: 0.0,
            spread: offset,
            color: offset_col,
            inset: false,
        });
    }
    style.box_shadows.push(BoxShadow {
        offset_x: 0.0,
        offset_y: 0.0,
        blur: 0.0,
        spread: offset + width,
        color,
        inset: false,
    });
}

fn apply_text_decl(
    style: &mut ComputedStyle,
    prop: &str,
    val: &str,
    ctx: UnitContext,
) -> Result<bool, &'static str> {
    match prop {
        "font-size" => {
            style.text.font_size = parse_length(val, ctx).ok_or("invalid font-size")?.max(1.0);
        }
        "font-weight" => style.text.font_weight = parse_font_weight(val).ok_or("invalid weight")?,
        "font-style" => style.text.italic = val == "italic" || val.starts_with("oblique"),
        "font-family" => style.text.font_family = Some(val.trim().to_owned()),
        "font-variant-numeric" => {
            if val.split_whitespace().any(|t| t == "tabular-nums")
                && !style.text.features.iter().any(|(tag, _)| tag == b"tnum")
            {
                style.text.features.push((*b"tnum", 1));
            }
        }
        "white-space" => {
            style.text.white_space = match val {
                "normal" => WhiteSpace::Normal,
                "nowrap" => WhiteSpace::Nowrap,
                "pre" => WhiteSpace::Pre,
                _ => return Err("invalid white-space"),
            };
        }
        "text-overflow" => {
            style.text.text_overflow = match val {
                "clip" => TextOverflow::Clip,
                "ellipsis" => TextOverflow::Ellipsis,
                _ => return Err("invalid text-overflow"),
            };
        }
        "text-align" => {
            style.text.text_align = match val {
                "left" | "start" => TextAlign::Left,
                "center" => TextAlign::Center,
                "right" | "end" => TextAlign::Right,
                _ => return Err("invalid text-align"),
            };
        }
        "line-height" => {
            style.text.line_height = if val == "normal" {
                None
            } else if let Some(n) = parse_number(val) {
                Some(n * style.text.font_size)
            } else {
                Some(parse_length(val, ctx).ok_or("invalid line-height")?)
            };
        }
        "letter-spacing" => {
            style.text.letter_spacing = if val == "normal" {
                0.0
            } else {
                parse_length(val, ctx).ok_or("invalid letter-spacing")?
            };
        }
        "tab-size" => {
            style.text.tab_size =
                parse_number(val).or_else(|| parse_length(val, ctx)).ok_or("invalid tab-size")?;
        }
        "overflow-wrap" => {
            style.text.overflow_wrap = match val {
                "normal" => OverflowWrap::Normal,
                "break-word" => OverflowWrap::BreakWord,
                "anywhere" => OverflowWrap::Anywhere,
                _ => return Err("invalid overflow-wrap"),
            };
        }
        "font-feature-settings" => {
            style.text.features =
                parse_font_features(val).ok_or("invalid font-feature-settings")?;
        }
        _ => return Ok(false),
    }
    Ok(true)
}

fn apply_visual_decl(
    style: &mut ComputedStyle,
    prop: &str,
    val: &str,
    vars: &BTreeMap<String, String>,
    ctx: UnitContext,
    rtl: bool,
) -> Result<u8, &'static str> {
    if apply_text_decl(style, prop, val, ctx)? {
        return Ok(0);
    }
    let cur = style.text.color;
    match prop {
        "background-color" => {
            style.background = parse_color_with_vars(val, cur, vars).ok_or("invalid bg color")?;
        }
        "background" => {
            if let Some(g) = parse_gradient(val, cur, vars) {
                style.gradients = vec![g];
            } else {
                style.background = parse_color_with_vars(val, cur, vars).ok_or("invalid bg")?;
            }
        }
        "background-image" if val == "none" => style.gradients.clear(),
        "background-image" => {
            style.gradients = vec![parse_gradient(val, cur, vars).ok_or("unsupported gradient")?];
        }
        "color" => {
            style.text.color = parse_color_with_vars(val, cur, vars).ok_or("invalid color")?;
        }
        "opacity" => style.opacity = parse_number(val).ok_or("invalid opacity")?.clamp(0.0, 1.0),
        "user-select" => style.user_select_none = val == "none",
        "pointer-events" => style.pointer_events_none = val == "none",
        "object-fit" => {
            style.object_fit = match val {
                "fill" => ObjectFit::Fill,
                "contain" => ObjectFit::Contain,
                "cover" => ObjectFit::Cover,
                _ => return Err("invalid object-fit"),
            };
        }
        "text-shadow" => {
            style.text.shadows = parse_text_shadows(val, cur, vars, ctx).ok_or("invalid shadow")?;
        }
        "box-shadow" => {
            style.box_shadows =
                parse_box_shadows(val, cur, vars, ctx).ok_or("invalid box-shadow")?;
        }
        "filter" => {
            let (blur, drops, ok) = parse_filter(val, cur, vars, ctx);
            if !ok {
                return Err("unsupported filter function");
            }
            style.blur = blur;
            style.drop_shadows = drops;
        }
        "backdrop-filter" => {
            style.backdrop_blur = parse_backdrop_blur(val, ctx).ok_or("unsupported backdrop")?;
        }
        "mask" | "mask-image" => {
            style.mask = parse_mask(val, cur, vars).ok_or("unsupported mask-image")?;
        }
        "transform" => {
            style.transform = parse_transform(val, ctx).ok_or("unsupported transform")?;
        }
        "cursor" => style.cursor = parse_cursor(val).ok_or("unsupported cursor")?,
        "transition" => style.transitions = parse_transitions(val)?,
        "transition-duration" => apply_transition_duration(style, val)?,
        "animation"
        | "animation-name"
        | "transform-origin"
        | "transition-property"
        | "transition-timing-function"
        | "text-decoration"
        | "border-collapse"
        | "table-layout"
        | "vertical-align"
        | "color-scheme"
        | "-webkit-font-smoothing"
        | "fill" => {}
        _ => return apply_border_or_outline(style, prop, val, vars, ctx, rtl),
    }
    Ok(0)
}
