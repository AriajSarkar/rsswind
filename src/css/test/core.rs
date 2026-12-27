//! Unit tests for the `rsswind::css` Tailwind v4.3.5 stylesheet and cascade engine.

use std::collections::BTreeMap;

use crate::RsswindError;
use crate::ir::{Color, ColorSpace, DiagnosticSeverity, MaskSpec, OverflowWrap, ScrollbarWidth};

use super::*;

fn must_parse(css: &str) -> Stylesheet {
    match parse_stylesheet(css) {
        Ok(s) => s,
        Err(e) => unreachable!("expected valid CSS, got error: {e}"),
    }
}

#[test]
fn parses_tailwind_v4_theme_and_modern_colors() {
    let css = r"
        @layer theme, utilities;
        @theme {
            --color-brand: oklch(0.62 0.21 255 / 0.9);
            --color-surface: color-mix(in oklab, var(--color-brand) 18%, white);
        }
        @layer utilities {
            .btn {
                background-color: var(--color-brand) !important;
                border-color: color-mix(in srgb, var(--color-surface) 80%, black);
            }
        }
    ";
    let sheet = must_parse(css);
    assert_eq!(sheet.layers, vec!["theme", "utilities"]);
    assert_eq!(sheet.theme_token("--color-brand"), Some("oklch(0.62 0.21 255 / 0.9)"));
    assert_eq!(sheet.rules.len(), 1);
    assert!(sheet.rules[0].declarations[0].important);
}

#[test]
fn rejects_invalid_css_declaration() {
    let Err(err) = parse_stylesheet(".broken { color: ; }") else {
        unreachable!("invalid declaration must fail");
    };
    assert!(matches!(err, RsswindError::CssParse { .. }));
}

#[test]
fn color_parsing_mix_and_hue_arcs() {
    assert_eq!(
        parse_color("#0f8", Color::BLACK).map(Color::to_rgba8_straight),
        Some([0, 255, 136, 255])
    );
    assert_eq!(parse_color("transparent", Color::WHITE), Some(Color::TRANSPARENT));
    assert_eq!(parse_color("currentColor", Color::WHITE), Some(Color::WHITE));
    assert!(parse_color("rgb(100% 0% 50% / 0.5)", Color::BLACK).is_some());
    assert!(parse_color("hsl(240deg 100% 50%)", Color::BLACK).is_some());
    assert!(parse_color("oklab(0.7 0.1 -0.1)", Color::BLACK).is_some());
    assert!(parse_color("oklch(0.65 0.28 150)", Color::BLACK).is_some());
    assert!(parse_color("color(display-p3 1 0.2 0.1)", Color::BLACK).is_some());

    let short = interpolate_hue_deg(350.0, 10.0, 0.5, HueInterpolation::Shorter);
    let long = interpolate_hue_deg(350.0, 10.0, 0.5, HueInterpolation::Longer);
    assert!(short.abs() < 1.0 || (short - 360.0).abs() < 1.0);
    assert!((long - 180.0).abs() < 1.0);

    let inc = interpolate_hue_deg(10.0, 350.0, 0.5, HueInterpolation::Increasing);
    let dec = interpolate_hue_deg(10.0, 350.0, 0.5, HueInterpolation::Decreasing);
    assert!((inc - 180.0).abs() < 1.0);
    assert!(dec.abs() < 1.0 || (dec - 360.0).abs() < 1.0);

    let mixed_oklch = parse_color("color-mix(in oklch, #ff0000 50%, #0000ff 50%)", Color::BLACK);
    let mixed_srgb = parse_color("color-mix(in srgb, #ff0000 50%, #0000ff 50%)", Color::BLACK);
    let (Some(o), Some(s)) = (mixed_oklch, mixed_srgb) else {
        unreachable!("color-mix must succeed");
    };
    assert_ne!(o.to_rgba8_straight(), s.to_rgba8_straight());

    let scaled = parse_color("color-mix(in srgb, white 20%, black 20%)", Color::BLACK);
    assert!(scaled.is_some_and(|c| (c.a - 0.4).abs() < 0.02));
}

#[test]
fn tailwind_v4_2_neutral_palettes_and_var_cycle_guard() {
    for name in ["mauve", "olive", "mist", "taupe", "slate", "zinc", "blue"] {
        assert!(palette_color(name, 50).is_some(), "missing {name}-50");
        assert!(palette_color(name, 500).is_some(), "missing {name}-500");
        assert!(palette_color(name, 950).is_some(), "missing {name}-950");
    }
    let mauve_500 = palette_color("mauve", 500).map(Color::to_rgba8_straight);
    let olive_500 = palette_color("olive", 500).map(Color::to_rgba8_straight);
    let mist_500 = palette_color("mist", 500).map(Color::to_rgba8_straight);
    let taupe_500 = palette_color("taupe", 500).map(Color::to_rgba8_straight);
    assert_ne!(mauve_500, olive_500);
    assert_ne!(olive_500, mist_500);
    assert_ne!(mist_500, taupe_500);

    let mut vars = BTreeMap::new();
    vars.insert("--a".to_owned(), "var(--b)".to_owned());
    vars.insert("--b".to_owned(), "var(--a, #123456)".to_owned());
    assert_eq!(resolve_vars("var(--a)", &vars), "#123456");
    assert_eq!(resolve_vars("var(--missing, fallback)", &vars), "fallback");
}

#[test]
fn units_calc_and_clamp() {
    let ctx = UnitContext {
        root_font_size: 16.0,
        font_size: 20.0,
        viewport_width: 1000.0,
        viewport_height: 800.0,
        container_width: 500.0,
        container_height: 400.0,
    };
    assert_eq!(parse_length("2rem", ctx), Some(32.0));
    assert_eq!(parse_length("1.5em", ctx), Some(30.0));
    assert_eq!(parse_length("10dvw", ctx), Some(100.0));
    assert_eq!(parse_length("25dvh", ctx), Some(200.0));
    assert_eq!(parse_length("calc(100px + 2rem * 2)", ctx), Some(164.0));
    assert_eq!(parse_length("clamp(12px, 2dvw, 24px)", ctx), Some(20.0));
    assert_eq!(parse_length("min(50px, 3rem)", ctx), Some(48.0));
    assert_eq!(parse_length("max(10px, 2rem)", ctx), Some(32.0));
    assert_eq!(parse_length_or_pct("calc(100% - 2rem)", Some(400.0), ctx), Some(368.0));
    assert_eq!(parse_length("calc(10px / 0)", ctx), None);
    assert_eq!(parse_angle_deg("0.5turn"), Some(180.0));
    assert_eq!(parse_time_ms("0.25s"), Some(250.0));
}

#[test]
fn cascade_layers_important_property_keyframes_and_starting_style() {
    let css = r"
        @layer theme, base, components, utilities;
        @property --accent {
            syntax: '<color>';
            inherits: true;
            initial-value: #0ea5e9;
        }
        @keyframes fade-in {
            from { opacity: 0; }
            to { opacity: 1; }
        }
        @layer base {
            div { color: red; background-color: #111111 !important; }
        }
        @layer utilities {
            .card { color: blue; background-color: #ffffff !important; }
        }
        @starting-style {
            .card { opacity: 0; }
        }
    ";
    let sheet = must_parse(css);
    assert_eq!(sheet.properties.len(), 1);
    assert_eq!(sheet.properties[0].name, "--accent");
    assert_eq!(sheet.keyframes.len(), 1);
    assert_eq!(sheet.keyframes[0].stops.len(), 2);

    let mut elem = ElementState::with_tag("div");
    elem.classes.push("card".to_owned());
    let res = resolve_node_style(&sheet, &elem, None, &MediaEnv::default());
    // Later layer wins normal (`blue`), earlier layer wins `!important` (`#111111`).
    assert_eq!(res.style.text.color.to_rgba8_straight(), [0, 0, 255, 255]);
    assert_eq!(res.style.background.to_rgba8_straight(), [17, 17, 17, 255]);
    assert_eq!(res.starting_style.as_ref().map(|s| s.opacity), Some(0.0));
}

#[test]
fn variants_media_container_group_peer_and_dark_mode() {
    let css = r"
        @custom-variant dark (&:where(.dark, .dark *));
        @media (hover: hover) and (pointer: fine) {
            .btn:hover:focus { background-color: #2563eb; }
        }
        @container panel (height >= 400px) {
            .box { padding-block-start: 24px; }
        }
        .group:hover .label { opacity: 1; }
        .peer:checked ~ .hint { opacity: 0.5; }
        .dark\:panel { background-color: #0f172a; }
    ";
    let sheet = must_parse(css);
    let mut env = MediaEnv {
        hover: true,
        pointer: PointerKind::Fine,
        container_name: Some("panel".to_owned()),
        container_height: 480.0,
        ..MediaEnv::default()
    };

    let mut btn = ElementState::with_tag("button");
    btn.classes.push("btn".to_owned());
    btn.hover = true;
    btn.focus = true;
    let r = resolve_node_style(&sheet, &btn, None, &env);
    assert_eq!(r.style.background.to_rgba8_straight(), [37, 99, 235, 255]);

    env.hover = false;
    let r_no_hover = resolve_node_style(&sheet, &btn, None, &env);
    assert_eq!(r_no_hover.style.background, Color::TRANSPARENT);

    let mut label = ElementState::with_tag("span");
    label.classes.push("label".to_owned());
    let mut grp = ElementState::with_tag("div");
    grp.classes.push("group".to_owned());
    grp.hover = true;
    label.ancestors.push(grp);
    assert_eq!(resolve_node_style(&sheet, &label, None, &env).style.opacity, 1.0);

    let mut hint = ElementState::with_tag("span");
    hint.classes.push("hint".to_owned());
    let mut peer = ElementState::with_tag("input");
    peer.classes.push("peer".to_owned());
    peer.checked = true;
    hint.prev_siblings.push(peer);
    assert_eq!(resolve_node_style(&sheet, &hint, None, &env).style.opacity, 0.5);

    let mut bx = ElementState::with_tag("div");
    bx.classes.push("box".to_owned());
    assert_eq!(resolve_node_style(&sheet, &bx, None, &env).style.padding.top, 24.0);

    let mut dark_root = ElementState::with_tag("div");
    dark_root.classes.push("dark".to_owned());
    let mut panel = ElementState::with_tag("div");
    panel.classes.push("dark:panel".to_owned());
    panel.ancestors.push(dark_root);
    let dp = resolve_node_style(&sheet, &panel, None, &env);
    assert_eq!(dp.style.background.to_rgba8_straight(), [15, 23, 42, 255]);
}

#[test]
fn tailwind_v4_3_properties_and_unsupported_diagnostics() {
    let css = r#"
        .modern {
            inline-size: 200px;
            padding-block-start: 12px;
            inset-inline-start: 8px;
            scrollbar-width: thin;
            scrollbar-color: #64748b #0f172a;
            scrollbar-gutter: stable;
            zoom: 125%;
            tab-size: 4;
            overflow-wrap: anywhere;
            font-feature-settings: "tnum" 1, "liga" 0;
            text-shadow: 1px 2px 3px #000000;
            filter: blur(4px) drop-shadow(0 2px 6px var(--color-rose-500));
            backdrop-filter: blur(12px);
            background-image: linear-gradient(in oklch, #ff0000, #0000ff);
            mask-image: linear-gradient(to bottom, #000, transparent);
            bogus-prop: mystery;
        }
    "#;
    let sheet = must_parse(css);
    let mut elem = ElementState::with_tag("div");
    elem.classes.push("modern".to_owned());
    let res = resolve_node_style(&sheet, &elem, None, &MediaEnv::default());
    let st = &res.style;
    assert_eq!(st.width, Some(200.0));
    assert_eq!(st.padding.top, 12.0);
    assert_eq!(st.inset[3], Some(8.0));
    assert_eq!(st.scrollbar.width, ScrollbarWidth::Thin);
    assert!(st.scrollbar.gutter_stable);
    assert!(st.scrollbar.thumb_color.is_some());
    assert_eq!(st.zoom, 1.25);
    assert_eq!(st.text.tab_size, 4.0);
    assert_eq!(st.text.overflow_wrap, OverflowWrap::Anywhere);
    assert_eq!(st.text.features, vec![(*b"tnum", 1), (*b"liga", 0)]);
    assert_eq!(st.text.shadows.len(), 1);
    assert_eq!(st.blur, 4.0);
    assert_eq!(st.drop_shadows.len(), 1);
    assert_eq!(st.backdrop_blur, 12.0);
    assert!(matches!(st.mask, MaskSpec::LinearGradient(_)));
    assert!(matches!(
        st.gradients.first(),
        Some(crate::ir::Gradient::Linear {
            space: ColorSpace::Oklch,
            ..
        })
    ));
    assert!(
        res.diagnostics
            .iter()
            .any(|d| d.severity == DiagnosticSeverity::Unsupported && d.property == "bogus-prop")
    );
}
