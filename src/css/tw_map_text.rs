//! Typography and text-layout declaration mapping split from `tw_map`.

use std::collections::BTreeMap;

use crate::ir::{
    Color, ComputedStyle, OverflowWrap, TextAlign, TextBoxEdge, TextBoxTrim, TextOverflow,
    TextTransform, TextWrap, VerticalAlign, WhiteSpace, WordBreak,
};

use super::color::parse_color_with_vars;
use super::effects_parse::parse_font_features;
use super::tw_map_ext::parse_text_decoration;
use super::tw_map_misc::{parse_font_weight, parse_line_style};
use super::units::{UnitContext, parse_length, parse_number};

pub(super) fn apply_text_decoration_decl(
    style: &mut ComputedStyle,
    prop: &str,
    val: &str,
    cur: Color,
    vars: &BTreeMap<String, String>,
    ctx: UnitContext,
) -> Result<bool, &'static str> {
    match prop {
        "text-decoration" | "text-decoration-line" => {
            let (line, st, col, thick) = parse_text_decoration(val, cur, vars, ctx)?;
            style.text.decoration_line = line;
            if let Some(s) = st {
                style.text.decoration_style = s;
            }
            if col.is_some() {
                style.text.decoration_color = col;
            }
            if thick.is_some() {
                style.text.decoration_thickness = thick;
            }
        }
        "text-decoration-style" => {
            style.text.decoration_style =
                parse_line_style(val).ok_or("invalid decoration style")?;
        }
        "text-decoration-color" => {
            style.text.decoration_color =
                Some(parse_color_with_vars(val, cur, vars).ok_or("invalid decoration color")?);
        }
        "text-decoration-thickness" => {
            if val == "from-font" {
                style.text.decoration_thickness = None;
                style.text.decoration_thickness_from_font = true;
            } else {
                style.text.decoration_thickness_from_font = false;
                style.text.decoration_thickness = (val != "auto")
                    .then(|| parse_length(val, ctx).ok_or("invalid thickness"))
                    .transpose()?;
            }
        }
        "text-underline-offset" => {
            style.text.decoration_offset = (val != "auto")
                .then(|| parse_length(val, ctx).ok_or("invalid offset"))
                .transpose()?;
        }
        _ => return Ok(false),
    }
    Ok(true)
}

pub(super) fn apply_text_decl(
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
        "font-variant-numeric" => apply_font_variant_numeric(&mut style.text.features, val),
        "white-space" => {
            style.text.white_space = match val {
                "normal" => WhiteSpace::Normal,
                "nowrap" => WhiteSpace::Nowrap,
                "pre" => WhiteSpace::Pre,
                "pre-wrap" | "break-spaces" => WhiteSpace::PreWrap,
                "pre-line" => WhiteSpace::PreLine,
                _ => return Err("invalid white-space"),
            };
        }
        "text-wrap" => {
            style.text.text_wrap = match val {
                "wrap" => TextWrap::Wrap,
                "nowrap" => TextWrap::Nowrap,
                "balance" => TextWrap::Balance,
                "pretty" => TextWrap::Pretty,
                _ => return Err("invalid text-wrap"),
            };
            style.text.white_space = if val == "nowrap" {
                WhiteSpace::Nowrap
            } else {
                WhiteSpace::Normal
            };
        }
        "font-feature-settings" => {
            style.text.features =
                parse_font_features(val).ok_or("invalid font-feature-settings")?;
        }
        "text-transform" => {
            style.text.text_transform = match val {
                "none" => TextTransform::None,
                "uppercase" => TextTransform::Uppercase,
                "lowercase" => TextTransform::Lowercase,
                "capitalize" => TextTransform::Capitalize,
                _ => return Err("invalid text-transform"),
            };
        }
        "word-break" => {
            style.text.word_break = match val {
                "normal" | "keep-all" => WordBreak::Normal,
                "break-all" => WordBreak::BreakAll,
                "break-word" => WordBreak::BreakWord,
                _ => return Err("invalid word-break"),
            };
        }
        "line-clamp" | "-webkit-line-clamp" => {
            style.text.line_clamp = (val != "none")
                .then(|| val.parse::<u16>().map_err(|_| "invalid line-clamp"))
                .transpose()?;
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
                "justify" => TextAlign::Justify,
                _ => return Err("invalid text-align"),
            };
        }
        _ => {
            return Ok(apply_text_spacing_decl(style, prop, val, ctx)?
                || apply_text_box_decl(style, prop, val)?);
        }
    }
    Ok(true)
}

fn apply_font_variant_numeric(features: &mut Vec<([u8; 4], u32)>, val: &str) {
    for tok in val.split_whitespace() {
        if tok == "normal" || tok == "normal-nums" {
            features.retain(|(tag, _)| {
                !matches!(
                    tag,
                    b"tnum" | b"pnum" | b"lnum" | b"onum" | b"zero" | b"ordn" | b"frac" | b"afrc"
                )
            });
            continue;
        }
        let tag = match tok {
            "tabular-nums" => Some(*b"tnum"),
            "proportional-nums" => Some(*b"pnum"),
            "lining-nums" => Some(*b"lnum"),
            "oldstyle-nums" => Some(*b"onum"),
            "slashed-zero" => Some(*b"zero"),
            "ordinal" => Some(*b"ordn"),
            "diagonal-fractions" => Some(*b"frac"),
            "stacked-fractions" => Some(*b"afrc"),
            _ => None,
        };
        if let Some(t) = tag
            && !features.iter().any(|(existing, _)| existing == &t)
        {
            features.push((t, 1));
        }
    }
}

fn apply_text_box_decl(
    style: &mut ComputedStyle,
    prop: &str,
    val: &str,
) -> Result<bool, &'static str> {
    match prop {
        "text-box-trim" => {
            style.text.text_box_trim = match val {
                "none" => TextBoxTrim::None,
                "trim-start" | "start" => TextBoxTrim::Start,
                "trim-end" | "end" => TextBoxTrim::End,
                "trim-both" | "both" => TextBoxTrim::Both,
                _ => return Err("invalid text-box-trim"),
            };
        }
        "text-box-edge" => {
            style.text.text_box_edge = match val {
                "auto" | "leading" => TextBoxEdge::Auto,
                "cap alphabetic" | "cap" => TextBoxEdge::CapAlphabetic,
                "ex alphabetic" | "ex" => TextBoxEdge::ExAlphabetic,
                _ => return Err("invalid text-box-edge"),
            };
        }
        "vertical-align" => {
            style.vertical_align = match val {
                "baseline" => VerticalAlign::Baseline,
                "top" => VerticalAlign::Top,
                "middle" => VerticalAlign::Middle,
                "bottom" => VerticalAlign::Bottom,
                "text-top" => VerticalAlign::TextTop,
                "text-bottom" => VerticalAlign::TextBottom,
                _ => return Err("invalid vertical-align"),
            };
        }
        _ => return Ok(false),
    }
    Ok(true)
}

fn apply_text_spacing_decl(
    style: &mut ComputedStyle,
    prop: &str,
    val: &str,
    ctx: UnitContext,
) -> Result<bool, &'static str> {
    match prop {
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
        _ => return Ok(false),
    }
    Ok(true)
}
