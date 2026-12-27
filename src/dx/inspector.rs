//! Pure computed-style, cascade-winner, box-model, stacking, and diagnostic inspector.

use super::inspector_spec::selector_list_specificity;
use crate::css::Stylesheet;
use crate::ir::{
    Color, ComputedStyle, Diagnostic, EdgeSizes, NodeId, Rect, ResolvedNode, StackingItem,
};

/// Computed CSS box-model rectangles in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BoxModel {
    pub margin_rect: Rect,
    pub border_rect: Rect,
    pub padding_rect: Rect,
    pub content_rect: Rect,
    pub margin: EdgeSizes,
    pub border: EdgeSizes,
    pub padding: EdgeSizes,
}

/// Winning CSS declaration record surfaced by the inspector.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CascadeWinner {
    pub property: String,
    pub selector: String,
    pub layer: Option<String>,
    pub important: bool,
    pub value: String,
}

/// Translucent rectangle ready for rendering an inspector overlay layer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InspectorOverlayBox {
    pub rect: Rect,
    pub color: Color,
    pub label: &'static str,
}

/// Complete inspection payload for a single resolved node.
#[derive(Debug, Clone, PartialEq)]
pub struct InspectorSnapshot {
    pub node_id: NodeId,
    pub box_model: BoxModel,
    pub stacking_z_index: i32,
    pub creates_stacking_context: bool,
    pub paint_order: u32,
    pub style: ComputedStyle,
    pub winners: Vec<CascadeWinner>,
    pub diagnostics: Vec<Diagnostic>,
}

/// Computes `margin`, `border`, `padding`, and `content` rectangles from a [`ResolvedNode`].
#[must_use]
pub fn compute_box_model(node: &ResolvedNode) -> BoxModel {
    let border = EdgeSizes {
        top: node.style.borders.top.width.max(0.0),
        right: node.style.borders.right.width.max(0.0),
        bottom: node.style.borders.bottom.width.max(0.0),
        left: node.style.borders.left.width.max(0.0),
    };
    let padding = EdgeSizes {
        top: node.style.padding.top.max(0.0),
        right: node.style.padding.right.max(0.0),
        bottom: node.style.padding.bottom.max(0.0),
        left: node.style.padding.left.max(0.0),
    };
    let margin = node.style.margin;
    let border_rect = node.bounds;
    let padding_rect = inset_rect(border_rect, border);
    let content_rect = inset_rect(padding_rect, padding);
    let margin_rect = outset_rect(border_rect, margin);
    BoxModel {
        margin_rect,
        border_rect,
        padding_rect,
        content_rect,
        margin,
        border,
        padding,
    }
}

/// Builds an [`InspectorSnapshot`] for `target` if present in `resolved`.
#[must_use]
pub fn inspect_node(
    resolved: &[ResolvedNode],
    stacking: &[StackingItem],
    target: NodeId,
    winners: Vec<CascadeWinner>,
    diagnostics: Vec<Diagnostic>,
) -> Option<InspectorSnapshot> {
    let node = resolved.iter().find(|n| n.id == target)?;
    let layer = stacking.iter().find(|item| item.node_id == target);
    Some(InspectorSnapshot {
        node_id: target,
        box_model: compute_box_model(node),
        stacking_z_index: layer.map_or(node.style.z_index.unwrap_or(0), |s| s.z_index),
        creates_stacking_context: layer.is_some_and(|s| s.creates_context),
        paint_order: layer.map_or(0, |s| s.paint_order),
        style: node.style.clone(),
        winners,
        diagnostics,
    })
}

/// Generates translucent overlay boxes ordered margin → border → padding → content.
#[must_use]
pub fn overlay_boxes(snapshot: &InspectorSnapshot) -> Vec<InspectorOverlayBox> {
    let bm = snapshot.box_model;
    vec![
        InspectorOverlayBox {
            rect: bm.margin_rect,
            color: Color::from_srgb_u8(249, 115, 22, 56),
            label: "margin",
        },
        InspectorOverlayBox {
            rect: bm.border_rect,
            color: Color::from_srgb_u8(234, 179, 8, 64),
            label: "border",
        },
        InspectorOverlayBox {
            rect: bm.padding_rect,
            color: Color::from_srgb_u8(34, 197, 94, 64),
            label: "padding",
        },
        InspectorOverlayBox {
            rect: bm.content_rect,
            color: Color::from_srgb_u8(59, 130, 246, 80),
            label: "content",
        },
    ]
}

/// Finds winning declarations across `cascade_rules` (with `@layer`, specificity, `!important`,
/// and source order), falling back to legacy `sheet.rules` when `cascade_rules` is empty.
#[must_use]
pub fn find_cascade_winners(sheet: &Stylesheet, selectors: &[&str]) -> Vec<CascadeWinner> {
    if !sheet.cascade_rules.is_empty() {
        let layer_count = sheet.layers.len();
        let mut decls = Vec::new();
        for rule in &sheet.cascade_rules {
            if !selectors.contains(&rule.selector.as_str()) {
                continue;
            }
            let spec = selector_list_specificity(&rule.selector);
            let pos = rule
                .layer
                .as_deref()
                .map(|name| sheet.layers.iter().position(|l| l == name).unwrap_or(layer_count));
            for decl in &rule.declarations {
                let layer_rank = if decl.important {
                    pos.map_or(0, |p| layer_count.saturating_sub(p) + 1)
                } else {
                    pos.unwrap_or(usize::MAX)
                };
                decls.push(((decl.important, layer_rank, spec, rule.source_order), rule, decl));
            }
        }
        decls.sort_by_key(|(key, _, _)| *key);
        let mut winners: Vec<CascadeWinner> = Vec::new();
        for (_, rule, decl) in decls {
            let candidate = CascadeWinner {
                property: decl.property.clone(),
                selector: rule.selector.clone(),
                layer: rule.layer.clone(),
                important: decl.important,
                value: decl.value.clone(),
            };
            if let Some(existing) = winners.iter_mut().find(|w| w.property == decl.property) {
                *existing = candidate;
            } else {
                winners.push(candidate);
            }
        }
        return winners;
    }
    let mut winners: Vec<CascadeWinner> = Vec::new();
    for rule in &sheet.rules {
        if selectors.contains(&rule.selector.as_str()) {
            push_rule_winners(&mut winners, &rule.selector, None, &rule.declarations);
        }
    }
    winners
}

fn push_rule_winners(
    winners: &mut Vec<CascadeWinner>,
    selector: &str,
    layer: Option<&str>,
    decls: &[crate::css::Declaration],
) {
    for decl in decls {
        let candidate = CascadeWinner {
            property: decl.property.clone(),
            selector: selector.to_owned(),
            layer: layer.map(str::to_owned),
            important: decl.important,
            value: decl.value.clone(),
        };
        if let Some(existing) = winners.iter_mut().find(|w| w.property == decl.property) {
            if candidate.important || !existing.important {
                *existing = candidate;
            }
        } else {
            winners.push(candidate);
        }
    }
}

/// Resolves exact winning declarations for a live `target` node using `resolve_node_style`
/// (CSS Cascade 5: `@layer`, `@media`, `@supports`, specificity, `!important`, source order).
#[must_use]
pub fn find_node_cascade_winners(app: &crate::ui::AppState, target: NodeId) -> Vec<CascadeWinner> {
    let Some(elem) = app.element_state_for_node(target) else {
        return Vec::new();
    };
    let sheet = app.effective_stylesheet();
    let resolved = crate::css::resolve_node_style(sheet, &elem, None, app.media_env());
    let mut winners: Vec<CascadeWinner> = resolved
        .winners
        .into_values()
        .map(|w| CascadeWinner {
            property: w.property,
            selector: String::new(),
            layer: w.layer,
            important: w.important,
            value: w.value,
        })
        .collect();
    // Attach matching selector label when unambiguously identifiable in `cascade_rules`.
    let env = app.media_env();
    for w in &mut winners {
        if let Some(rule) = sheet.cascade_rules.iter().rev().find(|r| {
            r.layer == w.layer
                && r.media.iter().all(|m| crate::css::matches_media(m, env))
                && crate::css::match_selector_list(&r.selector, &elem, &sheet.custom_variants)
                    .is_some()
                && r.declarations.iter().any(|d| {
                    d.property == w.property && d.value == w.value && d.important == w.important
                })
        }) {
            w.selector.clone_from(&rule.selector);
        }
    }
    winners
}

fn inset_rect(rect: Rect, edges: EdgeSizes) -> Rect {
    Rect {
        x: rect.x + edges.left,
        y: rect.y + edges.top,
        width: (rect.width - edges.left - edges.right).max(0.0),
        height: (rect.height - edges.top - edges.bottom).max(0.0),
    }
}

fn outset_rect(rect: Rect, edges: EdgeSizes) -> Rect {
    Rect {
        x: rect.x - edges.left,
        y: rect.y - edges.top,
        width: (rect.width + edges.left + edges.right).max(0.0),
        height: (rect.height + edges.top + edges.bottom).max(0.0),
    }
}
