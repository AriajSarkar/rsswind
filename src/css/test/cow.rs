//! Regression tests for copy-on-write custom property sharing, buffer reuse, and selector edges.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::sync::Arc;

use super::palette::resolve_vars_cow;
use super::*;

fn must_parse(css: &str) -> Stylesheet {
    match parse_stylesheet(css) {
        Ok(s) => s,
        Err(e) => unreachable!("expected valid CSS, got error: {e}"),
    }
}

#[test]
fn cow_resolution_shares_arc_until_custom_property_changes() {
    let css = r"
        :root { --accent: #38bdf8; --Accent: #f43f5e; --gap-sz: 8px; }
        .plain { padding: var(--gap-sz); color: var(--accent); }
        .same { --accent: #38bdf8; color: var(--Accent); }
        .override { --accent: #22c55e; color: var(--accent); }
    ";
    let sheet = must_parse(css);
    let index = RuleIndex::from_stylesheet(&sheet);
    let env = MediaEnv::default();
    let mut buf = Vec::new();

    let mut root = ElementState::with_tag("html");
    root.is_root = true;
    let root_res = resolve_node_style_cow(&sheet, &index, &root, None, None, &env, &mut buf);

    let mut plain = ElementState::with_tag("div");
    plain.classes.push("plain".to_owned());
    let plain_res = resolve_node_style_cow(
        &sheet,
        &index,
        &plain,
        Some(&root_res.style),
        Some(&root_res.custom_properties),
        &env,
        &mut buf,
    );
    assert!(Arc::ptr_eq(&root_res.custom_properties, &plain_res.custom_properties));
    assert_eq!(plain_res.style.padding.top, 8.0);
    assert_eq!(plain_res.style.text.color.to_rgba8_straight(), [0x38, 0xbd, 0xf8, 255]);

    // Re-declaring the exact same `--accent` value keeps the shared Arc; `--Accent` stays distinct.
    let mut same = ElementState::with_tag("div");
    same.classes.push("same".to_owned());
    let same_res = resolve_node_style_cow(
        &sheet,
        &index,
        &same,
        Some(&root_res.style),
        Some(&root_res.custom_properties),
        &env,
        &mut buf,
    );
    assert!(Arc::ptr_eq(&root_res.custom_properties, &same_res.custom_properties));
    assert_eq!(same_res.style.text.color.to_rgba8_straight(), [0xf4, 0x3f, 0x5e, 255]);

    // Overriding `--accent` copies on write without mutating the parent Arc.
    let mut ov = ElementState::with_tag("div");
    ov.classes.push("override".to_owned());
    let mut ov_res = resolve_node_style_cow(
        &sheet,
        &index,
        &ov,
        Some(&root_res.style),
        Some(&root_res.custom_properties),
        &env,
        &mut buf,
    );
    assert!(!Arc::ptr_eq(&root_res.custom_properties, &ov_res.custom_properties));
    assert_eq!(root_res.custom_properties.get("--accent").map(String::as_str), Some("#38bdf8"));
    assert_eq!(ov_res.style.text.color.to_rgba8_straight(), [0x22, 0xc5, 0x5e, 255]);

    // Inline declaration with no `--*` keeps Arc intact.
    let before = Arc::clone(&ov_res.custom_properties);
    apply_inline_declarations_cow(
        &mut ov_res,
        &[Declaration {
            property: "opacity".to_owned(),
            value: "0.5".to_owned(),
            important: false,
        }],
        &env,
        false,
    );
    assert!(Arc::ptr_eq(&before, &ov_res.custom_properties));
    assert!((ov_res.style.opacity - 0.5).abs() < 0.01);
}

#[test]
fn resolve_vars_cow_borrows_without_var_and_matches_indexed_selectors() {
    let vars = BTreeMap::from([("--x".to_owned(), "var(--y)".to_owned())]);
    assert!(matches!(resolve_vars_cow("12px solid red", &vars), Cow::Borrowed("12px solid red")));
    assert_eq!(resolve_vars_cow("var(--x, fallback)", &vars), "");

    let css = r#"
        @custom-variant dark (&:where(.dark, .dark *));
        [data-theme="dark"] .card:not(.disabled) { opacity: 0.9; }
        .dark\:chip:hover { opacity: 0.7; }
        DIV.upper { opacity: 0.6; }
    "#;
    let sheet = must_parse(css);
    let index = RuleIndex::from_stylesheet(&sheet);
    let env = MediaEnv::default();
    let mut buf = Vec::new();

    let mut anc = ElementState::with_tag("html");
    anc.attrs.insert("data-theme".to_owned(), "dark".to_owned());
    let mut card = ElementState::with_tag("div");
    card.classes.push("card".to_owned());
    card.ancestors.push(anc);
    let r = resolve_node_style_cow(&sheet, &index, &card, None, None, &env, &mut buf);
    assert!((r.style.opacity - 0.9).abs() < 0.01);

    let mut upper = ElementState::with_tag("DIV");
    upper.classes.push("upper".to_owned());
    let ru = resolve_node_style_cow(&sheet, &index, &upper, None, None, &env, &mut buf);
    assert!((ru.style.opacity - 0.6).abs() < 0.01);
}
