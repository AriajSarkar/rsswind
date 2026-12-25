//! Regression tests for container scopes, inline `!important` precedence, and `(hover: none)`.

use crate::ir::ContainerType;

use super::*;

fn must_parse(css: &str) -> Stylesheet {
    match parse_stylesheet(css) {
        Ok(s) => s,
        Err(e) => unreachable!("expected valid CSS, got error: {e}"),
    }
}

#[test]
fn container_properties_and_scoped_queries_match_nearest_container() {
    let css = format!(
        r"
        .named {{ container: sidebar / inline-size; }}
        .sized {{ container-type: size; container-name: pane; }}
        @container (min-width: 300px) {{ .chip {{ opacity: 0.7; }} }}
        @container sidebar (max-width: 260px) {{ .chip {{ border-radius: 6px; }} }}
        @container pane (min-height: 400px) {{ .chip {{ z-index: 9; }} }}
        {}
        ",
        expand_class_list(&["@container/card"])
    );
    let sheet = must_parse(&css);
    let index = RuleIndex::from_stylesheet(&sheet);
    let env = MediaEnv::default();
    let mut buf = Vec::new();

    let mut named_el = ElementState::with_tag("aside");
    named_el.classes.push("named".to_owned());
    let named_style = resolve_node_style_cow(&sheet, &index, &named_el, None, None, &env, &mut buf);
    assert_eq!(named_style.style.container_type, ContainerType::InlineSize);
    assert_eq!(named_style.style.container_names, vec!["sidebar"]);

    let mut sized_el = ElementState::with_tag("section");
    sized_el.classes.push("sized".to_owned());
    let sized_style = resolve_node_style_cow(&sheet, &index, &sized_el, None, None, &env, &mut buf);
    assert_eq!(sized_style.style.container_type, ContainerType::Size);
    assert_eq!(sized_style.style.container_names, vec!["pane"]);

    let mut tw_el = ElementState::with_tag("div");
    tw_el.classes.push("@container/card".to_owned());
    let tw_style = resolve_node_style_cow(&sheet, &index, &tw_el, None, None, &env, &mut buf);
    assert_eq!(tw_style.style.container_type, ContainerType::InlineSize);
    assert_eq!(tw_style.style.container_names, vec!["card"]);

    let scopes = vec![
        ContainerScope {
            names: vec!["pane".to_owned()],
            width: 600.0,
            height: 480.0,
            container_type: ContainerType::Size,
        },
        ContainerScope {
            names: vec!["sidebar".to_owned()],
            width: 240.0,
            height: 900.0,
            container_type: ContainerType::InlineSize,
        },
    ];
    let mut chip = ElementState::with_tag("div");
    chip.classes.push("chip".to_owned());
    let res = resolve_node_style_cow_with_containers(
        &sheet, &index, &chip, None, None, &env, &scopes, &mut buf,
    );
    // Nearest unnamed container is `sidebar` (240px < 300px), so min-width: 300px does NOT match.
    assert!((res.style.opacity - 1.0).abs() < 0.01);
    assert!((res.style.radii.top_left - 6.0).abs() < 0.01);
    assert_eq!(res.style.z_index, Some(9));

    // Inline-size container cannot satisfy a height query when no outer `size` container exists.
    let inline_only = [ContainerScope {
        names: vec!["pane".to_owned()],
        width: 600.0,
        height: 480.0,
        container_type: ContainerType::InlineSize,
    }];
    let res_inline = resolve_node_style_cow_with_containers(
        &sheet,
        &index,
        &chip,
        None,
        None,
        &env,
        &inline_only,
        &mut buf,
    );
    assert_eq!(res_inline.style.z_index, None);
}

#[test]
fn inline_styles_respect_stylesheet_and_inline_important_precedence() {
    let css = r"
        .box {
            opacity: 0.4 !important;
            padding-top: 8px;
            --tone: #112233 !important;
        }
    ";
    let sheet = must_parse(css);
    let index = RuleIndex::from_stylesheet(&sheet);
    let env = MediaEnv::default();
    let mut buf = Vec::new();
    let mut el = ElementState::with_tag("div");
    el.classes.push("box".to_owned());

    let mut res = resolve_node_style_cow(&sheet, &index, &el, None, None, &env, &mut buf);
    assert!(res.important_props.contains("opacity"));
    assert!(res.important_props.contains("--tone"));

    // Inline normal cannot override stylesheet !important, but can override stylesheet normal.
    apply_inline_declarations_cow(
        &mut res,
        &[
            Declaration {
                property: "opacity".to_owned(),
                value: "0.9".to_owned(),
                important: false,
            },
            Declaration {
                property: "padding-top".to_owned(),
                value: "20px".to_owned(),
                important: false,
            },
            Declaration {
                property: "--tone".to_owned(),
                value: "#ffffff".to_owned(),
                important: false,
            },
        ],
        &env,
        false,
    );
    assert!((res.style.opacity - 0.4).abs() < 0.01);
    assert!((res.style.padding.top - 20.0).abs() < 0.01);
    assert_eq!(res.custom_properties.get("--tone").map(String::as_str), Some("#112233"));

    // Inline !important beats stylesheet !important.
    apply_inline_declarations_cow(
        &mut res,
        &[Declaration {
            property: "opacity".to_owned(),
            value: "0.85".to_owned(),
            important: true,
        }],
        &env,
        false,
    );
    assert!((res.style.opacity - 0.85).abs() < 0.01);
}

#[test]
fn hover_none_and_interactive_rule_index_work() {
    let css = r"
        @media (hover: hover) { .btn { opacity: 0.9; } }
        @media (hover: none) { .btn { opacity: 0.5; } }
        @media (any-hover: none) { .btn { padding-top: 12px; } }
        .card:hover { opacity: 0.75; }
    ";
    let sheet = must_parse(css);
    let index = RuleIndex::from_stylesheet(&sheet);
    assert!(index.has_interactive_rules());

    let static_sheet = must_parse(".plain { opacity: 0.5; }");
    assert!(!RuleIndex::from_stylesheet(&static_sheet).has_interactive_rules());

    let mut btn = ElementState::with_tag("button");
    btn.classes.push("btn".to_owned());

    let desktop = MediaEnv {
        hover: true,
        ..MediaEnv::default()
    };
    let r_desktop = resolve_node_style(&sheet, &btn, None, &desktop);
    assert!((r_desktop.style.opacity - 0.9).abs() < 0.01);
    assert!((r_desktop.style.padding.top - 0.0).abs() < 0.01);

    let touch = MediaEnv {
        hover: false,
        ..MediaEnv::default()
    };
    let r_touch = resolve_node_style(&sheet, &btn, None, &touch);
    assert!((r_touch.style.opacity - 0.5).abs() < 0.01);
    assert!((r_touch.style.padding.top - 12.0).abs() < 0.01);
}
