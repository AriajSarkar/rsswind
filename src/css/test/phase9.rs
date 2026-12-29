//! Phase 9 hardcore CSS tests: fuzz/malformed inputs, interner cap, delta `RuleIndex`, `ThemeSheet` DX.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Instant;

use crate::css::{
    CssInterner, ElementState, MAX_INTERNED_ATOMS, MAX_THEME_OVERRIDES, MediaEnv, RuleIndex,
    ThemeSheet, UnitContext, build_theme_map_arc, default_theme_value, expand_class_delta,
    expand_utility_class, match_selector_list, parse_color, parse_length, parse_stylesheet,
    resolve_node_style_cow, resolve_vars, shared_default_theme_tokens,
};
use crate::ir::Color;
use crate::tw::{TwPalette, cx};

#[test]
fn shared_defaults_reuse_arc_and_direct_palette_lookup_avoids_churn() {
    let a = shared_default_theme_tokens();
    let b = shared_default_theme_tokens();
    assert!(Arc::ptr_eq(&a, &b));
    let Ok(empty) = parse_stylesheet(".box { padding: 8px; }") else {
        assert_eq!("parse failed", "");
        return;
    };
    let idx = RuleIndex::from_stylesheet(&empty);
    assert!(Arc::ptr_eq(&a, &build_theme_map_arc(&empty)));
    assert!(Arc::ptr_eq(&a, &idx.theme_vars));
    assert!(default_theme_value("--color-blue-500").is_some());
    assert!(TwPalette::Blue.color(500).is_some());
    assert_eq!(TwPalette::Emerald.bg(400), "bg-emerald-400");
    assert_eq!(cx(&["flex", " ", "gap-2", "", "p-4"]), "flex gap-2 p-4");
}

#[test]
fn interner_enforces_atom_cap_and_falls_back_cleanly() {
    let mut interner = CssInterner::new();
    for i in 0..MAX_INTERNED_ATOMS {
        let tok = format!("c{i}");
        let atom = interner.intern(&tok);
        assert!(atom.is_some());
    }
    assert_eq!(interner.len(), MAX_INTERNED_ATOMS);
    // Existing atom still resolves after saturation.
    let existing = interner.intern("c42");
    assert!(existing.is_some());
    assert_eq!(existing.and_then(|a| interner.resolve(a)), Some("c42"));
    // New atom past cap returns None instead of growing unboundedly.
    assert!(interner.intern("overflow-atom").is_none());
    assert_eq!(interner.len(), MAX_INTERNED_ATOMS);
    interner.clear();
    assert!(interner.is_empty());
    assert_eq!(interner.byte_count(), 0);
}

#[test]
fn incremental_rule_index_delta_matches_full_rebuild_and_flags_compaction() {
    let Ok(base) = parse_stylesheet(".card { padding: 4px; color: #ffffff; }") else {
        assert_eq!("parse base failed", "");
        return;
    };
    let mut inc_sheet = base.clone();
    let mut inc_idx = RuleIndex::from_stylesheet(&inc_sheet);
    let batches: [&[&str]; 3] = [
        &["flex", "gap-2", "p-4"],
        &["bg-blue-500", "text-white", "rounded-lg"],
        &["hover:bg-blue-600", "opacity-50", "unknown-class-xyz"],
    ];
    let mut unexpanded_all = Vec::new();
    let mut saw_compact = false;
    for batch in batches {
        let delta = expand_class_delta(batch);
        unexpanded_all.extend(delta.unexpanded);
        if inc_idx.append_rules(&mut inc_sheet, delta.rules) {
            saw_compact = true;
        }
    }
    assert!(saw_compact);
    assert_eq!(unexpanded_all, vec!["unknown-class-xyz"]);
    let full_idx = RuleIndex::from_stylesheet(&inc_sheet);
    let env = MediaEnv::default();
    let mut el = ElementState::with_tag("div");
    el.classes.extend(
        ["card", "flex", "p-4", "bg-blue-500", "opacity-50", "rounded-lg"]
            .iter()
            .map(|s| (*s).to_owned()),
    );
    let (mut b1, mut b2) = (Vec::new(), Vec::new());
    let r_inc = resolve_node_style_cow(&inc_sheet, &inc_idx, &el, None, None, &env, &mut b1);
    let r_full = resolve_node_style_cow(&inc_sheet, &full_idx, &el, None, None, &env, &mut b2);
    assert_eq!(r_inc.style, r_full.style);
}

#[test]
fn theme_sheet_safelist_source_dir_and_fast_override_tokens() {
    let tmp = std::env::temp_dir().join("rsswind_p9_source_scan");
    let _ = std::fs::remove_dir_all(&tmp);
    let _ = std::fs::create_dir_all(&tmp);
    let sample = tmp.join("sample.rs");
    let _ = std::fs::write(&sample, r#"let cls = "flex items-center gap-3 bogus-nope";"#);

    let mut theme = ThemeSheet::new()
        .color("accent", "#3b82f6")
        .safelist(&["rounded-xl", "shadow-md"]);
    if let Ok(scanned) = theme.clone().source_dir(&tmp) {
        theme = scanned;
    }
    let _ = std::fs::remove_dir_all(&tmp);
    let css = theme.to_css_for_classes(&[]);
    assert!(css.contains(".rounded-xl"));
    assert!(css.contains(".shadow-md"));
    assert!(css.contains(".flex"));
    assert!(css.contains(".items-center"));
    assert!(!css.contains(".bogus-nope"));

    let Ok(mut sheet) = theme.compile_classes(&["bg-(--color-accent)"]) else {
        assert_eq!("compile failed", "");
        return;
    };
    let mut idx = RuleIndex::from_stylesheet(&sheet);
    let t0 = Instant::now();
    let switched = theme.override_tokens([("--color-accent", "#ef4444")]);
    switched.apply_token_overrides(&mut sheet, &mut idx);
    assert!(t0.elapsed().as_secs_f32() < 0.05);
    assert_eq!(idx.theme_vars.get("--color-accent").map(String::as_str), Some("#ef4444"));

    // Cap enforcement on override_tokens.
    let mut big = ThemeSheet::new();
    for i in 0..(MAX_THEME_OVERRIDES + 64) {
        big = big.override_tokens([(format!("--t{i}").as_str(), "1")]);
    }
    assert!(big.to_css_for_classes(&[]).matches("--t").count() <= MAX_THEME_OVERRIDES);
}

#[test]
fn fuzz_malformed_css_selectors_colors_units_and_var_cycles_never_panic() {
    let bad_css = [
        "",
        "{{{}}}",
        "@media (",
        ":root { --a: var(--b); --b: var(--a); }",
        ".x { width: calc(1 + (2 * (3 / 0))); color: color-mix(in oklch, ); }",
        ".y::before::after:::bad { border: 9999999999999px solid #zzz; }",
        "div:not(:is(:where(:has()))):nth-child(0n+0) { margin: auto auto auto auto auto; }",
    ];
    for input in bad_css {
        let _ = parse_stylesheet(input);
    }
    let bad_sels = [":has(.a", "div[a=\"unterminated", ">>>", "((( )))", "\\\\"];
    let el = ElementState::with_tag("div");
    for sel in bad_sels {
        let _ = match_selector_list(sel, &el, &[]);
    }
    let bad_colors = ["oklch(NaN inf -1)", "rgb(/// )", "color-mix(", "hwb(999999deg 200% -50%)"];
    for col in bad_colors {
        let _ = parse_color(col, Color::BLACK);
    }
    let bad_lens = ["calc(((())))", "1e38px", "NaNrem", "infvw", ""];
    for len in bad_lens {
        let _ = parse_length(len, UnitContext::default());
    }
    let mut cycle = BTreeMap::new();
    cycle.insert("--a".to_owned(), "var(--b)".to_owned());
    cycle.insert("--b".to_owned(), "var(--a, #fff)".to_owned());
    let resolved = resolve_vars("var(--a)", &cycle);
    assert!(resolved.len() < 64);
    assert!(expand_utility_class("hover:not-a-real-variant:p-4").is_none());
}
