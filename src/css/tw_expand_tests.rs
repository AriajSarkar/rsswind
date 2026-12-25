use crate::css::{ElementState, MediaEnv, ThemeSheet, expand_utility_class, resolve_node_style};
use crate::ir::DisplayMode;
use crate::tw::{button, div, p, text};

#[test]
fn expands_layout_spacing_logical_and_v4_3_utilities() {
    let flex = expand_utility_class("flex");
    assert_eq!(flex.map(|r| r.declarations).as_deref(), Some("display: flex;"));

    let pbs = expand_utility_class("pbs-3");
    assert_eq!(pbs.map(|r| r.declarations).as_deref(), Some("padding-block-start: 12px;"));

    let arb = expand_utility_class("p-[13px]");
    assert_eq!(arb.map(|r| r.declarations).as_deref(), Some("padding: 13px;"));

    let scrollbar = expand_utility_class("scrollbar-thin");
    assert_eq!(scrollbar.map(|r| r.declarations).as_deref(), Some("scrollbar-width: thin;"));

    let zoom = expand_utility_class("zoom-125");
    assert_eq!(zoom.map(|r| r.declarations).as_deref(), Some("zoom: 125%;"));

    let tab = expand_utility_class("tab-4");
    assert_eq!(tab.map(|r| r.declarations).as_deref(), Some("tab-size: 4;"));
}

#[test]
fn expands_opacity_modifier_palette_and_variants() {
    let rule = expand_utility_class("hover:focus-visible:bg-blue-500/50");
    let Some(rule) = rule else {
        unreachable!("expected expanded rule");
    };
    assert!(rule.selector.ends_with(":hover:focus-visible"));
    assert!(
        rule.declarations
            .contains("color-mix(in oklab, var(--color-blue-500) 50%, transparent)")
    );

    let dark = expand_utility_class("dark:bg-mauve-900");
    let Some(dark) = dark else {
        unreachable!("expected dark rule");
    };
    assert_eq!(dark.media.as_deref(), Some("(prefers-color-scheme: dark)"));
    assert!(dark.declarations.contains("var(--color-mauve-900)"));

    let grp = expand_utility_class("group-hover:text-white");
    let Some(grp) = grp else {
        unreachable!("expected group-hover rule");
    };
    assert!(grp.selector.starts_with(".group:hover "));
}

#[test]
fn theme_sheet_compiles_tree_with_nested_button_and_scoped_utility_hover() {
    let theme = ThemeSheet::new()
        .color("surface", "oklch(0.18 0.015 260)")
        .color("brand", "oklch(0.64 0.21 255)")
        .radius("card", "14px")
        .utility(
            "btn-primary",
            "px-4 py-2 rounded-full bg-brand text-white hover:bg-blue-500 cursor-pointer",
        );

    let root = div("flex items-center gap-3 p-4 rounded-card bg-surface")
        .child(text("System Updates", "text-white text-sm"))
        .child(button("Pause", "btn-primary").child(p("Hi", "text-xs text-blue-100")));

    assert_eq!(root.children[1].text.as_deref(), Some("Pause"));
    assert_eq!(root.children[1].children.len(), 1);
    assert_eq!(root.children[1].children[0].text.as_deref(), Some("Hi"));

    let sheet = match theme.compile_for_tree(&root) {
        Ok(s) => s,
        Err(err) => unreachable!("theme sheet should compile cleanly: {err}"),
    };
    let env = MediaEnv::default();

    let mut root_elem = ElementState::with_tag("div");
    root_elem.classes = root.classes.clone();
    let root_style = resolve_node_style(&sheet, &root_elem, None, &env);
    assert_eq!(root_style.style.display, DisplayMode::Flex);
    assert!((root_style.style.padding.top - 16.0).abs() < 0.01);
    assert!((root_style.style.radii.top_left - 14.0).abs() < 0.01);
    assert_eq!(root_style.diagnostics, [] as [crate::ir::Diagnostic; 0]);

    let mut btn_idle = ElementState::with_tag("button");
    btn_idle.classes = vec!["btn-primary".to_owned()];
    let idle = resolve_node_style(&sheet, &btn_idle, Some(&root_style.style), &env);

    let mut btn_hover = btn_idle;
    btn_hover.hover = true;
    let hovered = resolve_node_style(&sheet, &btn_hover, Some(&root_style.style), &env);
    assert_ne!(idle.style.background, hovered.style.background);
}

#[test]
fn gradient_classes_are_scoped_per_node_without_cross_collision() {
    let root = div("flex gap-4")
        .child(div("w-10 h-10 bg-linear-to-br from-blue-600/40 to-indigo-900/50"))
        .child(div("w-10 h-10 bg-linear-to-r from-red-500 to-amber-400"));

    let sheet = match ThemeSheet::new().compile_for_tree(&root) {
        Ok(s) => s,
        Err(err) => unreachable!("gradient sheet should compile: {err}"),
    };
    let env = MediaEnv::default();

    let mut first = ElementState::with_tag("div");
    first.classes = root.children[0].classes.clone();
    let first_style = resolve_node_style(&sheet, &first, None, &env);
    assert_eq!(first_style.style.gradients.len(), 1);

    let mut second = ElementState::with_tag("div");
    second.classes = root.children[1].classes.clone();
    let second_style = resolve_node_style(&sheet, &second, None, &env);
    assert_eq!(second_style.style.gradients.len(), 1);
    assert_ne!(first_style.style.gradients[0], second_style.style.gradients[0]);
}
