//! Backend-agnostic `DisplayList` types and CSS stacking-order command builder.

use std::collections::HashMap;
use std::sync::Arc;

use crate::ir::{
    Borders, BoxShadow, Color, CornerRadii, DropShadow, Gradient, MaskSpec, NodeId, ObjectFit,
    Outline, Rect, ResolvedNode, RgbaImage, ScrollbarStyle, StackingItem, TextAaMode, TextStyle,
    Transform2D,
};

use super::color_math::HueArc;
use super::display_list_geom::is_command_visible_in;
use super::display_list_stack::{emit_context_subtree, emit_single_node};

/// Backend-agnostic draw command emitted from a resolved CSS stacking tree.
#[derive(Debug, Clone, PartialEq)]
pub enum DrawCommand {
    Clear(Color),
    BackdropBlur {
        rect: Rect,
        radii: CornerRadii,
        blur_radius: f32,
        clip: Option<Rect>,
    },
    BoxShadow {
        rect: Rect,
        radii: CornerRadii,
        shadow: BoxShadow,
        clip: Option<Rect>,
    },
    FillRect {
        rect: Rect,
        radii: CornerRadii,
        color: Color,
        clip: Option<Rect>,
    },
    FillGradient {
        rect: Rect,
        radii: CornerRadii,
        gradient: Gradient,
        arc: HueArc,
        clip: Option<Rect>,
    },
    Border {
        rect: Rect,
        radii: CornerRadii,
        borders: Borders,
        clip: Option<Rect>,
    },
    Outline {
        rect: Rect,
        radii: CornerRadii,
        outline: Outline,
        clip: Option<Rect>,
    },
    TextRun {
        bounds: Rect,
        text: String,
        style: TextStyle,
        aa_mode: TextAaMode,
        clip: Option<Rect>,
    },
    Image {
        rect: Rect,
        radii: CornerRadii,
        image: Arc<RgbaImage>,
        object_fit: ObjectFit,
        clip: Option<Rect>,
    },
    OverlayScrollbar {
        viewport: Rect,
        content_height: f32,
        scroll_y: f32,
        style: ScrollbarStyle,
        hovered: bool,
        clip: Option<Rect>,
    },
    BeginLayer {
        opacity: f32,
        blur_radius: f32,
        mask: MaskSpec,
        mask_rect: Rect,
        drop_shadows: Vec<DropShadow>,
        clip_rect: Option<Rect>,
        clip_radii: Option<(Rect, CornerRadii)>,
        transform: Transform2D,
    },
    EndLayer,
}

/// Immutable list of backend-agnostic draw commands for one rendered frame.
#[derive(Debug, Clone, PartialEq)]
pub struct DisplayList {
    pub width: u32,
    pub height: u32,
    pub commands: Vec<DrawCommand>,
}

impl DrawCommand {
    /// Returns `false` when this draw command's padded bounds or clip miss `viewport`.
    #[must_use]
    pub fn is_visible_in(&self, viewport: Rect) -> bool {
        is_command_visible_in(self, viewport)
    }
}

/// Builds a [`DisplayList`] in CSS stacking order with `BeginLayer`/`EndLayer` wrapping full
/// stacking subtrees so opacity, blur, masks, drop shadows, rounded clips, and transforms affect
/// both parent and descendant nodes together.
#[must_use]
pub fn build_display_list(
    width: u32,
    height: u32,
    clear_color: Color,
    nodes: &[ResolvedNode],
    stacking_order: &[StackingItem],
    hovered_scrollbars: &[NodeId],
) -> DisplayList {
    let by_id: HashMap<NodeId, &ResolvedNode> = nodes.iter().map(|n| (n.id, n)).collect();
    let order_map: HashMap<NodeId, &StackingItem> =
        stacking_order.iter().map(|item| (item.node_id, item)).collect();
    let mut commands = Vec::with_capacity(stacking_order.len().saturating_mul(4) + 1);
    commands.push(DrawCommand::Clear(clear_color));

    let roots: Vec<&ResolvedNode> = nodes
        .iter()
        .filter(|n| n.parent.is_none_or(|p| !by_id.contains_key(&p)))
        .collect();
    if roots.iter().any(|r| !order_map.contains_key(&r.id)) {
        for item in stacking_order {
            if let Some(&node) = by_id.get(&item.node_id) {
                emit_single_node(&mut commands, node, item, hovered_scrollbars);
            }
        }
    } else {
        for root in roots {
            emit_context_subtree(&mut commands, root, &by_id, &order_map, hovered_scrollbars);
        }
    }

    DisplayList {
        width,
        height,
        commands,
    }
}
