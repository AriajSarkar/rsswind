//! Unit tests for custom property inheritance, selector specificity, `%`, borders, and TW v4 parity.

use crate::ir::{LineStyle, ObjectFit, TextAlign, TextOverflow, WhiteSpace};

use super::*;

fn must_parse(css: &str) -> Stylesheet {
    match parse_stylesheet(css) {
        Ok(s) => s,
        Err(e) => unreachable!("expected valid CSS, got error: {e}"),
    }
}

#[test]
fn custom_properties_inherit_override_and_resolve_in_calc() {
    let css = r#"
        :root, [data-grid="normal"] {
            --wtm-grid-fs: 12.5px;
            --wtm-ink: #f3f4f6;
        }
        [data-grid="compact"] {
            --wtm-grid-fs: 11.5px;
        }
        .wtm-grid-subrow {
            font-size: calc(var(--wtm-grid-fs) - 0.5px);
            color: var(--wtm-ink);
        }
    "#;
    let sheet = must_parse(css);
    let env = MediaEnv::default();

    let mut root = ElementState::with_tag("html");
    root.is_root = true;
    root.attrs.insert("data-grid".to_owned(), "compact".to_owned());
    let root_res = resolve_node_style_with_vars(&sheet, &root, None, None, &env);
    assert_eq!(root_res.custom_properties.get("--wtm-grid-fs").map(String::as_str), Some("11.5px"));

    let mut child = ElementState::with_tag("tr");
    child.classes.push("wtm-grid-subrow".to_owned());
    child.ancestors.push(root);
    let child_res = resolve_node_style_with_vars(
        &sheet,
        &child,
        Some(&root_res.style),
        Some(&root_res.custom_properties),
        &env,
    );
    assert!((child_res.style.text.font_size - 11.0).abs() < 0.01);
    assert_eq!(child_res.style.text.color.to_rgba8_straight(), [243, 244, 246, 255]);
    assert!(child_res.diagnostics.is_empty(), "{:?}", child_res.diagnostics);
}

#[test]
fn where_stays_zero_specificity_and_not_takes_highest_arg() {
    let css = r"
        @custom-variant dark (&:where(.dark, .dark *));
        div:where(#hero, .a .b, [data-x]) { opacity: 0.2; }
        p { opacity: 0.3; }
        div:not(#never, .nope) { color: #ff0000; }
        .c.d.e { color: #00ff00; }
        .dark\:box:where(div, #id .nested) { opacity: 0.8; }
    ";
    let sheet = must_parse(css);
    let env = MediaEnv::default();

    let mut div_elem = ElementState::with_tag("div");
    div_elem.classes.extend(["c".to_owned(), "d".to_owned(), "e".to_owned()]);
    div_elem.attrs.insert("data-x".to_owned(), "1".to_owned());
    let res = resolve_node_style(&sheet, &div_elem, None, &env);
    // `:where(#hero, .a .b, [data-x])` contributes (0,0,0), so total is (0,0,1).
    assert_eq!(
        res.winners.get("opacity").map(|w| w.specificity),
        Some(Specificity {
            ids: 0,
            classes: 0,
            elements: 1
        })
    );
    // `:not(#never, .nope)` contributes highest arg (1,0,0), so `div:not(...)` beats `.c.d.e` (0,3,0)!
    assert_eq!(
        res.winners.get("color").map(|w| w.specificity),
        Some(Specificity {
            ids: 1,
            classes: 0,
            elements: 1
        })
    );
    assert_eq!(res.style.text.color.to_rgba8_straight(), [255, 0, 0, 255]);

    let mut dark_root = ElementState::with_tag("div");
    dark_root.classes.push("dark".to_owned());
    let mut box_elem = ElementState::with_tag("div");
    box_elem.classes.push("dark:box".to_owned());
    box_elem.ancestors.push(dark_root);
    let b_res = resolve_node_style(&sheet, &box_elem, None, &env);
    assert_eq!(
        b_res.winners.get("opacity").map(|w| w.specificity),
        Some(Specificity {
            ids: 0,
            classes: 1,
            elements: 0
        })
    );
}

#[test]
fn percentages_and_border_sides_preserve_color_regardless_of_order() {
    let classes = [
        "w-full",
        "h-full",
        "min-w-0",
        "max-w-[44vw]",
        "top-1/2",
        "border-t",
        "border-(--wtm-border-subtle)",
        "border-b",
        "border-b-(--wtm-accent)",
    ];
    let mut css = String::from(":root { --wtm-border-subtle: #334455; --wtm-accent: #60cdff; }\n");
    css.push_str(&expand_class_list(&classes));
    let sheet = must_parse(&css);
    let env = MediaEnv::default();
    let mut root = ElementState::with_tag("html");
    root.is_root = true;
    let root_res = resolve_node_style_with_vars(&sheet, &root, None, None, &env);
    let mut elem = ElementState::with_tag("div");
    elem.classes = classes.iter().map(|s| (*s).to_owned()).collect();
    elem.ancestors.push(root);
    let res = resolve_node_style_with_vars(
        &sheet,
        &elem,
        Some(&root_res.style),
        Some(&root_res.custom_properties),
        &env,
    );
    assert!(res.diagnostics.is_empty(), "{:?}", res.diagnostics);
    assert_eq!(res.style.width_pct, Some(1.0));
    assert_eq!(res.style.height_pct, Some(1.0));
    assert_eq!(res.style.min_width, Some(0.0));
    assert!((res.style.max_width.unwrap_or(0.0) - 563.2).abs() < 0.2);
    assert_eq!(res.style.inset_pct[0], Some(0.5));
    assert_eq!(res.style.borders.top.width, 1.0);
    assert_eq!(res.style.borders.top.style, LineStyle::Solid);
    assert_eq!(res.style.borders.top.color.to_rgba8_straight(), [0x33, 0x44, 0x55, 255]);
    assert_eq!(res.style.borders.bottom.color.to_rgba8_straight(), [0x60, 0xcd, 0xff, 255]);

    // Unset border color defaults to currentColor.
    let unset_css = format!("div {{ color: #aa2244; }}\n{}", expand_class_list(&["border-l"]));
    let unset_sheet = must_parse(&unset_css);
    let mut el2 = ElementState::with_tag("div");
    el2.classes.push("border-l".to_owned());
    let r2 = resolve_node_style(&unset_sheet, &el2, None, &MediaEnv::default());
    assert_eq!(r2.style.borders.left.color.to_rgba8_straight(), [0xaa, 0x22, 0x44, 255]);
}

#[test]
fn tailwind_v4_vars_fractions_taskmgr_utilities_and_index_css() {
    let vars_css = expand_class_list(&[
        "bg-(--foo)",
        "bg-(--foo)/50",
        "text-(--foo)",
        "border-(--foo)",
        "border-t-(--foo)",
        "border-b-(--foo)",
        "border-l-(--foo)",
        "border-r-(--foo)",
        "outline-(--foo)",
        "ring-(--foo)",
        "fill-(--foo)",
    ]);
    assert!(vars_css.contains("background-color: var(--foo);"));
    assert!(vars_css.contains("color-mix(in oklab, var(--foo) 50%, transparent)"));
    assert!(vars_css.contains("border-top-color: var(--foo);"));
    assert!(vars_css.contains("border-bottom-color: var(--foo);"));
    assert!(vars_css.contains("border-left-color: var(--foo);"));
    assert!(vars_css.contains("border-right-color: var(--foo);"));
    assert!(vars_css.contains("outline-color: var(--foo);"));
    assert!(vars_css.contains("--tw-ring-color: var(--foo);"));
    assert!(vars_css.contains("fill: var(--foo);"));

    for (cls, expected) in [
        ("w-13.5", "width: 54px;"),
        ("w-9.5", "width: 38px;"),
        ("h-9.5", "height: 38px;"),
        ("h-7.5", "height: 30px;"),
        ("h-5.5", "height: 22px;"),
        ("w-0.75", "width: 3px;"),
        ("pl-8.5", "padding-left: 34px;"),
        ("w-100", "width: 400px;"),
        ("w-18", "width: 72px;"),
        ("w-16", "width: 64px;"),
        ("w-15", "width: 60px;"),
        ("w-44", "width: 176px;"),
        ("-translate-y-1/2", "transform: translateY(-50%);"),
        ("rotate-90", "transform: rotate(90deg);"),
        ("scale-y-50", "transform: scaleY(0.5);"),
        ("scale-105", "transform: scale(1.05);"),
        ("active:scale-[0.97]", "transform: scale(0.97);"),
        ("truncate", "overflow: hidden; text-overflow: ellipsis; white-space: nowrap;"),
        ("whitespace-nowrap", "white-space: nowrap;"),
        ("whitespace-pre", "white-space: pre;"),
        ("text-ellipsis", "text-overflow: ellipsis;"),
        ("text-left", "text-align: left;"),
        ("text-center", "text-align: center;"),
        ("text-right", "text-align: right;"),
        ("select-none", "user-select: none;"),
        ("pointer-events-none", "pointer-events: none;"),
        ("object-contain", "object-fit: contain;"),
        ("rounded-xs", "border-radius: var(--radius-xs);"),
        ("border-collapse", "border-collapse: collapse;"),
        ("table-fixed", "table-layout: fixed;"),
        ("sticky", "position: sticky;"),
        ("@container", "container-type: inline-size;"),
        ("@xl:table-cell", "display: table-cell;"),
        ("hover:bg-rose-600", "background-color: var(--color-rose-600);"),
        ("disabled:opacity-40", "opacity: 0.4;"),
        ("disabled:cursor-not-allowed", "cursor: not-allowed;"),
        ("focus:outline-none", "outline: none;"),
    ] {
        let rule = expand_utility_class(cls);
        assert_eq!(rule.as_ref().map(|r| r.declarations.as_str()), Some(expected), "class: {cls}");
    }

    let container_rule = expand_utility_class("@xl:table-cell");
    assert_eq!(container_rule.and_then(|r| r.container).as_deref(), Some("(min-width: 36rem)"));
}

#[test]
fn parses_real_index_css_and_applies_rules() {
    let index_css = r#"
        @import "tailwindcss";
        :root, [data-theme="dark"] { color-scheme: dark; --wtm-mica: #18191c; --wtm-ink: #f3f4f6; }
        [data-theme="light"] { color-scheme: light; --wtm-mica: #f3f4f6; }
        :root, [data-grid="normal"] { --wtm-grid-fs: 12.5px; }
        [data-grid="compact"] { --wtm-grid-fs: 11.5px; }
        [data-grid="comfortable"] { --wtm-grid-fs: 13.5px; }
        html, body, #root { height: 100%; font-family: "Selawik", "Segoe UI", system-ui, sans-serif; -webkit-font-smoothing: antialiased; user-select: none; }
        @keyframes wtm-pop-in { from { opacity: 0; transform: scale(0.96) translate3d(0, -4px, 0); } to { opacity: 1; transform: scale(1) translate3d(0, 0, 0); } }
        .wtm-num { font-variant-numeric: tabular-nums; }
        .wtm-grid-subrow { font-size: calc(var(--wtm-grid-fs) - 0.5px); }
        .wtm-scroll::-webkit-scrollbar { width: 6px; height: 6px; }
        .wtm-scroll::-webkit-scrollbar-thumb:hover { background: rgba(148, 163, 184, 0.55); }
    "#;
    let combined = format!(
        "{index_css}\n{}",
        expand_class_list(&[
            "truncate",
            "whitespace-nowrap",
            "text-right",
            "object-contain",
            "-translate-y-1/2",
            "pointer-events-none",
            "select-none",
            "border-collapse",
            "table-fixed",
            "@container",
            "@lg:table-cell",
            "align-bottom",
            "leading-none",
            "tracking-tight",
        ])
    );
    let sheet = must_parse(&combined);
    assert_eq!(sheet.keyframes.len(), 1);
    let mut el = ElementState::with_tag("html");
    el.classes = vec![
        "truncate",
        "text-right",
        "object-contain",
        "-translate-y-1/2",
        "pointer-events-none",
        "select-none",
        "border-collapse",
        "table-fixed",
        "@container",
        "align-bottom",
        "leading-none",
        "tracking-tight",
        "wtm-num",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    let res = resolve_node_style(&sheet, &el, None, &MediaEnv::default());
    assert!(res.diagnostics.is_empty(), "{:?}", res.diagnostics);
    assert_eq!(res.style.text.white_space, WhiteSpace::Nowrap);
    assert_eq!(res.style.text.text_overflow, TextOverflow::Ellipsis);
    assert_eq!(res.style.text.text_align, TextAlign::Right);
    assert_eq!(res.style.object_fit, ObjectFit::Contain);
    assert_eq!(res.style.transform.translate_y_pct, -0.5);
    assert!(res.style.pointer_events_none);
    assert!(res.style.user_select_none);
    assert!(res.style.text.features.iter().any(|(t, v)| t == b"tnum" && *v == 1));
    assert!(res.style.text.font_family.as_deref().is_some_and(|f| f.contains("Selawik")));
}
