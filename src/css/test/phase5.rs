//! Phase 5A tests covering exact `ElementState` structural pseudos, `IntrinsicSize`,
//! `light-dark()`, relative color syntax (`oklch(from ...)`, `rgb(from ...)`), `animation*` /
//! `transition-*` longhands, `text-wrap`/`text-box-trim`/`text-align: justify`, `mask-mode`,
//! `grid-auto-flow`, `vertical-align`, `fill`, `interpolate-size`, and `field-sizing`.

use crate::ir::{
    AnimDirection, AnimFillMode, AnimPlayState, GridAutoFlow, IntrinsicSize, MaskMode, TextAlign,
    TextBoxEdge, TextBoxTrim, TextWrap, VerticalAlign,
};

use super::*;

fn must_parse(css: &str) -> Stylesheet {
    match parse_stylesheet(css) {
        Ok(s) => s,
        Err(e) => unreachable!("expected valid CSS, got error: {e}"),
    }
}

#[test]
fn exact_element_state_structural_and_form_pseudos() {
    let css = r"
        li:nth-last-child(2) { opacity: 0.4; }
        span:last-of-type { z-index: 7; }
        em:only-of-type { z-index: 9; }
        div:empty { opacity: 0.2; }
        input:placeholder-shown { opacity: 0.3; }
        input:indeterminate { z-index: 4; }
    ";
    let sheet = must_parse(css);
    let env = MediaEnv::default();

    let mut li = ElementState::with_tag("li");
    li.sibling_index = 2;
    li.sibling_count = 4;
    let r_li = resolve_node_style(&sheet, &li, None, &env);
    assert!((r_li.style.opacity - 0.4).abs() < 0.01);

    let mut sp = ElementState::with_tag("span");
    sp.sibling_index = 1;
    sp.sibling_count = 3;
    sp.type_index = 1;
    sp.type_count = 2;
    let r_sp = resolve_node_style(&sheet, &sp, None, &env);
    assert_eq!(r_sp.style.z_index, Some(7));

    let mut em = ElementState::with_tag("em");
    em.sibling_index = 0;
    em.sibling_count = 3;
    em.type_index = 0;
    em.type_count = 1;
    let r_em = resolve_node_style(&sheet, &em, None, &env);
    assert_eq!(r_em.style.z_index, Some(9));

    let mut empty = ElementState::with_tag("div");
    empty.is_empty = true;
    assert!((resolve_node_style(&sheet, &empty, None, &env).style.opacity - 0.2).abs() < 0.01);

    let mut inp = ElementState::with_tag("input");
    inp.placeholder_shown = true;
    inp.indeterminate = true;
    let r_inp = resolve_node_style(&sheet, &inp, None, &env);
    assert!((r_inp.style.opacity - 0.3).abs() < 0.01);
    assert_eq!(r_inp.style.z_index, Some(4));
}

#[test]
fn light_dark_and_relative_color_syntax() {
    let css = r"
        .themed {
            background-color: light-dark(#ffffff, #101010);
            color: oklch(from #3366cc calc(l + 0.1) c h / 0.5);
            fill: rgb(from #102030 calc(r + 16) g b / 0.8);
        }
        .forced-light {
            color-scheme: light;
            background-color: light-dark(#eeeeee, #222222);
        }
    ";
    let sheet = must_parse(css);
    let mut el = ElementState::with_tag("div");
    el.classes.push("themed".to_owned());

    let light = resolve_node_style(&sheet, &el, None, &MediaEnv::default());
    assert!(light.diagnostics.is_empty(), "{:?}", light.diagnostics);
    assert_eq!(light.style.background.to_rgba8_straight(), [255, 255, 255, 255]);
    assert!((light.style.text.color.a - 0.5).abs() < 0.02);
    let fill = light.style.fill.map(crate::ir::Color::to_rgba8_straight);
    assert_eq!(fill, Some([0x20, 0x20, 0x30, 204]));

    let dark_env = MediaEnv {
        prefers_dark: true,
        ..MediaEnv::default()
    };
    let dark = resolve_node_style(&sheet, &el, None, &dark_env);
    assert_eq!(dark.style.background.to_rgba8_straight(), [0x10, 0x10, 0x10, 255]);

    let mut fl = ElementState::with_tag("div");
    fl.classes.push("forced-light".to_owned());
    let forced = resolve_node_style(&sheet, &fl, None, &dark_env);
    assert_eq!(forced.style.color_scheme_dark, Some(false));
    assert_eq!(forced.style.background.to_rgba8_straight(), [0xee, 0xee, 0xee, 255]);
}

#[test]
fn modern_css_and_tw_v4_3_props_animation_intrinsic_text_and_mask_mode() {
    let classes = [
        "w-fit",
        "min-w-min",
        "max-w-max",
        "text-justify",
        "text-balance",
        "mask-luminance",
        "grid-flow-row-dense",
        "field-sizing-content",
        "interpolate-size-allow",
        "align-middle",
        "pointer-coarse:opacity-50",
    ];
    let css = format!(
        "{}\n.anim {{ animation: fadeIn 300ms ease-out 50ms 2 alternate forwards paused; transition-property: opacity; transition-duration: 200ms; transition-timing-function: linear; transition-delay: 25ms; text-box-trim: trim-both; text-box-edge: cap alphabetic; }}",
        expand_class_list(&classes)
    );
    let sheet = must_parse(&css);
    let env = MediaEnv {
        pointer: PointerKind::Coarse,
        ..MediaEnv::default()
    };
    let mut el = ElementState::with_tag("div");
    el.classes = classes.iter().map(|s| (*s).to_owned()).collect();
    let res = resolve_node_style(&sheet, &el, None, &env);
    assert!(res.diagnostics.is_empty(), "{:?}", res.diagnostics);
    assert_eq!(res.style.width_intrinsic, Some(IntrinsicSize::FitContent));
    assert_eq!(res.style.min_width_intrinsic, Some(IntrinsicSize::MinContent));
    assert_eq!(res.style.max_width_intrinsic, Some(IntrinsicSize::MaxContent));
    assert_eq!(res.style.text.text_align, TextAlign::Justify);
    assert_eq!(res.style.text.text_wrap, TextWrap::Balance);
    assert_eq!(res.style.mask_mode, MaskMode::Luminance);
    assert_eq!(res.style.grid_auto_flow, GridAutoFlow::RowDense);
    assert!(res.style.field_sizing_content);
    assert!(res.style.interpolate_size_keywords);
    assert_eq!(res.style.vertical_align, VerticalAlign::Middle);
    assert!((res.style.opacity - 0.5).abs() < 0.01);

    let mut anim_el = ElementState::with_tag("div");
    anim_el.classes.push("anim".to_owned());
    let anim = resolve_node_style(&sheet, &anim_el, None, &env);
    assert!(anim.diagnostics.is_empty(), "{:?}", anim.diagnostics);
    assert_eq!(anim.style.animations.len(), 1);
    let a = &anim.style.animations[0];
    assert_eq!(a.name, "fadeIn");
    assert!((a.duration_ms - 300.0).abs() < 0.1);
    assert!((a.delay_ms - 50.0).abs() < 0.1);
    assert_eq!(a.iteration_count, Some(2));
    assert_eq!(a.direction, AnimDirection::Alternate);
    assert_eq!(a.fill_mode, AnimFillMode::Forwards);
    assert_eq!(a.play_state, AnimPlayState::Paused);
    assert_eq!(anim.style.transitions.len(), 1);
    assert_eq!(anim.style.transitions[0].property, "opacity");
    assert!((anim.style.transitions[0].delay_ms - 25.0).abs() < 0.1);
    assert_eq!(anim.style.text.text_box_trim, TextBoxTrim::Both);
    assert_eq!(anim.style.text.text_box_edge, TextBoxEdge::CapAlphabetic);
}
