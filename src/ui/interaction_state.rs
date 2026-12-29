//! Transient pointer-drag, scrollbar hover, smooth-scroll, text selection, and resize state.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Instant;

use crate::ir::{NodeId, ResizeMode};
use crate::paint::ScrollbarAxis;

use super::context_menu::ContextMenuState;
use super::overlays::{ToastQueue, TooltipState};

/// Active scrollbar thumb drag capture state.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScrollbarDrag {
    pub node_id: NodeId,
    pub axis: ScrollbarAxis,
    pub grab_offset_px: f32,
}

/// Active mouse drag-selection state inside an input or selectable text node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct TextDrag {
    pub(super) node_id: NodeId,
    pub(super) anchor_byte: usize,
    pub(super) is_input: bool,
}

/// Active bottom-right corner resize drag state on a resizable `textarea` or container.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct ResizeDrag {
    pub(super) node_id: NodeId,
    pub(super) start_pointer: [f32; 2],
    pub(super) start_size: [f32; 2],
    pub(super) mode: ResizeMode,
}

/// Active internal drag-and-drop operation initiated from a `.draggable(...)` node.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct InternalDrag {
    pub(super) source_id: NodeId,
    pub(super) payload: String,
    pub(super) start_pos: [f32; 2],
    pub(super) started: bool,
    pub(super) over_target: Option<NodeId>,
}

/// Groups interactive pointer/scroll/selection/overlay state so [`super::AppState`] stays compact.
#[derive(Debug, Default)]
pub(super) struct InteractionState {
    pub(super) hovered_scrollbar: Option<(NodeId, ScrollbarAxis)>,
    pub(super) active_scrollbar_drag: Option<ScrollbarDrag>,
    pub(super) active_text_drag: Option<TextDrag>,
    pub(super) text_selection: Option<(NodeId, usize, usize)>,
    pub(super) active_resize_drag: Option<ResizeDrag>,
    pub(super) resize_overrides: HashMap<NodeId, [f32; 2]>,
    pub(super) input_scroll: HashMap<NodeId, [f32; 2]>,
    pub(super) smooth_scroll_targets: HashMap<NodeId, [f32; 2]>,
    pub(super) click_streak: Option<(NodeId, Instant, u8)>,
    pub(super) last_pointer: [f32; 2],
    pub(super) context_menu: ContextMenuState,
    pub(super) tooltip: TooltipState,
    pub(super) toasts: ToastQueue,
    pub(super) active_drag: Option<InternalDrag>,
    pub(super) hovered_files: Vec<PathBuf>,
    pub(super) forced_colors: bool,
    #[cfg(any(feature = "media-svg", feature = "media-raster"))]
    pub(super) media_cache: super::runtime_media::MediaCache,
}

impl InteractionState {
    pub(super) fn retain_live(&mut self, root: &super::node::Node) {
        let live = |id: NodeId| {
            super::query::find_node(root, id).is_some()
                && !super::hit_targets::is_disabled_in_path(root, id)
        };
        if self.hovered_scrollbar.is_some_and(|(id, _)| !live(id)) {
            self.hovered_scrollbar = None;
        }
        if self.active_scrollbar_drag.is_some_and(|d| !live(d.node_id)) {
            self.active_scrollbar_drag = None;
        }
        if self.active_text_drag.is_some_and(|d| !live(d.node_id)) {
            self.active_text_drag = None;
        }
        if self
            .text_selection
            .is_some_and(|(id, _, _)| super::query::find_node(root, id).is_none())
        {
            self.text_selection = None;
        }
        if self.active_resize_drag.is_some_and(|d| !live(d.node_id)) {
            self.active_resize_drag = None;
        }
        if self.tooltip.target.is_some_and(|id| !live(id)) {
            let _ = self.tooltip.dismiss();
        }
        if self.active_drag.as_ref().is_some_and(|d| !live(d.source_id)) {
            self.active_drag = None;
        }
        self.resize_overrides
            .retain(|id, _| super::query::find_node(root, *id).is_some());
        self.input_scroll.retain(|id, _| super::query::find_node(root, *id).is_some());
        self.smooth_scroll_targets
            .retain(|id, _| super::query::find_node(root, *id).is_some());
    }
}
