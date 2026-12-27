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
use super::runtime_anim::{queue_style_animations, queue_style_transitions};
use super::runtime_style::{input_or_node_text, push_unique_diagnostics};
use super::runtime_virtual::build_element_summary;

pub(super) struct LayoutBuildCtx<'a> {
    pub(super) sheet: &'a Stylesheet,
    pub(super) rule_index: &'a RuleIndex,
    pub(super) has_sibling_comb: bool,
    pub(super) has_descendant_pseudo: bool,
    pub(super) reuse_styles: bool,
    pub(super) env: &'a MediaEnv,
    pub(super) pseudo_states: &'a HashMap<NodeId, PseudoState>,
    pub(super) scroll_offsets: &'a HashMap<NodeId, [f32; 2]>,
    pub(super) resize_overrides: &'a HashMap<NodeId, [f32; 2]>,
    #[cfg(feature = "media-svg")]
    pub(super) media_cache: &'a mut super::runtime_media::MediaCache,
    #[cfg(feature = "media-svg")]
    pub(super) dpi_scale: f32,
    pub(super) prev_bounds: &'a HashMap<NodeId, Rect>,
    pub(super) prev_styles: &'a HashMap<NodeId, ComputedStyle>,
    pub(super) anim_scheduler: &'a mut AnimationScheduler,
    pub(super) anim_overrides: &'a BTreeMap<NodeId, BTreeMap<String, AnimValue>>,
    pub(super) started_anims: &'a mut HashSet<(NodeId, String)>,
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
    sibling_pos: (usize, usize, usize, usize),
    is_root: bool,
    ctx: &mut LayoutBuildCtx<'_>,
) -> Result<ElementState> {
    ctx.live_ids.insert(node.node_id);
    let pseudo = ctx.pseudo_states.get(&node.node_id).copied().unwrap_or_default();
    let summary = build_element_summary(node, pseudo, sibling_pos, is_root);
    let (mut style, vars, starting_style) = resolve_or_reuse_style(
        node,
        &summary,
        ancestors,
        prev_siblings,
        parent_style,
        parent_vars,
        ctx,
    );
    apply_runtime_size_overrides(node, &mut style, ctx.resize_overrides);
    if let Some(prev) = ctx.prev_styles.get(&node.node_id) {
        queue_style_transitions(ctx.anim_scheduler, node.node_id, prev, &style);
    } else {
        super::runtime_pseudo_gen::maybe_start_mount_transition(
            ctx.anim_scheduler,
            node.node_id,
            true,
            starting_style.as_deref(),
            &mut style,
        );
    }
    queue_style_animations(ctx.anim_scheduler, ctx.started_anims, ctx.sheet, node.node_id, &style);
    AppState::apply_active_anim_overrides(ctx.anim_overrides, node.node_id, &mut style);

    #[cfg(not(feature = "media-svg"))]
    let node_image = node.image.clone();
    #[cfg(feature = "media-svg")]
    let mut node_image = node.image.clone();
    #[cfg(feature = "media-svg")]
    if node_image.is_none()
        && let Some(markup) = node.svg.as_deref()
    {
        let prev_rect = ctx.prev_bounds.get(&node.node_id).copied().unwrap_or(Rect::ZERO);
        node_image = ctx.media_cache.resolve_svg(markup, &style, prev_rect, ctx.dpi_scale);
    }
    if let Some(img) = node_image.as_ref() {
        ctx.images.insert(node.node_id, Arc::clone(img));
    }
    let marker_text = super::runtime_pseudo_gen::marker_text_for(&style, sibling_pos.2);
    let before_text = style.before_content.clone().filter(|s| !s.is_empty());
    let after_text = style.after_content.clone().filter(|s| !s.is_empty());
    let has_pseudo = marker_text.is_some() || before_text.is_some() || after_text.is_some();
    if node.children.is_empty()
        && node.virtual_rows.is_none()
        && node.virtual_heights.is_none()
        && !has_pseudo
    {
        let (leaf_style, leaf_text) = input_or_node_text(node, style);
        let _ = ctx.tree.upsert_leaf(node.node_id, leaf_style, leaf_text, node_image)?;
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

    let mut child_ancestors = ancestors.to_vec();
    child_ancestors.push(summary.clone());
    let child_ids = super::runtime_pseudo_gen::populate_container_children(
        node,
        &style,
        &vars,
        &child_ancestors,
        marker_text,
        before_text,
        after_text,
        ctx,
    )?;
    if pushed_container {
        ctx.containers.pop();
    }
    let _ = ctx.tree.upsert_container(node.node_id, style, &child_ids)?;
    Ok(summary)
}

fn apply_runtime_size_overrides(
    node: &Node,
    style: &mut ComputedStyle,
    resize_overrides: &HashMap<NodeId, [f32; 2]>,
) {
    if let Some(&[rw, rh]) = resize_overrides.get(&node.node_id) {
        if matches!(style.resize, crate::ir::ResizeMode::Horizontal | crate::ir::ResizeMode::Both) {
            style.width = Some(rw);
        }
        if matches!(style.resize, crate::ir::ResizeMode::Vertical | crate::ir::ResizeMode::Both) {
            style.height = Some(rh);
        }
    }
    if node.kind == super::node::NodeKind::Input
        && node.multiline
        && style.field_sizing_content
        && style.height.is_none()
    {
        let lines = node.value.lines().count().max(1);
        let line_px = style.text.line_height.unwrap_or(style.text.font_size * 1.4);
        #[allow(clippy::cast_precision_loss)]
        {
            style.min_height = Some(style.min_height.unwrap_or(0.0).max((lines as f32) * line_px));
        }
    }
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
) -> (ComputedStyle, Arc<BTreeMap<String, String>>, Option<Box<ComputedStyle>>) {
    if node.has_explicit_style && node.classes.is_empty() && node.style_inline.is_none() {
        return (node.style.clone(), parent_vars.cloned().unwrap_or_default(), None);
    }
    if ctx.reuse_styles
        && let Some(cached) = ctx.style_cache.get(&node.node_id)
    {
        push_unique_diagnostics(&mut ctx.diagnostics, &cached.diagnostics);
        return (cached.style.clone(), Arc::clone(&cached.vars), None);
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
    (resolved.style, resolved.custom_properties, resolved.starting_style)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn populate_children(
    children: &[Node],
    child_ancestors: &[ElementState],
    child_prev: &mut Vec<ElementState>,
    style: &ComputedStyle,
    vars: &Arc<BTreeMap<String, String>>,
    ctx: &mut LayoutBuildCtx<'_>,
    child_ids: &mut Vec<NodeId>,
) -> Result<()> {
    let len = children.len();
    let mut type_counts: HashMap<&str, usize> = HashMap::new();
    for c in children {
        *type_counts.entry(effective_tag(c)).or_insert(0) += 1;
    }
    let mut type_seen: HashMap<&str, usize> = HashMap::new();
    for (i, child) in children.iter().enumerate() {
        let tag = effective_tag(child);
        let t_idx = *type_seen.get(tag).unwrap_or(&0);
        let t_cnt = *type_counts.get(tag).unwrap_or(&1);
        type_seen.insert(tag, t_idx + 1);
        let c_elem = populate_layout_node(
            child,
            child_ancestors,
            child_prev,
            Some(style),
            Some(vars),
            (i, len, t_idx, t_cnt),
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
