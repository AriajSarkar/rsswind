//! Synthetic `::before`, `::after`, and `::marker` pseudo-node generation and `@starting-style`
//! mount-transition helper.

use crate::anim::AnimationScheduler;
use crate::error::Result;
use crate::ir::{ComputedStyle, DisplayMode, ListStyleType, NodeId};

use super::runtime_anim::queue_style_transitions;
use super::runtime_populate::LayoutBuildCtx;
use super::runtime_style::next_synthetic;

/// Returns the generated text for a node's `::marker` pseudo-element, if any.
pub(super) fn marker_text_for(style: &ComputedStyle, type_idx: usize) -> Option<String> {
    if style.before_content.is_some() {
        return None;
    }
    match style.text.list_style_type {
        ListStyleType::None => None,
        ListStyleType::Disc => Some("• ".to_owned()),
        ListStyleType::Circle => Some("◦ ".to_owned()),
        ListStyleType::Square => Some("▪ ".to_owned()),
        ListStyleType::Decimal => Some(format!("{}. ", type_idx + 1)),
    }
}

/// Inserts a synthetic text leaf for `::before`, `::marker`, or `::after` into `child_ids`.
pub(super) fn push_pseudo_leaf(
    parent_style: &ComputedStyle,
    text: String,
    ctx: &mut LayoutBuildCtx<'_>,
    child_ids: &mut Vec<NodeId>,
) -> Result<()> {
    if text.is_empty() {
        return Ok(());
    }
    let sid = next_synthetic(&mut ctx.synthetic_id);
    ctx.live_ids.insert(sid);
    let leaf_style = ComputedStyle {
        display: DisplayMode::InlineBlock,
        flex_shrink: 0.0,
        text: parent_style.text.clone(),
        ..ComputedStyle::default()
    };
    let _ = ctx.tree.upsert_leaf(sid, leaf_style, Some(text), None)?;
    child_ids.push(sid);
    Ok(())
}

/// Queues `@starting-style` mount transitions on a newly mounted node (not in `prev_styles`).
pub(super) fn maybe_start_mount_transition(
    scheduler: &mut AnimationScheduler,
    node_id: NodeId,
    is_new_mount: bool,
    starting: Option<&ComputedStyle>,
    target: &mut ComputedStyle,
) {
    if !is_new_mount {
        return;
    }
    let Some(start) = starting else {
        return;
    };
    if target.transitions.is_empty() {
        return;
    }
    queue_style_transitions(scheduler, node_id, start, target);
    // Start frame 0 from the `@starting-style` snapshot for transitioning properties.
    let copy_all = target.transitions.iter().any(|t| t.property == "all" && t.duration_ms > 0.0);
    for spec in &target.transitions {
        if spec.duration_ms <= 0.0 {
            continue;
        }
        let p = spec.property.as_str();
        if copy_all || p == "opacity" {
            target.opacity = start.opacity;
        }
        if copy_all || p == "background-color" || p == "background" {
            target.background = start.background;
        }
        if copy_all || p == "color" {
            target.text.color = start.text.color;
        }
        if copy_all || p == "transform" {
            target.transform = start.transform;
        }
        if copy_all || p == "width" {
            target.width = start.width;
        }
        if copy_all || p == "height" {
            target.height = start.height;
        }
    }
}

/// Populates children (including virtual lists and synthetic `::marker`/`::before`/`::after`).
#[allow(clippy::too_many_arguments)]
pub(super) fn populate_container_children(
    node: &super::node::Node,
    style: &ComputedStyle,
    vars: &std::sync::Arc<std::collections::BTreeMap<String, String>>,
    child_ancestors: &[crate::css::ElementState],
    marker_text: Option<String>,
    before_text: Option<String>,
    after_text: Option<String>,
    ctx: &mut LayoutBuildCtx<'_>,
) -> Result<Vec<NodeId>> {
    let (mut child_ids, mut child_prev) = (Vec::new(), Vec::new());
    if let Some(m) = marker_text {
        push_pseudo_leaf(style, m, ctx, &mut child_ids)?;
    }
    if let Some(b) = before_text {
        push_pseudo_leaf(style, b, ctx, &mut child_ids)?;
    }
    if node.children.is_empty()
        && node.virtual_rows.is_none()
        && node.virtual_heights.is_none()
        && let (_, Some(own_text)) = super::runtime_style::input_or_node_text(node, style.clone())
    {
        push_pseudo_leaf(style, own_text, ctx, &mut child_ids)?;
    } else if let Some(heights) = node.virtual_heights.as_ref() {
        super::runtime_virtual::populate_virtual_heights(
            node,
            heights,
            child_ancestors,
            &mut child_prev,
            style,
            vars,
            ctx,
            &mut child_ids,
        )?;
    } else if let Some(spec) = node.virtual_rows {
        super::runtime_virtual::populate_virtual_children(
            node,
            spec,
            child_ancestors,
            &mut child_prev,
            style,
            vars,
            ctx,
            &mut child_ids,
        )?;
    } else {
        super::runtime_populate::populate_children(
            &node.children,
            child_ancestors,
            &mut child_prev,
            style,
            vars,
            ctx,
            &mut child_ids,
        )?;
    }
    if let Some(a) = after_text {
        push_pseudo_leaf(style, a, ctx, &mut child_ids)?;
    }
    Ok(child_ids)
}
