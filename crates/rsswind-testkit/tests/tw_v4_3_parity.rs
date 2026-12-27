#![deny(unsafe_code)]

use std::collections::BTreeMap;
use std::error::Error;

use rsswind::css::{
    ElementState, MediaEnv, PointerKind, build_theme_map, match_selector_list, matches_media,
    palette_color, parse_stylesheet, resolve_node_style,
};
use rsswind::ir::{DiagnosticSeverity, MaskSpec, ScrollbarWidth};
use rsswind::ui::{button, compute_group_peer_states, div};

fn elem(tag: &str, classes: &[&str]) -> ElementState {
    ElementState {
        tag: tag.to_owned(),
        classes: classes.iter().map(|s| (*s).to_owned()).collect(),
        ..ElementState::default()
    }
}

#[test]
fn theme_and_tw_v4_2_palettes_resolve() -> Result<(), Box<dyn Error>> {
    for family in ["mauve", "olive", "mist", "taupe", "slate", "blue", "emerald", "rose"] {
        assert!(palette_color(family, 500).is_some(), "missing palette {family}-500");
    }
    let css = r"
        @theme {
            --color-brand: oklch(0.62 0.21 255);
            --color-soft: color-mix(in oklch, var(--color-brand) 50%, white);
        }
        @property --ring-size {
            syntax: '<length>';
            inherits: false;
            initial-value: 3px;
        }
        .swatch {
            background-color: var(--color-soft);
        }
    ";
    let sheet = parse_stylesheet(css)?;
    let theme = build_theme_map(&sheet);
    assert_eq!(theme.get("--ring-size").map(String::as_str), Some("3px"));
    assert!(theme.contains_key("--color-mauve-500"));
    assert!(theme.contains_key("--color-olive-500"));
    assert!(theme.contains_key("--color-mist-500"));
    assert!(theme.contains_key("--color-taupe-500"));

    let resolved =
        resolve_node_style(&sheet, &elem("div", &["swatch"]), None, &MediaEnv::default());
    assert!(resolved.style.background.a > 0.99);
    assert!(resolved.style.background.b > resolved.style.background.r);
    Ok(())
}

#[test]
fn cascade_layers_and_important_precedence() -> Result<(), Box<dyn Error>> {
    let css = r"
        @layer base, utilities;
        @layer base {
            .btn {
                padding: 4px;
                opacity: 0.4 !important;
            }
        }
        @layer utilities {
            .btn {
                padding: 12px;
                opacity: 0.9 !important;
            }
        }
        .btn {
            padding: 20px;
        }
    ";
    let sheet = parse_stylesheet(css)?;
    let resolved =
        resolve_node_style(&sheet, &elem("button", &["btn"]), None, &MediaEnv::default());
    // Normal: unlayered beats utilities beats base.
    assert!((resolved.style.padding.top - 20.0).abs() < 0.01);
    // Important: earlier layer (base) beats later layer (utilities).
    assert!((resolved.style.opacity - 0.4).abs() < 0.01);
    Ok(())
}

#[test]
fn v4_1_to_v4_3_effects_logical_props_and_typography() -> Result<(), Box<dyn Error>> {
    let css = r#"
        .card {
            inline-size: 240px;
            block-size: 120px;
            padding-inline-start: 16px;
            margin-inline-end: 8px;
            border-inline-start: 2px solid oklch(0.6 0.2 250);
            inset-inline-start: 6px;
            text-shadow: 1px 2px 3px rgba(0, 0, 0, 0.5);
            filter: drop-shadow(2px 4px 6px oklch(0.65 0.22 20));
            mask-image: linear-gradient(to right, black 0%, transparent 100%);
            font-feature-settings: "tnum" 1, "liga" 0;
            scrollbar-width: thin;
            scrollbar-color: oklch(0.5 0.02 250) transparent;
            scrollbar-gutter: stable;
            zoom: 125%;
            tab-size: 4;
        }
    "#;
    let sheet = parse_stylesheet(css)?;
    let env = MediaEnv::default();

    let ltr = resolve_node_style(&sheet, &elem("div", &["card"]), None, &env);
    let s = &ltr.style;
    assert_eq!(s.width, Some(240.0));
    assert_eq!(s.height, Some(120.0));
    assert!((s.padding.left - 16.0).abs() < 0.01);
    assert!((s.margin.right - 8.0).abs() < 0.01);
    assert!((s.borders.left.width - 2.0).abs() < 0.01);
    assert_eq!(s.inset[3], Some(6.0));
    assert_eq!(s.text.shadows.len(), 1);
    assert_eq!(s.drop_shadows.len(), 1);
    assert!(s.drop_shadows[0].color.r > s.drop_shadows[0].color.b);
    assert!(matches!(s.mask, MaskSpec::LinearGradient(_)));
    assert_eq!(s.text.features, vec![(*b"tnum", 1), (*b"liga", 0)]);
    assert_eq!(s.scrollbar.width, ScrollbarWidth::Thin);
    assert!(s.scrollbar.gutter_stable);
    assert!((s.zoom - 1.25).abs() < 0.001);
    assert!((s.text.tab_size - 4.0).abs() < 0.001);

    let mut rtl_elem = elem("div", &["card"]);
    rtl_elem.is_rtl = true;
    let rtl = resolve_node_style(&sheet, &rtl_elem, None, &env);
    assert!((rtl.style.padding.right - 16.0).abs() < 0.01);
    assert!((rtl.style.margin.left - 8.0).abs() < 0.01);
    assert!((rtl.style.borders.right.width - 2.0).abs() < 0.01);
    assert_eq!(rtl.style.inset[1], Some(6.0));
    Ok(())
}

#[test]
fn container_size_hover_focus_group_peer_and_media_hover() -> Result<(), Box<dyn Error>> {
    let css = r"
        @container (min-block-size: 200px) {
            .panel { padding: 24px; }
        }
        @media (hover: hover) {
            .interactive:hover:focus { opacity: 0.8; }
        }
        .group:hover .group-label { opacity: 0.6; }
        .peer:checked ~ .peer-badge { opacity: 0.5; }
    ";
    let sheet = parse_stylesheet(css)?;

    let tall_env = MediaEnv {
        container_height: 260.0,
        hover: true,
        pointer: PointerKind::Fine,
        ..MediaEnv::default()
    };
    let short_env = MediaEnv {
        container_height: 120.0,
        hover: false,
        pointer: PointerKind::Coarse,
        ..MediaEnv::default()
    };
    assert!(matches_media("(hover: hover)", &tall_env));
    assert!(!matches_media("(hover: hover)", &short_env));

    let p_tall = resolve_node_style(&sheet, &elem("div", &["panel"]), None, &tall_env);
    let p_short = resolve_node_style(&sheet, &elem("div", &["panel"]), None, &short_env);
    assert!((p_tall.style.padding.top - 24.0).abs() < 0.01);
    assert!((p_short.style.padding.top - 0.0).abs() < 0.01);

    let mut both = elem("button", &["interactive"]);
    both.hover = true;
    both.focus = true;
    let r_on = resolve_node_style(&sheet, &both, None, &tall_env);
    let r_off = resolve_node_style(&sheet, &both, None, &short_env);
    assert!((r_on.style.opacity - 0.8).abs() < 0.01);
    assert!((r_off.style.opacity - 1.0).abs() < 0.01);

    let mut grp = elem("div", &["group"]);
    grp.hover = true;
    let mut g_child = elem("span", &["group-label"]);
    g_child.ancestors.push(grp);
    assert!(match_selector_list(".group:hover .group-label", &g_child, &[]).is_some());
    assert!(
        (resolve_node_style(&sheet, &g_child, None, &tall_env).style.opacity - 0.6).abs() < 0.01
    );

    let mut peer = elem("input", &["peer"]);
    peer.checked = true;
    let mut p_sib = elem("span", &["peer-badge"]);
    p_sib.prev_siblings.push(peer);
    assert!((resolve_node_style(&sheet, &p_sib, None, &tall_env).style.opacity - 0.5).abs() < 0.01);

    let mut root = div()
        .class("group")
        .child(button("p").class("peer").checked(true))
        .child(div().class("child"));
    let mut next = 0_u64;
    root.assign_stable_ids(&mut next);
    let mut states = std::collections::HashMap::new();
    compute_group_peer_states(&root, &mut states);
    let child_id = root.children[1].node_id;
    assert!(states.get(&child_id).is_some_and(|st| st.peer_checked));
    Ok(())
}

#[test]
fn unsupported_properties_emit_explicit_diagnostics() -> Result<(), Box<dyn Error>> {
    let css = r"
        .weird {
            unknown-fancy-prop: rainbow;
            filter: sepia(50%);
            writing-mode: vertical-rl;
            color: oklch(0.7 0.15 240);
        }
    ";
    let sheet = parse_stylesheet(css)?;
    let mut e = elem("div", &["weird"]);
    e.attrs = BTreeMap::new();
    let resolved = resolve_node_style(&sheet, &e, None, &MediaEnv::default());
    assert!((resolved.style.filters.sepia - 0.5).abs() < 1e-4);
    assert!(resolved.diagnostics.len() >= 2);
    assert!(
        resolved
            .diagnostics
            .iter()
            .all(|d| d.severity == DiagnosticSeverity::Unsupported)
    );
    Ok(())
}
