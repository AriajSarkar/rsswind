//! Backend-agnostic `DisplayList` types and CSS stacking-order command builder.

use std::collections::HashMap;
use std::sync::Arc;

use crate::ir::{
    BgAttachment, BgRepeat, BgSize, BlendMode, Borders, BoxShadow, Color, CornerRadii, DropShadow,
    FilterOps, Gradient, MaskComposite, MaskMode, MaskSpec, NodeId, ObjectFit, Outline, Rect,
    ResolvedNode, RgbaImage, RingSpec as IrRingSpec, ScrollbarStyle, StackingItem, TextAaMode,
    TextStyle, Transform2D,
};

use super::color_math::HueArc;
use super::display_list_cull::is_command_visible_in;
use super::display_list_stack::{ScrollbarStates, emit_context_subtree, emit_single_node};
use super::scrollbar::ScrollbarAxis;

/// Backend-agnostic draw command emitted from a resolved CSS stacking tree.
#[derive(Debug, Clone, PartialEq)]
pub enum DrawCommand {
    Clear(Color),
    BackdropBlur {
        rect: Rect,
        radii: CornerRadii,
        blur_radius: f32,
        filters: FilterOps,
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
        blend_mode: BlendMode,
        clip: Option<Rect>,
    },
    BackgroundImage {
        rect: Rect,
        radii: CornerRadii,
        origin_rect: Rect,
        image: Arc<RgbaImage>,
        size: BgSize,
        position: [f32; 2],
        repeat: BgRepeat,
        attachment: BgAttachment,
        blend_mode: BlendMode,
        clip: Option<Rect>,
    },
    TextBgClip {
        rect: Rect,
        radii: CornerRadii,
        color: Color,
        gradients: Vec<Gradient>,
        text_bounds: Rect,
        text: String,
        style: TextStyle,
        text_indent: f32,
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
    Ring {
        rect: Rect,
        radii: CornerRadii,
        ring: IrRingSpec,
        clip: Option<Rect>,
    },
    TextRun {
        bounds: Rect,
        text: String,
        style: TextStyle,
        aa_mode: TextAaMode,
        text_indent: f32,
        clip: Option<Rect>,
    },
    Image {
        rect: Rect,
        radii: CornerRadii,
        image: Arc<RgbaImage>,
        object_fit: ObjectFit,
        object_position: [f32; 2],
        clip: Option<Rect>,
    },
    OverlayScrollbar {
        viewport: Rect,
        content_height: f32,
        scroll_y: f32,
        style: ScrollbarStyle,
        hovered: bool,
        active: bool,
        reserve_corner: f32,
        clip: Option<Rect>,
    },
    OverlayScrollbarH {
        viewport: Rect,
        content_width: f32,
        scroll_x: f32,
        style: ScrollbarStyle,
        hovered: bool,
        active: bool,
        reserve_corner: f32,
        clip: Option<Rect>,
    },
    BeginLayer {
        opacity: f32,
        blur_radius: f32,
        filters: FilterOps,
        blend_mode: BlendMode,
        mask: MaskSpec,
        mask_mode: MaskMode,
        mask_rect: Rect,
        mask_size: BgSize,
        mask_position: [f32; 2],
        mask_repeat: BgRepeat,
        mask_composite: MaskComposite,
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
///
/// Marks both axes hovered for every node ID in `hovered_scrollbars`. For per-axis hover and
/// active drag state, use [`build_display_list_with_scrollbars`].
#[must_use]
pub fn build_display_list(
    width: u32,
    height: u32,
    clear_color: Color,
    nodes: &[ResolvedNode],
    stacking_order: &[StackingItem],
    hovered_scrollbars: &[NodeId],
) -> DisplayList {
    let states = ScrollbarStates::Legacy(hovered_scrollbars);
    build_display_list_inner(width, height, clear_color, nodes, stacking_order, &states)
}

/// Builds a [`DisplayList`] with distinct per-axis hovered and actively dragged scrollbar states.
#[must_use]
pub fn build_display_list_with_scrollbars(
    width: u32,
    height: u32,
    clear_color: Color,
    nodes: &[ResolvedNode],
    stacking_order: &[StackingItem],
    hovered_scrollbar: Option<(NodeId, ScrollbarAxis)>,
    active_scrollbar: Option<(NodeId, ScrollbarAxis)>,
) -> DisplayList {
    let states = ScrollbarStates::PerAxis {
        hovered: hovered_scrollbar,
        active: active_scrollbar,
    };
    build_display_list_inner(width, height, clear_color, nodes, stacking_order, &states)
}

fn build_display_list_inner(
    width: u32,
    height: u32,
    clear_color: Color,
    nodes: &[ResolvedNode],
    stacking_order: &[StackingItem],
    scrollbar_states: &ScrollbarStates<'_>,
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
                emit_single_node(&mut commands, node, item, scrollbar_states);
            }
        }
    } else {
        for root in roots {
            emit_context_subtree(&mut commands, root, &by_id, &order_map, scrollbar_states);
        }
    }

    DisplayList {
        width,
        height,
        commands,
    }
}
