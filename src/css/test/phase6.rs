//! Phase 6A tests for `hsl(from ...)`, `oklab(from ...)`, `last baseline`, and `subgrid`.

use ::color::{AlphaColor, Hsl, LinearSrgb, Oklab};

use crate::ir::{AlignMode, Color};

use super::*;

fn must_parse(css: &str) -> Stylesheet {
    match parse_stylesheet(css) {
        Ok(s) => s,
        Err(e) => unreachable!("expected valid CSS, got error: {e}"),
    }
}

#[test]
fn relative_color_syntax_hsl_and_oklab_with_calc_and_alpha() {
    let base = Color::from_srgb_u8(51, 102, 204, 255);
    let base_hsl = AlphaColor::<LinearSrgb>::new([base.r, base.g, base.b, 1.0]).convert::<Hsl>();
    let base_oklab =
        AlphaColor::<LinearSrgb>::new([base.r, base.g, base.b, 1.0]).convert::<Oklab>();

    let css = r"
        .rel {
            color: hsl(from #3366cc calc(h + 30) s calc(l + 10) / 0.5);
            background-color: oklab(from #3366cc calc(l + 0.08) a none / 0.75);
            fill: hsl(from #3366cc 180 50% 50% / 1.5);
        }
    ";
    let sheet = must_parse(css);
    let mut el = ElementState::with_tag("div");
    el.classes.push("rel".to_owned());
    let res = resolve_node_style(&sheet, &el, None, &MediaEnv::default());
    assert!(res.diagnostics.is_empty(), "{:?}", res.diagnostics);

    let got_hsl = AlphaColor::<LinearSrgb>::new([
        res.style.text.color.r,
        res.style.text.color.g,
        res.style.text.color.b,
        res.style.text.color.a,
    ])
    .convert::<Hsl>();
    let expected_h = (base_hsl.components[0] + 30.0).rem_euclid(360.0);
    assert!((got_hsl.components[0] - expected_h).abs() < 1.5, "{got_hsl:?} vs {expected_h}");
    assert!((got_hsl.components[2] - (base_hsl.components[2] + 10.0)).abs() < 1.5);
    assert!((res.style.text.color.a - 0.5).abs() < 0.02);

    let got_oklab = AlphaColor::<LinearSrgb>::new([
        res.style.background.r,
        res.style.background.g,
        res.style.background.b,
        res.style.background.a,
    ])
    .convert::<Oklab>();
    assert!((got_oklab.components[0] - (base_oklab.components[0] + 0.08)).abs() < 0.02);
    assert!((got_oklab.components[2]).abs() < 0.02, "none should zero b channel: {got_oklab:?}");
    assert!((res.style.background.a - 0.75).abs() < 0.02);

    let fill = res.style.fill.unwrap_or(Color::TRANSPARENT);
    assert!((fill.a - 1.0).abs() < 0.001, "alpha must clamp to 1.0");
    assert_eq!(fill.to_rgba8_straight(), [64, 191, 191, 255]);
}

#[test]
fn last_baseline_and_subgrid_utilities_and_css() {
    let classes =
        ["items-baseline-last", "self-baseline-last", "grid-cols-subgrid", "grid-rows-subgrid"];
    let css = format!(
        "{}\n.raw {{ justify-items: last baseline; justify-self: last baseline; }}",
        expand_class_list(&classes)
    );
    let sheet = must_parse(&css);
    let mut el = ElementState::with_tag("div");
    el.classes = classes.iter().map(|s| (*s).to_owned()).collect();
    el.classes.push("raw".to_owned());
    let res = resolve_node_style(&sheet, &el, None, &MediaEnv::default());
    assert!(res.diagnostics.is_empty(), "{:?}", res.diagnostics);
    assert_eq!(res.style.align_items, AlignMode::LastBaseline);
    assert_eq!(res.style.align_self, Some(AlignMode::LastBaseline));
    assert_eq!(res.style.justify_items, Some(AlignMode::LastBaseline));
    assert_eq!(res.style.justify_self, Some(AlignMode::LastBaseline));
    assert!(res.style.grid_subgrid_cols);
    assert!(res.style.grid_subgrid_rows);
    assert_eq!(res.style.grid_tracks_cols, [] as [crate::ir::GridTrack; 0]);
    assert_eq!(res.style.grid_tracks_rows, [] as [crate::ir::GridTrack; 0]);

    let explicit = must_parse(".g { grid-template-columns: 100px 1fr; }");
    let mut g = ElementState::with_tag("div");
    g.classes.push("g".to_owned());
    let g_res = resolve_node_style(&explicit, &g, None, &MediaEnv::default());
    assert!(!g_res.style.grid_subgrid_cols);
    assert_eq!(g_res.style.grid_tracks_cols.len(), 2);
}
