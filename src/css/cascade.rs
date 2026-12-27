//! CSS Cascade 5 layer ordering, specificity resolution, inheritance, and `@starting-style`.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use crate::ir::{ComputedStyle, Diagnostic};

use super::Stylesheet;
use super::cascade_apply::{apply_inline_decls_cow, apply_winner_set_cow, collect_winners};
use super::cascade_pseudo::apply_pseudo_element_rules;
use super::media::{ContainerQuery, ContainerScope, MediaEnv};
use super::palette::build_theme_map;
use super::rule_index::RuleIndex;
use super::selector::{ElementState, Specificity};
use super::tw_map_misc::inherit_from_parent;

/// Rule annotated with its enclosing cascade context (`@layer`, `@media`, `@container`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CascadeRule {
    pub selector: String,
    pub declarations: Vec<super::Declaration>,
    pub layer: Option<String>,
    pub media: Vec<String>,
    pub supports: Vec<String>,
    pub containers: Vec<ContainerQuery>,
    pub starting_style: bool,
    pub source_order: usize,
}

/// Winning declaration metadata for `DevTools` / inspector display.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CascadeWinner {
    pub property: String,
    pub value: String,
    pub layer: Option<String>,
    pub specificity: Specificity,
    pub important: bool,
}

/// Resolved style output for a single element.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedStyle {
    pub style: ComputedStyle,
    pub custom_properties: BTreeMap<String, String>,
    pub important_props: BTreeSet<String>,
    pub winners: BTreeMap<String, CascadeWinner>,
    pub animations: Vec<String>,
    pub diagnostics: Vec<Diagnostic>,
    pub starting_style: Option<Box<ComputedStyle>>,
}

/// Resolved style output sharing inherited custom properties via copy-on-write [`Arc`].
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedStyleCow {
    pub style: ComputedStyle,
    pub custom_properties: Arc<BTreeMap<String, String>>,
    pub important_props: BTreeSet<String>,
    pub animations: Vec<String>,
    pub diagnostics: Vec<Diagnostic>,
    pub starting_style: Option<Box<ComputedStyle>>,
}

/// Resolves `elem`'s final [`ComputedStyle`] from `sheet`, `parent`, and `env`.
#[must_use]
pub fn resolve_node_style(
    sheet: &Stylesheet,
    elem: &ElementState,
    parent: Option<&ComputedStyle>,
    env: &MediaEnv,
) -> ResolvedStyle {
    resolve_node_style_with_vars(sheet, elem, parent, None, env)
}
/// Resolves `elem`'s final [`ComputedStyle`], inheriting `parent_vars` custom properties.
#[must_use]
pub fn resolve_node_style_with_vars(
    sheet: &Stylesheet,
    elem: &ElementState,
    parent: Option<&ComputedStyle>,
    parent_vars: Option<&BTreeMap<String, String>>,
    env: &MediaEnv,
) -> ResolvedStyle {
    let parent_arc = parent_vars.map(|v| Arc::new(v.clone()));
    let mut candidate_buf = Vec::new();
    let (res, winners) = resolve_impl(
        sheet,
        None,
        elem,
        parent,
        parent_arc.as_ref(),
        env,
        &[],
        true,
        &mut candidate_buf,
    );
    ResolvedStyle {
        style: res.style,
        custom_properties: Arc::unwrap_or_clone(res.custom_properties),
        important_props: res.important_props,
        winners,
        animations: res.animations,
        diagnostics: res.diagnostics,
        starting_style: res.starting_style,
    }
}
/// Fast indexed variant of [`resolve_node_style_with_vars`] using a pre-built [`RuleIndex`].
#[must_use]
pub fn resolve_node_style_indexed(
    sheet: &Stylesheet,
    index: &RuleIndex,
    elem: &ElementState,
    parent: Option<&ComputedStyle>,
    parent_vars: Option<&BTreeMap<String, String>>,
    env: &MediaEnv,
) -> ResolvedStyle {
    let parent_arc = parent_vars.map(|v| Arc::new(v.clone()));
    let mut candidate_buf = Vec::new();
    let (res, winners) = resolve_impl(
        sheet,
        Some(index),
        elem,
        parent,
        parent_arc.as_ref(),
        env,
        &[],
        true,
        &mut candidate_buf,
    );
    ResolvedStyle {
        style: res.style,
        custom_properties: Arc::unwrap_or_clone(res.custom_properties),
        important_props: res.important_props,
        winners,
        animations: res.animations,
        diagnostics: res.diagnostics,
        starting_style: res.starting_style,
    }
}
/// Copy-on-write indexed style resolution sharing `parent_vars` via [`Arc`] and reusing
/// `candidate_buf` across sibling/descendant nodes without allocating winner metadata.
#[must_use]
pub fn resolve_node_style_cow(
    sheet: &Stylesheet,
    index: &RuleIndex,
    elem: &ElementState,
    parent: Option<&ComputedStyle>,
    parent_vars: Option<&Arc<BTreeMap<String, String>>>,
    env: &MediaEnv,
    candidate_buf: &mut Vec<usize>,
) -> ResolvedStyleCow {
    resolve_node_style_cow_with_containers(
        sheet,
        index,
        elem,
        parent,
        parent_vars,
        env,
        &[],
        candidate_buf,
    )
}
/// Copy-on-write indexed style resolution evaluating `@container` rules against `containers`.
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn resolve_node_style_cow_with_containers(
    sheet: &Stylesheet,
    index: &RuleIndex,
    elem: &ElementState,
    parent: Option<&ComputedStyle>,
    parent_vars: Option<&Arc<BTreeMap<String, String>>>,
    env: &MediaEnv,
    containers: &[ContainerScope],
    candidate_buf: &mut Vec<usize>,
) -> ResolvedStyleCow {
    resolve_impl(
        sheet,
        Some(index),
        elem,
        parent,
        parent_vars,
        env,
        containers,
        false,
        candidate_buf,
    )
    .0
}

#[allow(clippy::too_many_arguments)]
fn resolve_impl(
    sheet: &Stylesheet,
    index: Option<&RuleIndex>,
    elem: &ElementState,
    parent: Option<&ComputedStyle>,
    parent_vars: Option<&Arc<BTreeMap<String, String>>>,
    env: &MediaEnv,
    containers: &[ContainerScope],
    track_winners: bool,
    candidate_buf: &mut Vec<usize>,
) -> (ResolvedStyleCow, BTreeMap<String, CascadeWinner>) {
    let mut vars = parent_vars
        .map(Arc::clone)
        .or_else(|| index.map(|idx| Arc::clone(&idx.theme_vars)))
        .unwrap_or_else(|| Arc::new(build_theme_map(sheet)));
    let mut style = inherit_from_parent(parent);
    let mut important_props = BTreeSet::new();
    let mut winners_out = BTreeMap::new();
    let (mut diagnostics, mut animations) = (Vec::new(), Vec::new());

    let winners_normal = collect_winners(sheet, index, elem, env, containers, false, candidate_buf);
    apply_winner_set_cow(
        &mut style,
        &mut vars,
        &mut important_props,
        track_winners.then_some(&mut winners_out),
        &mut animations,
        &mut diagnostics,
        &winners_normal,
        elem,
        env,
    );
    apply_pseudo_element_rules(
        sheet,
        index,
        candidate_buf,
        elem,
        env,
        containers,
        &vars,
        &mut style,
    );

    let starting_winners =
        collect_winners(sheet, index, elem, env, containers, true, candidate_buf);
    let starting_style = (!starting_winners.is_empty()).then(|| {
        let (mut st_style, mut st_vars) = (style.clone(), Arc::clone(&vars));
        let (mut st_imp, mut st_diag, mut st_anim) = (BTreeSet::new(), Vec::new(), Vec::new());
        apply_winner_set_cow(
            &mut st_style,
            &mut st_vars,
            &mut st_imp,
            None,
            &mut st_anim,
            &mut st_diag,
            &starting_winners,
            elem,
            env,
        );
        Box::new(st_style)
    });

    (
        ResolvedStyleCow {
            style,
            custom_properties: vars,
            important_props,
            animations,
            diagnostics,
            starting_style,
        },
        winners_out,
    )
}

/// Applies inline declarations (e.g. `style="color: red; padding: 8px"`) onto [`ResolvedStyle`].
pub fn apply_inline_declarations(
    resolved: &mut ResolvedStyle,
    decls: &[super::Declaration],
    env: &MediaEnv,
    is_rtl: bool,
) {
    let mut vars = Arc::new(std::mem::take(&mut resolved.custom_properties));
    apply_inline_decls_cow(
        &mut resolved.style,
        &mut vars,
        &mut resolved.important_props,
        &mut resolved.diagnostics,
        decls,
        env,
        is_rtl,
    );
    resolved.custom_properties = Arc::unwrap_or_clone(vars);
}

/// Applies inline declarations onto [`ResolvedStyleCow`] without cloning unchanged `--*` maps.
pub fn apply_inline_declarations_cow(
    resolved: &mut ResolvedStyleCow,
    decls: &[super::Declaration],
    env: &MediaEnv,
    is_rtl: bool,
) {
    apply_inline_decls_cow(
        &mut resolved.style,
        &mut resolved.custom_properties,
        &mut resolved.important_props,
        &mut resolved.diagnostics,
        decls,
        env,
        is_rtl,
    );
}
