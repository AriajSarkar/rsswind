//! Phase 7B regression tests for critical CSS/TW bugs and canonical v4 parity additions.

use crate::css::{
    ElementState, MediaEnv, UnitContext, expand_class_list, expand_utility_class,
    match_selector_list, parse_backdrop_blur, parse_color, parse_stylesheet, resolve_node_style,
};
use crate::ir::{
    BackgroundClip, Color, GridTrack, LineStyle, OverscrollBehavior, ResizeMode, ScrollBehavior,
    ScrollSnapAlign, ScrollSnapType, ScrollbarWidth, UserSelect,
};

#[test]
fn unknown_variants_are_rejected_not_emitted_unconditionally() {
    assert!(expand_utility_class("bogus-variant:bg-red-500").is_none());
    assert!(expand_utility_class("hover:unknown:text-white").is_none());
    assert_eq!(expand_class_list(&["totally-fake:p-4"]), "");
    let valid = expand_utility_class("focus-within:ring-2");
    assert!(valid.is_some_and(|r| r.selector.contains(":focus-within")));
    let max_bp = expand_utility_class("max-sm:hidden");
    assert!(max_bp.is_some_and(|r| r.media.as_deref() == Some("(max-width: 639.98px)")));
}

#[test]
fn has_matches_descendants_not_self_and_pseudo_states() {
    let mut parent = ElementState::with_tag("div");
    parent.classes.push("active".to_owned());
    // Self has `.active`, NO descendants -> `:has(.active)` MUST be false!
    assert!(match_selector_list("div:has(.active)", &parent, &[]).is_none());

    let mut child = ElementState::with_tag("span");
    child.classes.push("active".to_owned());
    parent.descendants.push(child);
    assert!(match_selector_list("div:has(.active)", &parent, &[]).is_some());

    let mut input = ElementState::with_tag("input");
    input.focus_within = true;
    input.open = true;
    input.required = true;
    input.invalid = true;
    input.read_only = true;
    input.type_index = 1;
    input.type_count = 3;
    input.is_rtl = true;
    assert!(match_selector_list(":focus-within", &input, &[]).is_some());
    assert!(match_selector_list(":open", &input, &[]).is_some());
    assert!(match_selector_list(":required:invalid:read-only", &input, &[]).is_some());
    assert!(match_selector_list(":nth-of-type(2)", &input, &[]).is_some());
    assert!(match_selector_list(":nth-last-of-type(2)", &input, &[]).is_some());
    assert!(match_selector_list(":dir(rtl)", &input, &[]).is_some());
    assert!(match_selector_list(":dir(ltr)", &input, &[]).is_none());
}

#[test]
fn webkit_scrollbar_and_selection_extract_without_leaking_to_element() {
    let css = r"
        .wtm-scroll { background-color: #111111; }
        .wtm-scroll::-webkit-scrollbar { width: 6px; height: 6px; }
        .wtm-scroll::-webkit-scrollbar-track { background: #222222; }
        .wtm-scroll::-webkit-scrollbar-thumb { background: rgba(148, 163, 184, 0.3); }
        .wtm-scroll::-webkit-scrollbar-thumb:hover { background: rgba(148, 163, 184, 0.55); }
        .wtm-scroll::selection { background-color: #3b82f6; color: #ffffff; }
    ";
    let sheet = match parse_stylesheet(css) {
        Ok(s) => s,
        Err(err) => {
            assert_eq!(err.to_string(), "");
            return;
        }
    };
    let mut el = ElementState::with_tag("div");
    el.classes.push("wtm-scroll".to_owned());
    let res = resolve_node_style(&sheet, &el, None, &MediaEnv::default());
    // Element background must NOT be overwritten by ::-webkit-scrollbar-thumb or ::selection.
    assert_eq!(res.style.background, Color::from_srgb_u8(0x11, 0x11, 0x11, 255));
    assert_eq!(res.style.scrollbar.width, ScrollbarWidth::Thin);
    assert_eq!(res.style.scrollbar.track_color, Some(Color::from_srgb_u8(0x22, 0x22, 0x22, 255)));
    assert!(res.style.scrollbar.thumb_color.is_some());
    assert!(res.style.scrollbar.hover_thumb_color.is_some());
    assert_eq!(res.style.selection_bg, Some(Color::from_srgb_u8(0x3b, 0x82, 0xf6, 255)));
    assert_eq!(res.style.selection_fg, Some(Color::WHITE));
}

#[test]
fn grid_span_end_calc_axis_and_flex_shorthand_reset() {
    let env = MediaEnv {
        container_width: 1000.0,
        container_height: 400.0,
        ..MediaEnv::default()
    };
    let css = r"
        .box {
            grid-column: 1 / -1;
            grid-auto-columns: 120px;
            grid-auto-rows: minmax(20px, auto);
            height: calc(100% - 40px);
            width: calc(100% - 100px);
            flex: 1 0 50px;
        }
        .reset { flex: 2 1; }
    ";
    let sheet = match parse_stylesheet(css) {
        Ok(s) => s,
        Err(err) => {
            assert_eq!(err.to_string(), "");
            return;
        }
    };
    let mut el = ElementState::with_tag("div");
    el.classes.push("box".to_owned());
    let res = resolve_node_style(&sheet, &el, None, &env);
    assert_eq!(res.style.grid_column.start, Some(1));
    assert_eq!(res.style.grid_column.end, Some(-1));
    assert_eq!(res.style.grid_auto_columns, vec![GridTrack::Px(120.0)]);
    assert_eq!(res.style.grid_auto_rows.len(), 1);
    assert!((res.style.height.unwrap_or(0.0) - 360.0).abs() < 0.5);
    assert!((res.style.width.unwrap_or(0.0) - 900.0).abs() < 0.5);

    el.classes.push("reset".to_owned());
    let res2 = resolve_node_style(&sheet, &el, None, &env);
    assert!((res2.style.flex_grow - 2.0).abs() < 1e-4);
    assert_eq!(res2.style.flex_basis, None);
    assert_eq!(res2.style.flex_basis_pct, Some(0.0));
}

#[test]
fn ring_offset_color_negative_spacing_and_canonical_utilities() {
    let classes = [
        "-mt-2",
        "-top-1",
        "-z-10",
        "inset-x-4",
        "ring-2",
        "ring-offset-2",
        "ring-offset-red-500",
        "decoration-wavy",
        "underline-offset-4",
        "indent-6",
        "select-all",
        "overscroll-contain",
        "scroll-smooth",
        "snap-y",
        "snap-center",
        "resize-y",
        "bg-clip-text",
        "accent-blue-500",
        "caret-emerald-400",
        "stroke-rose-500",
        "stroke-2",
        "sr-only",
        "animate-spin",
        "delay-150",
        "mix-blend-multiply",
        "max-w-prose",
    ];
    let css = expand_class_list(&classes);
    let sheet = match parse_stylesheet(&css) {
        Ok(s) => s,
        Err(err) => {
            assert_eq!(err.to_string(), "");
            return;
        }
    };
    let mut el = ElementState::with_tag("div");
    el.classes.extend(classes.iter().map(|s| (*s).to_owned()));
    let res = resolve_node_style(&sheet, &el, None, &MediaEnv::default());
    assert!((res.style.margin.top - (-8.0)).abs() < 0.5);
    assert_eq!(res.style.inset[0], Some(-4.0));
    assert_eq!(res.style.z_index, Some(-10));
    assert_eq!(res.style.inset[1], Some(16.0));
    assert_eq!(res.style.inset[3], Some(16.0));
    assert_eq!(res.style.box_shadows.len(), 2);
    assert_eq!(res.style.text.decoration_style, LineStyle::Wavy);
    assert_eq!(res.style.text.decoration_offset, Some(4.0));
    assert!((res.style.text_indent - 24.0).abs() < 0.5);
    assert_eq!(res.style.user_select, UserSelect::All);
    assert!(!res.style.user_select_none);
    assert_eq!(res.style.overscroll_x, OverscrollBehavior::Contain);
    assert_eq!(res.style.scroll_behavior, ScrollBehavior::Smooth);
    assert_eq!(res.style.scroll_snap_type, ScrollSnapType::YProximity);
    assert_eq!(res.style.scroll_snap_align, ScrollSnapAlign::Center);
    assert_eq!(res.style.resize, ResizeMode::Vertical);
    assert_eq!(res.style.background_clip, BackgroundClip::Text);
    assert!(res.style.accent_color.is_some());
    assert!(res.style.caret_color.is_some());
    assert!(res.style.stroke.is_some());
    assert_eq!(res.style.stroke_width, Some(2.0));
    assert!(res.style.sr_only);
    assert_eq!(res.style.animations.first().map(|a| a.name.as_str()), Some("spin"));
}

#[test]
fn color4_hwb_lab_lch_and_extra_color_mix() {
    let hwb = parse_color("hwb(0 0% 0%)", Color::BLACK);
    assert!(hwb.is_some_and(|c| c.r > 0.9 && c.g < 0.05 && c.b < 0.05));
    let lab = parse_color("lab(50% 40 30)", Color::BLACK);
    assert!(lab.is_some_and(|c| c.r > c.b));
    let lch = parse_color("lch(70% 50 120deg)", Color::BLACK);
    assert!(lch.is_some_and(|c| c.g > c.r));
    assert!(parse_color("color-mix(in hsl, red 50%, blue)", Color::BLACK).is_some());
    assert!(parse_color("color-mix(in hwb, red, white)", Color::BLACK).is_some());
    assert!(parse_color("color-mix(in lab, red, blue)", Color::BLACK).is_some());
    assert!(parse_color("color-mix(in lch, yellow, blue)", Color::BLACK).is_some());
}

#[test]
fn backdrop_blur_accepts_full_filter_pipeline() {
    assert_eq!(parse_backdrop_blur("none", UnitContext::default()), Some(0.0));
    assert_eq!(
        parse_backdrop_blur("saturate(1.5) blur(12px) brightness(0.9)", UnitContext::default()),
        Some(12.0)
    );
    assert_eq!(parse_backdrop_blur("contrast(120%)", UnitContext::default()), Some(0.0));
    assert_eq!(parse_backdrop_blur("unknown(5px)", UnitContext::default()), None);
}

#[test]
fn parser_skips_nonfatal_at_rules_and_keeps_subsequent_rules() {
    let css = r#"
        @charset "utf-8";
        @namespace url(http://www.w3.org/1999/xhtml);
        @font-face { font-family: "Test"; src: url("test.woff2"); }
        @scope (.card) { .title { color: red; } }
        .ok { padding: 8px; }
    "#;
    let sheet = match parse_stylesheet(css) {
        Ok(s) => s,
        Err(err) => {
            assert_eq!(err.to_string(), "");
            return;
        }
    };
    assert_eq!(sheet.rules.len(), 1);
    assert_eq!(sheet.rules[0].selector, ".ok");
}
