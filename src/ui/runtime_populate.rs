//! Recursive node style resolution, container tracking, animation, and `LayoutTree` reconciliation.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use crate::anim::{AnimValue, AnimationScheduler};
use crate::css::{
    ContainerScope, Declaration, ElementState, MediaEnv, RuleIndex, Stylesheet,
    apply_inline_declarations_cow, parse_stylesheet, resolve_node_style_cow_with_containers,
};
use crate::error::Result;
use crate::ir::{ComputedStyle, ContainerType, Diagnostic, NodeId, Rect, RgbaImage};
use crate::layout::LayoutTree;

use super::events::PseudoState;
use super::node::Node;
use super::query::effective_tag;
use super::runtime::{AppState, CachedNodeStyle};
use super::runtime_anim::queue_style_transitions;
use super::runtime_style::{
    input_or_node_text, next_synthetic, push_unique_diagnostics, spacer_style,
};
use super::virtual_rows::VirtualRows;

pub(super) struct LayoutBuildCtx<'a> {
    pub(super) sheet: &'a Stylesheet,
    pub(super) rule_index: &'a RuleIndex,
    pub(super) has_sibling_comb: bool,
    pub(super) reuse_styles: bool,
    pub(super) env: &'a MediaEnv,
    pub(super) pseudo_states: &'a HashMap<NodeId, PseudoState>,
    pub(super) scroll_offsets: &'a HashMap<NodeId, [f32; 2]>,
    pub(super) prev_bounds: &'a HashMap<NodeId, Rect>,
    pub(super) prev_styles: &'a HashMap<NodeId, ComputedStyle>,
    pub(super) anim_scheduler: &'a mut AnimationScheduler,
    pub(super) anim_overrides: &'a BTreeMap<NodeId, BTreeMap<String, AnimValue>>,
    pub(super) inline_cache: &'a mut HashMap<String, Vec<Declaration>>,
    pub(super) style_cache: &'a mut HashMap<NodeId, CachedNodeStyle>,
    pub(super) candidate_buf: &'a mut Vec<usize>,
    pub(super) live_ids: &'a mut HashSet<NodeId>,
    pub(super) containers: &'a mut Vec<ContainerScope>,
    pub(super) synthetic_id: u64,
    pub(super) images: HashMap<NodeId, Arc<RgbaImage>>,
    pub(super) diagnostics: Vec<Diagnostic>,
    pub(super) tree: &'a mut LayoutTree,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn populate_layout_node(
    node: &Node,
    ancestors: &[ElementState],
    prev_siblings: &[ElementState],
    parent_style: Option<&ComputedStyle>,
    parent_vars: Option<&Arc<BTreeMap<String, String>>>,
    is_first: bool,
    is_last: bool,
    is_root: bool,
    ctx: &mut LayoutBuildCtx<'_>,
) -> Result<ElementState> {
    ctx.live_ids.insert(node.node_id);
    let pseudo = ctx.pseudo_states.get(&node.node_id).copied().unwrap_or_default();
    let summary = ElementState {
        tag: effective_tag(node).to_owned(),
        id: node.element_id.clone(),
        classes: node.classes.clone(),
        attrs: node.attrs.clone(),
        hover: pseudo.hovered,
        focus: pseudo.focused,
        focus_visible: pseudo.focus_visible,
        active: pseudo.active,
        disabled: node.disabled,
        checked: node.checked.unwrap_or(false),
        is_first_child: is_first,
        is_last_child: is_last,
        is_root,
        is_rtl: false,
        ancestors: Vec::new(),
        prev_siblings: Vec::new(),
    };
    let (mut style, vars) = resolve_or_reuse_style(
        node,
        &summary,
        ancestors,
        prev_siblings,
        parent_style,
        parent_vars,
        ctx,
    );
    if let Some(prev) = ctx.prev_styles.get(&node.node_id) {
        queue_style_transitions(ctx.anim_scheduler, node.node_id, prev, &style);
    }
    AppState::apply_active_anim_overrides(ctx.anim_overrides, node.node_id, &mut style);

    if let Some(img) = node.image.as_ref() {
        ctx.images.insert(node.node_id, Arc::clone(img));
    }
    if node.children.is_empty() && node.virtual_rows.is_none() {
        let (leaf_style, leaf_text) = input_or_node_text(node, style);
        let _ = ctx.tree.upsert_leaf(node.node_id, leaf_style, leaf_text, node.image.clone())?;
        return Ok(summary);
    }

    let pushed_container = style.container_type != ContainerType::Normal;
    if pushed_container {
        let prev_rect = ctx.prev_bounds.get(&node.node_id).copied().unwrap_or(Rect::ZERO);
        ctx.containers.push(ContainerScope {
            names: style.container_names.clone(),
            width: if prev_rect.width > 0.0 {
                prev_rect.width
            } else {
                ctx.env.viewport_width
            },
            height: if prev_rect.height > 0.0 {
                prev_rect.height
            } else {
                ctx.env.viewport_height
            },
            container_type: style.container_type,
        });
    }

    let (mut child_ancestors, mut child_ids, mut child_prev) =
        (ancestors.to_vec(), Vec::new(), Vec::new());
    child_ancestors.push(summary.clone());
    if let Some(spec) = node.virtual_rows {
        populate_virtual_children(
            node,
            spec,
            &child_ancestors,
            &mut child_prev,
            &style,
            &vars,
            ctx,
            &mut child_ids,
        )?;
    } else {
        populate_children(
            &node.children,
            &child_ancestors,
            &mut child_prev,
            &style,
            &vars,
            ctx,
            &mut child_ids,
        )?;
    }
    if pushed_container {
        ctx.containers.pop();
    }
    let _ = ctx.tree.upsert_container(node.node_id, style, &child_ids)?;
    Ok(summary)
}

#[allow(clippy::too_many_arguments)]
fn resolve_or_reuse_style(
    node: &Node,
    summary: &ElementState,
    ancestors: &[ElementState],
    prev_siblings: &[ElementState],
    parent_style: Option<&ComputedStyle>,
    parent_vars: Option<&Arc<BTreeMap<String, String>>>,
    ctx: &mut LayoutBuildCtx<'_>,
) -> (ComputedStyle, Arc<BTreeMap<String, String>>) {
    if node.has_explicit_style && node.classes.is_empty() && node.style_inline.is_none() {
        return (node.style.clone(), parent_vars.cloned().unwrap_or_default());
    }
    if ctx.reuse_styles
        && let Some(cached) = ctx.style_cache.get(&node.node_id)
    {
        push_unique_diagnostics(&mut ctx.diagnostics, &cached.diagnostics);
        return (cached.style.clone(), Arc::clone(&cached.vars));
    }
    let mut elem = summary.clone();
    elem.ancestors = ancestors.to_vec();
    elem.prev_siblings = prev_siblings.to_vec();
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
        let decls = ctx.inline_cache.entry(inline_css.to_owned()).or_insert_with(|| {
            parse_stylesheet(&format!("* {{ {inline_css} }}"))
                .ok()
                .and_then(|p| p.rules.into_iter().next())
                .map_or_else(Vec::new, |r| r.declarations)
        });
        if !decls.is_empty() {
            apply_inline_declarations_cow(&mut resolved, decls, ctx.env, false);
        }
    }
    push_unique_diagnostics(&mut ctx.diagnostics, &resolved.diagnostics);
    if ctx.reuse_styles {
        ctx.style_cache.insert(
            node.node_id,
            CachedNodeStyle {
                style: resolved.style.clone(),
                vars: Arc::clone(&resolved.custom_properties),
                diagnostics: resolved.diagnostics,
            },
        );
    }
    (resolved.style, resolved.custom_properties)
}

#[allow(clippy::too_many_arguments)]
fn populate_virtual_children(
    node: &Node,
    spec: VirtualRows,
    child_ancestors: &[ElementState],
    child_prev: &mut Vec<ElementState>,
    style: &ComputedStyle,
    vars: &Arc<BTreeMap<String, String>>,
    ctx: &mut LayoutBuildCtx<'_>,
    child_ids: &mut Vec<NodeId>,
) -> Result<()> {
    let vh = ctx.prev_bounds.get(&node.node_id).map_or(spec.viewport_height, |r| r.height);
    let scroll_y = ctx.scroll_offsets.get(&node.node_id).copied().unwrap_or([0.0, 0.0])[1];
    let win = spec.window_at(scroll_y, vh);
    if win.top_spacer > 0.0 {
        let sid = next_synthetic(&mut ctx.synthetic_id);
        ctx.live_ids.insert(sid);
        let _ = ctx.tree.upsert_leaf(sid, spacer_style(win.top_spacer), None, None)?;
        child_ids.push(sid);
    }
    let slice = if node.children.len() == spec.total_count {
        node.children.get(win.visible_range.clone()).unwrap_or(&node.children)
    } else {
        &node.children
    };
    populate_children(slice, child_ancestors, child_prev, style, vars, ctx, child_ids)?;
    if win.bottom_spacer > 0.0 {
        let sid = next_synthetic(&mut ctx.synthetic_id);
        ctx.live_ids.insert(sid);
        let _ = ctx.tree.upsert_leaf(sid, spacer_style(win.bottom_spacer), None, None)?;
        child_ids.push(sid);
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn populate_children(
    children: &[Node],
    child_ancestors: &[ElementState],
    child_prev: &mut Vec<ElementState>,
    style: &ComputedStyle,
    vars: &Arc<BTreeMap<String, String>>,
    ctx: &mut LayoutBuildCtx<'_>,
    child_ids: &mut Vec<NodeId>,
) -> Result<()> {
    let len = children.len();
    for (i, child) in children.iter().enumerate() {
        let c_elem = populate_layout_node(
            child,
            child_ancestors,
            child_prev,
            Some(style),
            Some(vars),
            i == 0,
            i + 1 == len,
            false,
            ctx,
        )?;
        child_ids.push(child.node_id);
        if ctx.has_sibling_comb {
            child_prev.push(c_elem);
        }
    }
    Ok(())
}
