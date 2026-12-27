//! Phase 8A tests covering all 23 canonical gap IR/CSS/Tailwind v4 specs.

use crate::css::{ElementState, MediaEnv, expand_class_list, parse_stylesheet, resolve_node_style};
use crate::ir::{
    AppearanceMode, BackgroundClip, BgAttachment, BgRepeat, BgSize, BlendMode, DisplayMode,
    ForcedColorAdjust, HyphensMode, IntrinsicSize, ListStylePosition, ListStyleType, MaskComposite,
    WillChange,
};

#[test]
fn phase8_display_bg_mask_blend_and_ring_utilities_resolve() {
    let classes = [
        "contents",
        "flow-root",
        "inline-block",
        "basis-fit",
        "bg-cover",
        "bg-no-repeat",
        "bg-fixed",
        "bg-origin-content",
        "bg-center",
        "bg-blend-hue",
        "mix-blend-plus-lighter",
        "mask-contain",
        "mask-repeat-x",
        "mask-exclude",
        "mask-origin-padding",
        "mask-clip-content",
        "inset-ring-2",
        "inset-ring-blue-500",
        "inset-shadow-sm",
        "backdrop-opacity-50",
        "list-decimal",
        "list-inside",
        "hyphens-auto",
        "font-stretch-condensed",
        "decoration-from-font",
        "skip-ink-none",
        "appearance-none",
        "forced-color-adjust-none",
        "will-change-transform",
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
    assert_eq!(res.style.display, DisplayMode::InlineBlock);
    assert_eq!(res.style.flex_basis_intrinsic, Some(IntrinsicSize::FitContent));
    assert_eq!(res.style.bg_size, BgSize::Cover);
    assert_eq!(res.style.bg_repeat, BgRepeat::NoRepeat);
    assert_eq!(res.style.bg_attachment, BgAttachment::Fixed);
    assert_eq!(res.style.bg_origin, BackgroundClip::ContentBox);
    assert_eq!(res.style.bg_position, [0.5, 0.5]);
    assert_eq!(res.style.bg_blend_mode, BlendMode::Hue);
    assert_eq!(res.style.mix_blend_mode, BlendMode::PlusLighter);
    assert_eq!(res.style.mask_size, BgSize::Contain);
    assert_eq!(res.style.mask_repeat, BgRepeat::RepeatX);
    assert_eq!(res.style.mask_composite, MaskComposite::Exclude);
    assert_eq!(res.style.mask_origin, BackgroundClip::PaddingBox);
    assert_eq!(res.style.mask_clip, BackgroundClip::ContentBox);
    assert!(res.style.ring.is_some_and(|r| r.inset && (r.width - 2.0).abs() < 0.01));
    assert_eq!(res.style.inset_shadows.len(), 1);
    assert_eq!(res.style.text.list_style_type, ListStyleType::Decimal);
    assert_eq!(res.style.text.list_style_position, ListStylePosition::Inside);
    assert_eq!(res.style.text.hyphens, HyphensMode::Auto);
    assert!((res.style.text.font_stretch_pct - 75.0).abs() < 0.1);
    assert!(res.style.text.decoration_thickness_from_font);
    assert!(!res.style.text.decoration_skip_ink);
    assert_eq!(res.style.appearance, AppearanceMode::None);
    assert_eq!(res.style.forced_color_adjust, ForcedColorAdjust::None);
    assert_eq!(res.style.will_change, WillChange::Transform);
}

#[test]
fn phase8_starting_variant_scopes_to_starting_style_and_generated_content() {
    let classes = ["starting:opacity-0", "opacity-100"];
    let css = expand_class_list(&classes);
    assert!(css.contains("@starting-style"));
    let extra = r#"
        .card::before { content: "NEW"; }
        .card::after { content: "!"; }
        .card { background-image: url("hero.png"); transform: perspective(500px) rotateX(20deg) translateZ(12px); }
    "#;
    let combined = format!("{css}\n{extra}");
    let sheet = match parse_stylesheet(&combined) {
        Ok(s) => s,
        Err(err) => {
            assert_eq!(err.to_string(), "");
            return;
        }
    };
    let mut el = ElementState::with_tag("div");
    el.classes
        .extend(["starting:opacity-0", "opacity-100", "card"].iter().map(|s| (*s).to_owned()));
    let res = resolve_node_style(&sheet, &el, None, &MediaEnv::default());
    assert!((res.style.opacity - 1.0).abs() < 1e-4);
    assert!(res.starting_style.as_ref().is_some_and(|st| st.opacity.abs() < 1e-4));
    assert_eq!(res.style.before_content.as_deref(), Some("NEW"));
    assert_eq!(res.style.after_content.as_deref(), Some("!"));
    assert_eq!(res.style.bg_image_url.as_deref(), Some("hero.png"));
    assert!((res.style.transform.perspective_px - 500.0).abs() < 0.1);
    assert!((res.style.transform.rotate_x_deg - 20.0).abs() < 0.1);
    assert!((res.style.transform.translate_z - 12.0).abs() < 0.1);
}

#[test]
fn phase8_backdrop_opacity_resolves_filter_ops_opacity() {
    let tw = expand_class_list(&["backdrop-opacity-50"]);
    let css = format!("{tw}\n.custom {{ backdrop-filter: opacity(0.4); }}");
    let sheet = match parse_stylesheet(&css) {
        Ok(s) => s,
        Err(err) => {
            assert_eq!(err.to_string(), "");
            return;
        }
    };
    let mut el_tw = ElementState::with_tag("div");
    el_tw.classes.push("backdrop-opacity-50".to_owned());
    let res_tw = resolve_node_style(&sheet, &el_tw, None, &MediaEnv::default());
    assert!((res_tw.style.backdrop_filters.opacity - 0.5).abs() < 1e-4);
    assert!(res_tw.style.backdrop_filters.has_color_matrix());
    assert!(!res_tw.style.backdrop_filters.is_identity());

    let mut el_css = ElementState::with_tag("div");
    el_css.classes.push("custom".to_owned());
    let res_css = resolve_node_style(&sheet, &el_css, None, &MediaEnv::default());
    assert!((res_css.style.backdrop_filters.opacity - 0.4).abs() < 1e-4);
}

#[test]
fn phase8_mask_gradients_and_explicit_bg_size_parse() {
    let css = expand_class_list(&["mask-linear-45", "mask-radial", "mask-conic"]);
    assert!(css.contains("linear-gradient(45deg"));
    assert!(css.contains("radial-gradient("));
    assert!(css.contains("conic-gradient("));
    let sheet = match parse_stylesheet(
        ".a { background-size: 120px auto; background-repeat: round; } .b { background-size: 50% 25%; }",
    ) {
        Ok(s) => s,
        Err(err) => {
            assert_eq!(err.to_string(), "");
            return;
        }
    };
    let mut a = ElementState::with_tag("div");
    a.classes.push("a".to_owned());
    let ra = resolve_node_style(&sheet, &a, None, &MediaEnv::default());
    assert_eq!(ra.style.bg_size, BgSize::Px(Some(120.0), None));
    assert_eq!(ra.style.bg_repeat, BgRepeat::Round);

    let mut b = ElementState::with_tag("div");
    b.classes.push("b".to_owned());
    let rb = resolve_node_style(&sheet, &b, None, &MediaEnv::default());
    assert_eq!(rb.style.bg_size, BgSize::Pct(Some(0.5), Some(0.25)));
}
