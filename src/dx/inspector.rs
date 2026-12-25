//! Pure computed-style, cascade-winner, box-model, stacking, and diagnostic inspector.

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

/// Finds winning declarations across rules whose selectors appear in `selectors`.
#[must_use]
pub fn find_cascade_winners(sheet: &Stylesheet, selectors: &[&str]) -> Vec<CascadeWinner> {
    let mut winners: Vec<CascadeWinner> = Vec::new();
    for rule in &sheet.rules {
        if !selectors.contains(&rule.selector.as_str()) {
            continue;
        }
        for decl in &rule.declarations {
            let candidate = CascadeWinner {
                property: decl.property.clone(),
                selector: rule.selector.clone(),
                layer: None,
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
