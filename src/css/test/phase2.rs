//! Comprehensive Phase 2 tests for direct `.css` `@import` loading, `margin: auto`,
//! grid/flex tracks, typography decoration/transform/clamp, filters, gradients, selectors,
//! `@supports`, units, and extended Tailwind v4 palettes.

use crate::ir::{
    BlendMode, Gradient, GridTrack, HueArc, LineStyle, ObjectFit, TEXT_DECO_LINE_THROUGH,
    TEXT_DECO_UNDERLINE, TextTransform, Visibility, WhiteSpace, WordBreak,
};

use super::*;

fn must_parse(css: &str) -> Stylesheet {
    match parse_stylesheet(css) {
        Ok(s) => s,
        Err(e) => unreachable!("expected valid CSS, got error: {e}"),
    }
}

#[test]
fn stylesheet_from_file_resolves_nested_imports_and_rejects_cycles()
-> std::result::Result<(), Box<dyn std::error::Error>> {
    let dir = std::env::temp_dir().join(format!("rsswind_import_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let sub = dir.join("tokens");
    std::fs::create_dir_all(&sub)?;
    let tokens_path = sub.join("colors.css");
    let main_path = dir.join("main.css");
    std::fs::write(&tokens_path, "@theme { --color-brand: #0ea5e9; }\n")?;
    std::fs::write(
        &main_path,
        "/* @import \"./missing.css\"; */\n@import \"tailwindcss\";\n@import \"./tokens/colors.css\";\n.hero { color: var(--color-brand); }\n",
    )?;
    let sheet = Stylesheet::from_file(&main_path)?;
    assert_eq!(sheet.sources.len(), 2);
    assert_eq!(sheet.theme_token("--color-brand"), Some("#0ea5e9"));

    let cyc_a = dir.join("a.css");
    let cyc_b = dir.join("b.css");
    std::fs::write(&cyc_a, "@import \"b.css\";\n")?;
    std::fs::write(&cyc_b, "@import \"a.css\";\n")?;
    assert!(parse_stylesheet_file(&cyc_a).is_err());
    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn margin_auto_flex_grid_tracks_spans_and_alignment() {
    let classes = [
        "mx-auto",
        "flex-wrap-reverse",
        "flex-1",
        "basis-1/4",
        "self-end",
        "justify-self-center",
        "justify-items-end",
        "place-content-between",
        "order-first",
        "grid-cols-[200px_1fr_auto]",
        "grid-rows-[repeat(2,minmax(40px,1fr))]",
        "col-span-2",
        "row-span-3",
        "border-x",
        "border-y-2",
    ];
    let css = format!(
        "{}\n.shorthands {{ border-width: 1px 2px 3px 4px; border-style: solid dashed dotted none; border-color: #110000 #002200; }}",
        expand_class_list(&classes)
    );
    let sheet = must_parse(&css);
    let mut el = ElementState::with_tag("div");
    el.classes = classes.iter().map(|s| (*s).to_owned()).collect();
    let res = resolve_node_style(&sheet, &el, None, &MediaEnv::default());
    assert!(res.diagnostics.is_empty(), "{:?}", res.diagnostics);
    assert_eq!(res.style.margin_auto, [false, true, false, true]);
    assert!(res.style.flex_wrap && res.style.flex_wrap_reverse);
    assert_eq!(res.style.flex_basis_pct, Some(0.25));
    assert_eq!(res.style.order, -9999);
    assert_eq!(res.style.grid_tracks_cols.len(), 3);
    assert_eq!(res.style.grid_tracks_cols[0], GridTrack::Px(200.0));
    assert_eq!(res.style.grid_tracks_cols[1], GridTrack::Fr(1.0));
    assert_eq!(res.style.grid_tracks_cols[2], GridTrack::Auto);
    assert_eq!(res.style.grid_tracks_rows.len(), 2);
    assert_eq!(res.style.grid_column.span, Some(2));
    assert_eq!(res.style.grid_row.span, Some(3));
    assert_eq!(res.style.borders.left.width, 1.0);
    assert_eq!(res.style.borders.right.width, 1.0);
    assert_eq!(res.style.borders.top.width, 2.0);
    assert_eq!(res.style.borders.bottom.width, 2.0);

    let mut sh = ElementState::with_tag("div");
    sh.classes.push("shorthands".to_owned());
    let sh_res = resolve_node_style(&sheet, &sh, None, &MediaEnv::default());
    assert!(sh_res.diagnostics.is_empty(), "{:?}", sh_res.diagnostics);
    assert_eq!(sh_res.style.borders.top.width, 1.0);
    assert_eq!(sh_res.style.borders.right.width, 2.0);
    assert_eq!(sh_res.style.borders.bottom.width, 3.0);
    assert_eq!(sh_res.style.borders.left.width, 4.0);
    assert_eq!(sh_res.style.borders.right.style, LineStyle::Dashed);
    assert_eq!(sh_res.style.borders.left.style, LineStyle::None);
    assert_eq!(sh_res.style.borders.left.color.to_rgba8_straight(), [0, 0x22, 0, 255]);
}

#[test]
fn typography_filters_gradients_visibility_origin_and_blend() {
    let classes = [
        "underline",
        "decoration-dashed",
        "decoration-rose-500",
        "uppercase",
        "break-all",
        "whitespace-pre-wrap",
        "line-clamp-3",
        "invisible",
        "object-scale-down",
        "object-top",
        "origin-top-left",
        "skew-x-12",
        "brightness-125",
        "contrast-150",
        "grayscale",
        "bg-radial",
        "from-cyan-500",
        "via-purple-500",
        "to-pink-500",
    ];
    let css = format!(
        "{}\n.extra {{ background-image: repeating-linear-gradient(45deg in oklch longer, #ff0000 0%, #0000ff 25%); mix-blend-mode: multiply; backdrop-filter: blur(8px) saturate(140%); text-decoration-line: underline line-through; text-underline-offset: 3px; text-decoration-thickness: 2px; }}",
        expand_class_list(&classes)
    );
    let sheet = must_parse(&css);
    let mut el = ElementState::with_tag("p");
    el.classes = classes.iter().map(|s| (*s).to_owned()).collect();
    let res = resolve_node_style(&sheet, &el, None, &MediaEnv::default());
    assert!(res.diagnostics.is_empty(), "{:?}", res.diagnostics);
    assert_eq!(res.style.text.decoration_line, TEXT_DECO_UNDERLINE);
    assert_eq!(res.style.text.decoration_style, LineStyle::Dashed);
    assert!(res.style.text.decoration_color.is_some());
    assert_eq!(res.style.text.text_transform, TextTransform::Uppercase);
    assert_eq!(res.style.text.word_break, WordBreak::BreakAll);
    assert_eq!(res.style.text.white_space, WhiteSpace::PreWrap);
    assert_eq!(res.style.text.line_clamp, Some(3));
    assert_eq!(res.style.visibility, Visibility::Hidden);
    assert_eq!(res.style.object_fit, ObjectFit::ScaleDown);
    assert_eq!(res.style.object_position, [0.5, 0.0]);
    assert_eq!(res.style.transform.origin_x, 0.0);
    assert_eq!(res.style.transform.origin_y, 0.0);
    assert!((res.style.transform.skew_x_deg - 12.0).abs() < 0.01);
    assert!(res.style.filters.has_color_matrix());
    assert!(
        matches!(res.style.gradients.first(), Some(Gradient::Radial { stops, .. }) if stops.len() == 3)
    );

    let mut ex = ElementState::with_tag("div");
    ex.classes.push("extra".to_owned());
    let ex_res = resolve_node_style(&sheet, &ex, None, &MediaEnv::default());
    assert!(ex_res.diagnostics.is_empty(), "{:?}", ex_res.diagnostics);
    assert_eq!(ex_res.style.mix_blend_mode, BlendMode::Multiply);
    assert_eq!(ex_res.style.text.decoration_line, TEXT_DECO_UNDERLINE | TEXT_DECO_LINE_THROUGH);
    assert!((ex_res.style.backdrop_filters.saturate - 1.4).abs() < 0.01);
    assert!(matches!(
        ex_res.style.gradients.first(),
        Some(Gradient::Linear {
            repeating: true,
            hue_arc: HueArc::Longer,
            ..
        })
    ));
}

#[test]
fn supports_selectors4_units_calc_pct_and_extended_palettes() {
    let css = r"
        @supports (display: grid) and (not (bogus-prop: 1)) {
            li:nth-child(even) { opacity: 0.7; }
            li:has(.active) { z-index: 5; }
            input:placeholder-shown { opacity: 0.5; }
        }
        @supports (unknown-feature: foo) {
            li { opacity: 0.1; }
        }
        .sized { width: calc(100% - 2rem); min-height: 10vmin; max-width: 40ch; }
    ";
    let sheet = must_parse(css);
    let env = MediaEnv::default();
    let mut li = ElementState::with_tag("li");
    li.classes.push("active".to_owned());
    li.prev_siblings.push(ElementState::with_tag("div"));
    // Phase 7B fix: `:has(.active)` checks real descendants, never `self`.
    let mut active_child = ElementState::with_tag("span");
    active_child.classes.push("active".to_owned());
    li.descendants.push(active_child);
    let r_li = resolve_node_style(&sheet, &li, None, &env);
    assert!((r_li.style.opacity - 0.7).abs() < 0.01);
    assert_eq!(r_li.style.z_index, Some(5));

    let mut inp = ElementState::with_tag("input");
    inp.attrs.insert("value".to_owned(), String::new());
    let r_inp = resolve_node_style(&sheet, &inp, None, &env);
    assert!((r_inp.style.opacity - 0.5).abs() < 0.01);

    let mut sized = ElementState::with_tag("div");
    sized.classes.push("sized".to_owned());
    let r_sz = resolve_node_style(&sheet, &sized, None, &env);
    assert!(r_sz.diagnostics.is_empty(), "{:?}", r_sz.diagnostics);
    assert!((r_sz.style.width.unwrap_or(0.0) - 1248.0).abs() < 0.2);
    assert!((r_sz.style.min_height.unwrap_or(0.0) - 72.0).abs() < 0.2);
    assert!((r_sz.style.max_width.unwrap_or(0.0) - 320.0).abs() < 0.2);

    for fam in ["gray", "orange", "lime", "teal", "cyan", "purple", "fuchsia", "pink"] {
        assert!(palette_color(fam, 500).is_some(), "missing {fam}-500");
    }
}

#[test]
fn css_color4_all_named_colors_and_grey_aliases() {
    let cur = crate::ir::Color::BLACK;
    for (name, expected) in [
        ("cornflowerblue", [100, 149, 237, 255]),
        ("rebeccapurple", [102, 51, 153, 255]),
        ("papayawhip", [255, 239, 213, 255]),
        ("lightgoldenrodyellow", [250, 250, 210, 255]),
        ("mediumspringgreen", [0, 250, 154, 255]),
        ("darkslategrey", [47, 79, 79, 255]),
        ("grey", [128, 128, 128, 255]),
        ("darkgrey", [169, 169, 169, 255]),
        ("dimgrey", [105, 105, 105, 255]),
        ("lightgrey", [211, 211, 211, 255]),
        ("lightslategrey", [119, 136, 153, 255]),
        ("slategrey", [112, 128, 144, 255]),
        ("aqua", [0, 255, 255, 255]),
        ("fuchsia", [255, 0, 255, 255]),
    ] {
        let got = parse_color(name, cur).map(crate::ir::Color::to_rgba8_straight);
        assert_eq!(got, Some(expected), "named color {name}");
    }
    assert_eq!(parse_color("notacolor", cur), None);
}

#[test]
fn phase2b_tw_utilities_and_child_combinator_rules() {
    let classes = [
        "w-fit",
        "w-min",
        "w-max",
        "z-auto",
        "ring-2",
        "ring-inset",
        "ring-rose-500",
        "shadow-inner",
        "text-nowrap",
        "text-wrap",
        "text-balance",
        "leading-[22px]",
    ];
    let group_classes = ["space-x-2", "space-y-3", "divide-x", "divide-y-2", "divide-slate-500"];
    let css = format!("{}\n{}", expand_class_list(&classes), expand_class_list(&group_classes));
    assert!(css.contains(".space-x-2 > * + * { margin-left: 8px; }"), "{css}");
    assert!(
        css.contains(".divide-y-2 > * + * { border-top-width: 2px; border-top-style: solid; }"),
        "{css}"
    );
    let sheet = must_parse(&css);
    let env = MediaEnv::default();

    let mut el = ElementState::with_tag("div");
    el.classes = classes.iter().map(|s| (*s).to_owned()).collect();
    let res = resolve_node_style(&sheet, &el, None, &env);
    assert!(res.diagnostics.is_empty(), "{:?}", res.diagnostics);
    assert_eq!(res.style.width, None);
    assert_eq!(res.style.z_index, None);
    assert!(res.style.box_shadows.iter().any(|s| s.inset && (s.spread - 2.0).abs() < 0.01));
    assert!(res.style.box_shadows.iter().any(|s| s.inset && (s.blur - 4.0).abs() < 0.01));
    assert_eq!(res.style.text.line_height, Some(22.0));
    assert_eq!(res.style.text.white_space, WhiteSpace::Normal);

    let mut parent = ElementState::with_tag("div");
    parent.classes = group_classes.iter().map(|s| (*s).to_owned()).collect();
    let mut second = ElementState::with_tag("span");
    second.ancestors.push(parent);
    second.prev_siblings.push(ElementState::with_tag("span"));
    let child_res = resolve_node_style(&sheet, &second, None, &env);
    assert!(child_res.diagnostics.is_empty(), "{:?}", child_res.diagnostics);
    assert_eq!(child_res.style.margin.left, 8.0);
    assert_eq!(child_res.style.margin.top, 12.0);
    assert_eq!(child_res.style.borders.left.width, 1.0);
    assert_eq!(child_res.style.borders.top.width, 2.0);
    assert_eq!(child_res.style.borders.top.style, LineStyle::Solid);
}
