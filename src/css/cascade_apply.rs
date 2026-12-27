//! Candidate collection, Cascade 5 precedence, and copy-on-write winner application.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use crate::ir::{ComputedStyle, Diagnostic};

use super::cascade::CascadeWinner;
use super::media::{
    ContainerScope, MediaEnv, matches_container_in, matches_media, matches_supports,
};
use super::palette::resolve_vars_cow;
use super::rule_index::RuleIndex;
use super::selector::{ElementState, Specificity, match_selector_list};
use super::tw_map::{apply_decl_tracked, apply_default_border_colors, apply_tw_ring};
use super::tw_map_misc::decl_apply_rank;
use super::{Declaration, Stylesheet};

pub(super) struct Candidate<'a> {
    pub(super) decl: &'a Declaration,
    layer_rank: usize,
    unlayered: bool,
    specificity: Specificity,
    source_order: usize,
    decl_order: usize,
    layer_name: Option<&'a str>,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn collect_winners<'a>(
    sheet: &'a Stylesheet,
    index: Option<&RuleIndex>,
    elem: &ElementState,
    env: &MediaEnv,
    containers: &[ContainerScope],
    starting_only: bool,
    candidate_buf: &mut Vec<usize>,
) -> BTreeMap<Cow<'a, str>, Candidate<'a>> {
    let mut best: BTreeMap<Cow<'a, str>, Candidate<'a>> = BTreeMap::new();
    if let Some(idx) = index {
        if starting_only && !idx.has_starting_style {
            return best;
        }
        idx.gather_candidates(elem, candidate_buf);
        for &rule_idx in candidate_buf.iter() {
            consider_rule(sheet, rule_idx, elem, env, containers, starting_only, &mut best);
        }
    } else {
        for rule_idx in 0..sheet.cascade_rules.len() {
            consider_rule(sheet, rule_idx, elem, env, containers, starting_only, &mut best);
        }
    }
    best
}

fn consider_rule<'a>(
    sheet: &'a Stylesheet,
    rule_idx: usize,
    elem: &ElementState,
    env: &MediaEnv,
    containers: &[ContainerScope],
    starting_only: bool,
    best: &mut BTreeMap<Cow<'a, str>, Candidate<'a>>,
) {
    let Some(rule) = sheet.cascade_rules.get(rule_idx) else {
        return;
    };
    if rule.starting_style != starting_only
        || !rule.media.iter().all(|q| matches_media(q, env))
        || !rule.supports.iter().all(|s| matches_supports(s))
        || !rule.containers.iter().all(|c| matches_container_in(c, env, containers))
    {
        return;
    }
    let Some(spec) = match_selector_list(&rule.selector, elem, &sheet.custom_variants) else {
        return;
    };
    let (layer_rank, unlayered) = match rule.layer.as_deref() {
        Some(name) => {
            (sheet.layers.iter().position(|l| l == name).unwrap_or(sheet.layers.len()), false)
        }
        None => (sheet.layers.len(), true),
    };
    for (decl_order, decl) in rule.declarations.iter().enumerate() {
        let key = property_key(&decl.property);
        let cand = Candidate {
            decl,
            layer_rank,
            unlayered,
            specificity: spec,
            source_order: rule.source_order,
            decl_order,
            layer_name: rule.layer.as_deref(),
        };
        let replace = best.get(&key).is_none_or(|prev| candidate_beats(&cand, prev));
        if replace {
            best.insert(key, cand);
        }
    }
}

fn property_key(prop: &str) -> Cow<'_, str> {
    // CSS custom properties (`--*`) are case-sensitive; standard properties are ASCII-insensitive.
    if prop.starts_with("--") || !prop.bytes().any(|b| b.is_ascii_uppercase()) {
        Cow::Borrowed(prop)
    } else {
        Cow::Owned(prop.to_ascii_lowercase())
    }
}

fn candidate_beats(a: &Candidate<'_>, b: &Candidate<'_>) -> bool {
    if a.decl.important != b.decl.important {
        return a.decl.important;
    }
    if a.unlayered != b.unlayered {
        // Normal: unlayered beats layered. Important: layered beats unlayered.
        return if a.decl.important {
            !a.unlayered
        } else {
            a.unlayered
        };
    }
    if !a.unlayered && a.layer_rank != b.layer_rank {
        // Normal: later layer wins. Important: earlier layer wins (CSS Cascade 5).
        return if a.decl.important {
            a.layer_rank < b.layer_rank
        } else {
            a.layer_rank > b.layer_rank
        };
    }
    (a.specificity, a.source_order, a.decl_order) > (b.specificity, b.source_order, b.decl_order)
}

/// Applies winning declarations using copy-on-write `Arc` sharing for inherited `--*` properties.
#[allow(clippy::too_many_arguments)]
pub(super) fn apply_winner_set_cow(
    style: &mut ComputedStyle,
    vars: &mut Arc<BTreeMap<String, String>>,
    important_props: &mut BTreeSet<String>,
    mut winners_out: Option<&mut BTreeMap<String, CascadeWinner>>,
    animations: &mut Vec<String>,
    diagnostics: &mut Vec<Diagnostic>,
    winners: &BTreeMap<Cow<'_, str>, Candidate<'_>>,
    elem: &ElementState,
    env: &MediaEnv,
) {
    // Pass 1: apply custom properties lazily; skip `Arc::make_mut` when values are unchanged.
    for (prop, cand) in winners {
        if prop.starts_with("--") {
            if cand.decl.important {
                important_props.insert(cand.decl.property.clone());
            }
            let val = resolve_vars_cow(&cand.decl.value, vars);
            if vars.get(cand.decl.property.as_str()).map(String::as_str) != Some(val.as_ref()) {
                Arc::make_mut(vars).insert(cand.decl.property.clone(), val.into_owned());
            }
        }
    }
    let mut ordered: Vec<(&str, &Candidate<'_>)> = winners
        .iter()
        .filter(|(p, _)| !p.starts_with("--"))
        .map(|(p, c)| (p.as_ref(), c))
        .collect();
    ordered.sort_by_key(|(p, _)| (decl_apply_rank(p), *p));
    let mut border_mask = 0_u8;
    let mut ctx = env.unit_context(16.0, style.text.font_size);
    for (prop, cand) in ordered {
        if cand.decl.important {
            important_props.insert(prop.to_owned());
        }
        if prop == "font-size" {
            apply_decl_tracked(
                style,
                &cand.decl.property,
                &cand.decl.value,
                vars,
                ctx,
                elem.is_rtl,
                env.prefers_dark,
                diagnostics,
            );
            ctx = env.unit_context(16.0, style.text.font_size);
        } else {
            if prop == "animation" || prop == "animation-name" {
                let val = resolve_vars_cow(&cand.decl.value, vars);
                if val != "none" {
                    animations.push(val.into_owned());
                }
            }
            border_mask |= apply_decl_tracked(
                style,
                &cand.decl.property,
                &cand.decl.value,
                vars,
                ctx,
                elem.is_rtl,
                env.prefers_dark,
                diagnostics,
            );
        }
        if let Some(out) = winners_out.as_deref_mut() {
            out.insert(
                prop.to_owned(),
                CascadeWinner {
                    property: cand.decl.property.clone(),
                    value: cand.decl.value.clone(),
                    layer: cand.layer_name.map(str::to_owned),
                    specificity: cand.specificity,
                    important: cand.decl.important,
                },
            );
        }
    }
    apply_default_border_colors(style, border_mask);
    apply_tw_ring(style, vars, ctx);
}

pub(super) fn apply_inline_decls_cow(
    style: &mut ComputedStyle,
    vars: &mut Arc<BTreeMap<String, String>>,
    important_props: &mut BTreeSet<String>,
    diagnostics: &mut Vec<Diagnostic>,
    decls: &[Declaration],
    env: &MediaEnv,
    is_rtl: bool,
) {
    // CSS Cascade 5: inline !important > stylesheet !important > inline normal > stylesheet normal.
    let mut winners: BTreeMap<Cow<'_, str>, &Declaration> = BTreeMap::new();
    for decl in decls {
        let key = property_key(&decl.property);
        let replace = winners.get(&key).is_none_or(|prev| decl.important || !prev.important);
        if replace {
            winners.insert(key, decl);
        }
    }
    for (key, decl) in &winners {
        if key.starts_with("--") {
            if !decl.important && important_props.contains(key.as_ref()) {
                continue;
            }
            if decl.important {
                important_props.insert(decl.property.clone());
            }
            let val = resolve_vars_cow(&decl.value, vars);
            if vars.get(decl.property.as_str()).map(String::as_str) != Some(val.as_ref()) {
                Arc::make_mut(vars).insert(decl.property.clone(), val.into_owned());
            }
        }
    }
    let mut ctx = env.unit_context(16.0, style.text.font_size);
    let mut border_mask = 0_u8;
    for (key, decl) in winners {
        if key.starts_with("--") || (!decl.important && important_props.contains(key.as_ref())) {
            continue;
        }
        if decl.important {
            important_props.insert(key.into_owned());
        }
        border_mask |= apply_decl_tracked(
            style,
            &decl.property,
            &decl.value,
            vars,
            ctx,
            is_rtl,
            env.prefers_dark,
            diagnostics,
        );
        if decl.property.eq_ignore_ascii_case("font-size") {
            ctx = env.unit_context(16.0, style.text.font_size);
        }
    }
    if border_mask != 0 {
        apply_default_border_colors(style, border_mask);
    }
    apply_tw_ring(style, vars, ctx);
}
