//! Phase 8A CSS mappers for background/mask geometry, rings, 3D transforms, and hints.

use std::collections::BTreeMap;

use crate::ir::{
    AppearanceMode, BackgroundClip, BgAttachment, BgRepeat, BgSize, BlendMode, Color,
    ComputedStyle, ForcedColorAdjust, HyphensMode, ListStylePosition, ListStyleType, MaskComposite,
    RingSpec, WillChange,
};

use super::color::parse_color_with_vars;
use super::effects_parse::split_top_level_ws;
use super::palette::resolve_vars_cow;
use super::tw_map_ext::parse_position_pair;
use super::units::{UnitContext, parse_length, parse_number};

/// Parses CSS `background-size` / `mask-size` (`auto`, `cover`, `contain`, `<w> [<h>]`).
pub(super) fn parse_bg_size(val: &str, ctx: UnitContext) -> Option<BgSize> {
    match val.trim().to_ascii_lowercase().as_str() {
        "auto" => Some(BgSize::Auto),
        "cover" => Some(BgSize::Cover),
        "contain" => Some(BgSize::Contain),
        other => {
            let toks = split_top_level_ws(other);
            let w_tok = toks.first().copied()?;
            let h_tok = toks.get(1).copied();
            if w_tok.ends_with('%') || h_tok.is_some_and(|h| h.ends_with('%')) {
                let p = |s: &str| {
                    (s != "auto")
                        .then(|| s.strip_suffix('%').and_then(parse_number).map(|n| n / 100.0))
                        .flatten()
                };
                Some(BgSize::Pct(p(w_tok), h_tok.and_then(p)))
            } else {
                let l = |s: &str| (s != "auto").then(|| parse_length(s, ctx)).flatten();
                Some(BgSize::Px(l(w_tok), h_tok.and_then(l)))
            }
        }
    }
}

/// Parses CSS `background-repeat` / `mask-repeat`.
pub(super) fn parse_bg_repeat(val: &str) -> Option<BgRepeat> {
    match val.trim().to_ascii_lowercase().as_str() {
        "repeat" => Some(BgRepeat::Repeat),
        "no-repeat" => Some(BgRepeat::NoRepeat),
        "repeat-x" => Some(BgRepeat::RepeatX),
        "repeat-y" => Some(BgRepeat::RepeatY),
        "space" => Some(BgRepeat::Space),
        "round" => Some(BgRepeat::Round),
        _ => None,
    }
}

/// Parses CSS `background-clip` / `background-origin` / `mask-origin` / `mask-clip`.
pub(super) fn parse_bg_box(val: &str) -> Option<BackgroundClip> {
    match val.trim().to_ascii_lowercase().as_str() {
        "border-box" => Some(BackgroundClip::BorderBox),
        "padding-box" => Some(BackgroundClip::PaddingBox),
        "content-box" => Some(BackgroundClip::ContentBox),
        "text" => Some(BackgroundClip::Text),
        _ => None,
    }
}

/// Parses CSS `mix-blend-mode` / `background-blend-mode` (W3C L2 + `plus-darker`/`plus-lighter`).
pub(super) fn parse_blend_mode(val: &str) -> Option<BlendMode> {
    match val.trim().to_ascii_lowercase().as_str() {
        "normal" => Some(BlendMode::Normal),
        "multiply" => Some(BlendMode::Multiply),
        "screen" => Some(BlendMode::Screen),
        "overlay" => Some(BlendMode::Overlay),
        "darken" => Some(BlendMode::Darken),
        "lighten" => Some(BlendMode::Lighten),
        "color-dodge" => Some(BlendMode::ColorDodge),
        "color-burn" => Some(BlendMode::ColorBurn),
        "hard-light" => Some(BlendMode::HardLight),
        "soft-light" => Some(BlendMode::SoftLight),
        "difference" => Some(BlendMode::Difference),
        "exclusion" => Some(BlendMode::Exclusion),
        "hue" => Some(BlendMode::Hue),
        "saturation" => Some(BlendMode::Saturation),
        "color" => Some(BlendMode::Color),
        "luminosity" => Some(BlendMode::Luminosity),
        "plus-darker" => Some(BlendMode::PlusDarker),
        "plus-lighter" => Some(BlendMode::PlusLighter),
        _ => None,
    }
}

/// Applies Phase 8A CSS declarations (bg/mask geometry, typography extras, UI hints).
pub(super) fn apply_phase8_decl(
    style: &mut ComputedStyle,
    prop: &str,
    val: &str,
    ctx: UnitContext,
) -> Result<bool, &'static str> {
    match prop {
        "background-size" => {
            style.bg_size = parse_bg_size(val, ctx).ok_or("invalid background-size")?;
        }
        "background-position" => {
            style.bg_position = parse_position_pair(val).ok_or("invalid background-position")?;
        }
        "background-repeat" => {
            style.bg_repeat = parse_bg_repeat(val).ok_or("invalid background-repeat")?;
        }
        "background-origin" => {
            style.bg_origin = parse_bg_box(val).ok_or("invalid background-origin")?;
        }
        "background-attachment" => {
            style.bg_attachment = match val {
                "scroll" => BgAttachment::Scroll,
                "fixed" => BgAttachment::Fixed,
                "local" => BgAttachment::Local,
                _ => return Err("invalid background-attachment"),
            };
        }
        "background-blend-mode" => {
            style.bg_blend_mode = parse_blend_mode(val).ok_or("invalid background-blend-mode")?;
        }
        "mask-size" => style.mask_size = parse_bg_size(val, ctx).ok_or("invalid mask-size")?,
        "mask-position" => {
            style.mask_position = parse_position_pair(val).ok_or("invalid mask-position")?;
        }
        "mask-repeat" => style.mask_repeat = parse_bg_repeat(val).ok_or("invalid mask-repeat")?,
        "mask-origin" => style.mask_origin = parse_bg_box(val).ok_or("invalid mask-origin")?,
        "mask-clip" => style.mask_clip = parse_bg_box(val).ok_or("invalid mask-clip")?,
        "mask-composite" => {
            style.mask_composite = match val {
                "add" => MaskComposite::Add,
                "subtract" => MaskComposite::Subtract,
                "intersect" => MaskComposite::Intersect,
                "exclude" => MaskComposite::Exclude,
                _ => return Err("invalid mask-composite"),
            };
        }
        "will-change" => {
            style.will_change = match val {
                "scroll-position" => WillChange::ScrollPosition,
                "contents" => WillChange::Contents,
                "transform" => WillChange::Transform,
                "opacity" => WillChange::Opacity,
                _ => WillChange::Auto,
            };
        }
        _ => return apply_phase8_text_and_3d(style, prop, val, ctx),
    }
    Ok(true)
}

fn apply_phase8_text_and_3d(
    style: &mut ComputedStyle,
    prop: &str,
    val: &str,
    ctx: UnitContext,
) -> Result<bool, &'static str> {
    match prop {
        "appearance" | "-webkit-appearance" => {
            style.appearance = if val == "none" {
                AppearanceMode::None
            } else {
                AppearanceMode::Auto
            };
        }
        "forced-color-adjust" => {
            style.forced_color_adjust = if val == "none" {
                ForcedColorAdjust::None
            } else {
                ForcedColorAdjust::Auto
            };
        }
        "text-decoration-skip-ink" => {
            style.text.decoration_skip_ink = !matches!(val, "none");
        }
        "font-stretch" => style.text.font_stretch_pct = parse_font_stretch(val)?,
        "list-style-type" => {
            style.text.list_style_type = match val {
                "none" => ListStyleType::None,
                "disc" => ListStyleType::Disc,
                "circle" => ListStyleType::Circle,
                "square" => ListStyleType::Square,
                "decimal" => ListStyleType::Decimal,
                _ => return Err("invalid list-style-type"),
            };
        }
        "list-style-position" => {
            style.text.list_style_position = match val {
                "inside" => ListStylePosition::Inside,
                "outside" => ListStylePosition::Outside,
                _ => return Err("invalid list-style-position"),
            };
        }
        "hyphens" | "-webkit-hyphens" => {
            style.text.hyphens = match val {
                "none" => HyphensMode::None,
                "auto" => HyphensMode::Auto,
                "manual" => HyphensMode::Manual,
                _ => return Err("invalid hyphens"),
            };
        }
        "perspective" => {
            style.transform.perspective_px = if val == "none" {
                0.0
            } else {
                parse_length(val, ctx).ok_or("invalid perspective")?.max(0.0)
            };
        }
        "perspective-origin" => {
            let [ox, oy] = parse_position_pair(val).ok_or("invalid perspective-origin")?;
            style.transform.origin_x = ox;
            style.transform.origin_y = oy;
        }
        _ => return Ok(false),
    }
    Ok(true)
}

fn parse_font_stretch(val: &str) -> Result<f32, &'static str> {
    if let Some(p) = val.strip_suffix('%') {
        return parse_number(p).map(|n| n.clamp(50.0, 200.0)).ok_or("invalid font-stretch");
    }
    match val {
        "ultra-condensed" => Ok(50.0),
        "extra-condensed" => Ok(62.5),
        "condensed" => Ok(75.0),
        "semi-condensed" => Ok(87.5),
        "normal" => Ok(100.0),
        "semi-expanded" => Ok(112.5),
        "expanded" => Ok(125.0),
        "extra-expanded" => Ok(150.0),
        "ultra-expanded" => Ok(200.0),
        _ => Err("invalid font-stretch"),
    }
}

/// Extracts `url(...)` from CSS `background-image`.
pub(super) fn extract_bg_url(val: &str) -> Option<String> {
    let trimmed = val.trim();
    let rest = trimmed
        .get(..4)
        .filter(|p| p.eq_ignore_ascii_case("url("))
        .and_then(|_| trimmed.strip_suffix(')'))
        .map(|s| s[4..].trim())?;
    let unquoted = rest.trim_matches(|c| c == '"' || c == '\'');
    (!unquoted.is_empty()).then(|| unquoted.to_owned())
}

/// Builds dedicated [`RingSpec`] from `--tw-ring-*` custom properties.
pub(super) fn build_ring_spec(
    style: &ComputedStyle,
    vars: &BTreeMap<String, String>,
    ctx: UnitContext,
) -> Option<RingSpec> {
    let width = vars
        .get("--tw-ring-width")
        .and_then(|r| parse_length(&resolve_vars_cow(r, vars), ctx))
        .filter(|w| *w > 0.0)?;
    let color = vars
        .get("--tw-ring-color")
        .and_then(|c| parse_color_with_vars(c, style.text.color, vars))
        .unwrap_or_else(|| Color::from_srgb_u8(59, 130, 246, 128));
    let offset_width = vars
        .get("--tw-ring-offset-width")
        .and_then(|o| parse_length(&resolve_vars_cow(o, vars), ctx))
        .unwrap_or(0.0);
    let offset_color = vars
        .get("--tw-ring-offset-color")
        .and_then(|c| parse_color_with_vars(c, Color::WHITE, vars))
        .unwrap_or(Color::WHITE);
    let inset = vars
        .get("--tw-ring-inset")
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("inset"));
    Some(RingSpec {
        width,
        color,
        offset_width,
        offset_color,
        inset,
    })
}
