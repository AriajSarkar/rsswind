//! Deduplicated `StyleKey` resolution and ancestor/container hashing helpers.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use crate::css::{
    ContainerScope, ElementState, apply_inline_declarations_cow, hash_token, parse_stylesheet,
    resolve_node_style_cow_with_containers,
};
use crate::ir::{ComputedStyle, NodeId, Rect, ResolvedNode};

use super::node::Node;
use super::runtime_cache::{SharedNodeStyle, StyleKey};
use super::runtime_populate::LayoutBuildCtx;
use super::runtime_style::push_unique_diagnostics;

pub(super) fn collect_prev_snapshots(
    resolved: &[ResolvedNode],
    skip: &HashSet<NodeId>,
) -> (HashMap<NodeId, Rect>, HashMap<NodeId, ComputedStyle>) {
    let mut bounds = HashMap::with_capacity(resolved.len());
    let mut styles = HashMap::with_capacity(resolved.len());
    for n in resolved {
        if !skip.contains(&n.id) {
            bounds.insert(n.id, n.bounds);
            styles.insert(n.id, n.style.clone());
        }
    }
    (bounds, styles)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn resolve_or_reuse_style(
    node: &Node,
    summary: &ElementState,
    ancestors: &[ElementState],
    prev_siblings: &[ElementState],
    parent_style: Option<&ComputedStyle>,
    parent_vars: Option<&Arc<BTreeMap<String, String>>>,
    ctx: &mut LayoutBuildCtx<'_>,
) -> (ComputedStyle, Arc<BTreeMap<String, String>>, Option<Box<ComputedStyle>>) {
    if node.has_explicit_style && node.classes.is_empty() && node.style_inline.is_none() {
        return (node.style.clone(), parent_vars.cloned().unwrap_or_default(), None);
    }
    if ctx.reuse_styles
        && let Some(cached) = ctx.style_cache.get_node(node.node_id)
    {
        push_unique_diagnostics(&mut ctx.diagnostics, &cached.diagnostics);
        return ((*cached.style).clone(), Arc::clone(&cached.vars), None);
    }
    let can_dedup = !ctx.has_sibling_comb && !ctx.has_descendant_pseudo;
    let key = can_dedup.then(|| {
        let p_style = parent_style.map_or(0, |s| std::ptr::from_ref(s) as usize);
        let p_vars = parent_vars.map_or(0, |v| Arc::as_ptr(v) as usize);
        StyleKey::new(
            summary,
            node.style_inline.as_deref(),
            p_style,
            p_vars,
            hash_containers(ctx.containers),
            hash_ancestors(ancestors),
            ctx.has_exact_nth,
        )
    });
    if let Some(k) = key.as_ref()
        && let Some(shared) = ctx.style_cache.get_by_key(k)
    {
        push_unique_diagnostics(&mut ctx.diagnostics, &shared.diagnostics);
        let out_style = (*shared.style).clone();
        let out_vars = Arc::clone(&shared.vars);
        if ctx.reuse_styles {
            ctx.style_cache.insert_node(node.node_id, shared);
        }
        return (out_style, out_vars, None);
    }
    let mut elem = summary.clone();
    elem.ancestors = ancestors.to_vec();
    elem.prev_siblings = prev_siblings.to_vec();
    if ctx.has_descendant_pseudo && !node.children.is_empty() {
        elem.descendants = super::runtime_virtual::build_descendants(node, ctx.pseudo_states);
    }
    let mut resolved = resolve_node_style_cow_with_containers(
        ctx.sheet,
        ctx.rule_index,
        &elem,
        parent_style,
        parent_vars,
        ctx.env,
        ctx.containers,
        ctx.candidate_buf,
    );
    if let Some(inline_css) = node.style_inline.as_deref() {
        let decls = if let Some(hit) = ctx.inline_cache.get(inline_css) {
            hit
        } else {
            let parsed = parse_stylesheet(&format!("* {{ {inline_css} }}"))
                .ok()
                .and_then(|p| p.rules.into_iter().next())
                .map_or_else(Vec::new, |r| r.declarations);
            ctx.inline_cache.insert(inline_css.to_owned(), parsed)
        };
        if !decls.is_empty() {
            apply_inline_declarations_cow(&mut resolved, decls, ctx.env, false);
        }
    }
    push_unique_diagnostics(&mut ctx.diagnostics, &resolved.diagnostics);
    let shared = SharedNodeStyle {
        style: Arc::new(resolved.style),
        vars: resolved.custom_properties,
        diagnostics: resolved.diagnostics,
    };
    let out_style = (*shared.style).clone();
    let out_vars = Arc::clone(&shared.vars);
    let has_starting = resolved.starting_style.is_some();
    if let Some(k) = key
        && !has_starting
    {
        ctx.style_cache.insert_by_key(k, shared.clone());
    }
    if ctx.reuse_styles {
        ctx.style_cache.insert_node(node.node_id, shared);
    }
    (out_style, out_vars, resolved.starting_style)
}

fn hash_containers(containers: &[ContainerScope]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325_u64;
    for c in containers {
        h ^= u64::from(c.width.to_bits());
        h = h.wrapping_mul(0x0100_0000_01b3);
        h ^= u64::from(c.height.to_bits());
        h = h.wrapping_mul(0x0100_0000_01b3);
        for name in &c.names {
            h ^= hash_token(name);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
    }
    h
}

fn hash_ancestors(ancestors: &[ElementState]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325_u64;
    for a in ancestors {
        h ^= hash_token(&a.tag);
        h = h.wrapping_mul(0x0100_0000_01b3);
        for cls in &a.classes {
            h ^= hash_token(cls);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        h ^= u64::from(a.hover) | (u64::from(a.focus) << 1) | (u64::from(a.active) << 2);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}
