//! Extraction of `::-webkit-scrollbar*` and `::selection` pseudo-element rules into IR.

use std::collections::BTreeMap;

use crate::ir::{ComputedStyle, ScrollbarWidth};

use super::Stylesheet;
use super::color_relative::parse_color_in_scheme;
use super::media::{
    ContainerScope, MediaEnv, matches_container_in, matches_media, matches_supports,
};
use super::palette::resolve_vars_cow;
use super::rule_index::RuleIndex;
use super::selector::{ElementState, Specificity, match_selector_list};
use super::selector_scan::for_each_top_level_comma;
use super::units::parse_length;

#[derive(Clone, Copy, PartialEq, Eq)]
enum PseudoKind {
    Scrollbar,
    ScrollbarThumb,
    ScrollbarThumbHover,
    ScrollbarTrack,
    Selection,
    Before,
    After,
}

const PSEUDO_SUFFIXES: &[(&str, PseudoKind)] = &[
    ("::-webkit-scrollbar-thumb:hover", PseudoKind::ScrollbarThumbHover),
    ("::-webkit-scrollbar-thumb", PseudoKind::ScrollbarThumb),
    ("::-webkit-scrollbar-track", PseudoKind::ScrollbarTrack),
    ("::-webkit-scrollbar", PseudoKind::Scrollbar),
    ("::selection", PseudoKind::Selection),
    ("::before", PseudoKind::Before),
    ("::after", PseudoKind::After),
];

/// Applies matching `::-webkit-scrollbar*` and `::selection` rules onto `style`.
#[allow(clippy::too_many_arguments)]
pub(super) fn apply_pseudo_element_rules(
    sheet: &Stylesheet,
    index: Option<&RuleIndex>,
    candidate_buf: &[usize],
    elem: &ElementState,
    env: &MediaEnv,
    containers: &[ContainerScope],
    vars: &BTreeMap<String, String>,
    style: &mut ComputedStyle,
) {
    let mut hits: Vec<(PseudoKind, bool, usize, Specificity, usize, usize)> = Vec::new();
    let collect = |rule_idx: usize, out: &mut Vec<_>| {
        collect_pseudo_hit(sheet, rule_idx, elem, env, containers, out);
    };
    if index.is_some() {
        for &rule_idx in candidate_buf {
            collect(rule_idx, &mut hits);
        }
    } else {
        for rule_idx in 0..sheet.cascade_rules.len() {
            collect(rule_idx, &mut hits);
        }
    }
    if hits.is_empty() {
        return;
    }
    hits.sort_by_key(|h| (h.1, h.2, h.3, h.4));
    let ctx = env.unit_context(16.0, style.text.font_size);
    let dark = style.color_scheme_dark.unwrap_or(env.prefers_dark);
    let cur = style.text.color;
    for (kind, _, _, _, _, rule_idx) in hits {
        if let Some(rule) = sheet.cascade_rules.get(rule_idx) {
            apply_pseudo_decls(kind, &rule.declarations, vars, ctx, dark, cur, style);
        }
    }
}

fn collect_pseudo_hit(
    sheet: &Stylesheet,
    rule_idx: usize,
    elem: &ElementState,
    env: &MediaEnv,
    containers: &[ContainerScope],
    hits: &mut Vec<(PseudoKind, bool, usize, Specificity, usize, usize)>,
) {
    let Some(rule) = sheet.cascade_rules.get(rule_idx) else {
        return;
    };
    if rule.starting_style
        || (!rule.selector.contains("::-webkit-scrollbar")
            && !rule.selector.contains("::selection")
            && !rule.selector.contains("::before")
            && !rule.selector.contains("::after"))
        || !rule.media.iter().all(|q| matches_media(q, env))
        || !rule.supports.iter().all(|s| matches_supports(s))
        || !rule.containers.iter().all(|c| matches_container_in(c, env, containers))
    {
        return;
    }
    let (layer_rank, unlayered) = match rule.layer.as_deref() {
        Some(name) => {
            (sheet.layers.iter().position(|l| l == name).unwrap_or(sheet.layers.len()), false)
        }
        None => (sheet.layers.len(), true),
    };
    for_each_top_level_comma(&rule.selector, |sel| {
        let Some((base, kind)) = split_pseudo_element(sel) else {
            return;
        };
        let match_sel = if base.is_empty() {
            "*"
        } else {
            base
        };
        if let Some(spec) = match_selector_list(match_sel, elem, &sheet.custom_variants) {
            hits.push((kind, unlayered, layer_rank, spec, rule.source_order, rule_idx));
        }
    });
}

fn apply_pseudo_decls(
    kind: PseudoKind,
    declarations: &[super::Declaration],
    vars: &BTreeMap<String, String>,
    ctx: super::units::UnitContext,
    dark: bool,
    cur: crate::ir::Color,
    style: &mut ComputedStyle,
) {
    for decl in declarations {
        let prop = decl.property.trim().to_ascii_lowercase();
        let resolved = resolve_vars_cow(&decl.value, vars);
        let val = resolved.trim();
        let is_bg = matches!(prop.as_str(), "background" | "background-color");
        match kind {
            PseudoKind::Scrollbar if prop == "width" || prop == "height" => {
                if let Some(px) = parse_length(val, ctx) {
                    style.scrollbar.width = if px <= 0.0 {
                        ScrollbarWidth::None
                    } else if px <= 8.0 {
                        ScrollbarWidth::Thin
                    } else {
                        ScrollbarWidth::Auto
                    };
                }
            }
            PseudoKind::ScrollbarThumb if is_bg => {
                style.scrollbar.thumb_color = parse_color_in_scheme(val, cur, vars, dark);
            }
            PseudoKind::ScrollbarThumbHover if is_bg => {
                style.scrollbar.hover_thumb_color = parse_color_in_scheme(val, cur, vars, dark);
            }
            PseudoKind::ScrollbarTrack if is_bg => {
                style.scrollbar.track_color = parse_color_in_scheme(val, cur, vars, dark);
            }
            PseudoKind::Selection if is_bg => {
                style.selection_bg = parse_color_in_scheme(val, cur, vars, dark);
            }
            PseudoKind::Selection if prop == "color" => {
                style.selection_fg = parse_color_in_scheme(val, cur, vars, dark);
            }
            PseudoKind::Before if prop == "content" => {
                style.before_content = parse_css_content(val);
            }
            PseudoKind::After if prop == "content" => {
                style.after_content = parse_css_content(val);
            }
            _ => {}
        }
    }
}

fn parse_css_content(val: &str) -> Option<String> {
    let trimmed = val.trim();
    if trimmed.eq_ignore_ascii_case("none") || trimmed.eq_ignore_ascii_case("normal") {
        return None;
    }
    let inner = trimmed
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .or_else(|| trimmed.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')))
        .unwrap_or(trimmed);
    Some(inner.to_owned())
}

fn split_pseudo_element(sel: &str) -> Option<(&str, PseudoKind)> {
    let trimmed = sel.trim();
    for &(suffix, kind) in PSEUDO_SUFFIXES {
        if let Some(base) = trimmed.strip_suffix(suffix) {
            return Some((base.trim(), kind));
        }
    }
    None
}
