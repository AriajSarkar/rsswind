//! Headless UI runtime core struct, accessors, configuration, and tree replacement.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;
use std::ops::Range;
use std::sync::Arc;
use std::time::Instant;

use crate::anim::AnimationScheduler;
use crate::css::{Declaration, MediaEnv, RuleIndex, Stylesheet};
use crate::ir::{ComputedStyle, CursorKind, Diagnostic, NodeId, ResolvedNode, StackingItem};
use crate::layout::LayoutTree;
use crate::paint::DisplayList;

use super::events::{EventResult, PseudoState, compute_group_peer_states};
use super::node::{KeyHandler, Node, NodeKind, WindowAction};
use super::query::{collect_node_path_ids, find_node, preserve_root_state};
use super::virtual_rows::VirtualWindow;

/// Per-frame timing and node/culling diagnostics for profiling rerenders.
#[derive(Debug, Clone, Copy, Default)]
pub struct FrameStats {
    pub css_ms: f32,
    pub layout_ms: f32,
    pub dl_ms: f32,
    pub node_count: usize,
    pub stylesheet_rebuilt: bool,
}

/// Cached resolved style + custom properties reused across unchanged layout frames.
#[derive(Debug, Clone)]
pub(super) struct CachedNodeStyle {
    pub(super) style: ComputedStyle,
    pub(super) vars: Arc<BTreeMap<String, String>>,
    pub(super) diagnostics: Vec<Diagnostic>,
}

/// Display-independent UI runtime suitable for headless tests and platform shells.
#[allow(clippy::struct_excessive_bools)]
pub struct AppState {
    pub(super) root: Node,
    pub(super) stylesheet: Stylesheet,
    pub(super) media_env: MediaEnv,
    pub(super) resolved: Vec<ResolvedNode>,
    pub(super) stacking: Vec<StackingItem>,
    pub(super) pseudo_states: HashMap<NodeId, PseudoState>,
    pub(super) scroll_offsets: HashMap<NodeId, [f32; 2]>,
    pub(super) focused: Option<NodeId>,
    pub(super) focus_visible: bool,
    pub(super) hovered: Option<NodeId>,
    pub(super) active: Option<NodeId>,
    pub(super) cursor: CursorKind,
    pub(super) dirty: bool,
    pub(super) last_click: Option<(NodeId, Instant)>,
    pub(super) window_actions: Vec<WindowAction>,
    pub(super) global_on_key: Option<KeyHandler>,
    pub(super) fonts: Vec<Vec<u8>>,
    pub(super) diagnostics: Vec<Diagnostic>,
    pub(super) unexpanded_classes: Vec<String>,
    pub(super) last_display_list: Option<DisplayList>,
    pub(super) last_render_size: Option<(u32, u32, f32)>,
    pub(super) layout_tree: LayoutTree,
    pub(super) registered_font_count: usize,
    pub(super) cached_sheet: Option<Stylesheet>,
    pub(super) cached_rule_index: Option<RuleIndex>,
    pub(super) cached_classes_sig: Vec<String>,
    pub(super) root_classes_dirty: bool,
    pub(super) cached_has_sibling_comb: bool,
    pub(super) inline_decl_cache: HashMap<String, Vec<Declaration>>,
    pub(super) style_cache_dirty: bool,
    pub(super) node_style_cache: HashMap<NodeId, CachedNodeStyle>,
    pub(super) style_cache_epoch: u64,
    pub(super) cached_style_epoch: u64,
    pub(super) path_id_scratch: Vec<NodeId>,
    pub(super) hover_key_prev: Vec<NodeId>,
    pub(super) hover_key_next: Vec<NodeId>,
    pub(super) rule_bucket_scratch: Vec<usize>,
    pub(super) anim_scheduler: AnimationScheduler,
    pub(super) anim_overrides: BTreeMap<NodeId, BTreeMap<String, crate::anim::AnimValue>>,
    pub(super) live_node_ids: HashSet<NodeId>,
    pub(super) skip_prev_state_ids: HashSet<NodeId>,
    pub(super) last_frame_stats: FrameStats,
}

impl fmt::Debug for AppState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AppState")
            .field("focused", &self.focused)
            .field("hovered", &self.hovered)
            .field("active", &self.active)
            .field("cursor", &self.cursor)
            .field("dirty", &self.dirty)
            .field("resolved", &self.resolved.len())
            .field("scroll_offsets", &self.scroll_offsets)
            .field("window_actions", &self.window_actions)
            .field("fonts", &self.fonts.len())
            .finish_non_exhaustive()
    }
}

impl AppState {
    #[must_use]
    pub fn new(mut root: Node, stylesheet: Stylesheet) -> Self {
        let mut next = 0u64;
        root.assign_stable_ids(&mut next);
        let mut pseudo_states = HashMap::new();
        compute_group_peer_states(&root, &mut pseudo_states);
        Self {
            root,
            stylesheet,
            media_env: MediaEnv::default(),
            resolved: Vec::new(),
            stacking: Vec::new(),
            pseudo_states,
            scroll_offsets: HashMap::new(),
            focused: None,
            focus_visible: false,
            hovered: None,
            active: None,
            cursor: CursorKind::Default,
            dirty: true,
            last_click: None,
            window_actions: Vec::new(),
            global_on_key: None,
            fonts: Vec::new(),
            diagnostics: Vec::new(),
            unexpanded_classes: Vec::new(),
            last_display_list: None,
            last_render_size: None,
            layout_tree: LayoutTree::new(),
            registered_font_count: 0,
            cached_sheet: None,
            cached_rule_index: None,
            cached_classes_sig: Vec::new(),
            root_classes_dirty: true,
            cached_has_sibling_comb: false,
            inline_decl_cache: HashMap::new(),
            style_cache_dirty: true,
            node_style_cache: HashMap::new(),
            style_cache_epoch: 1,
            cached_style_epoch: 0,
            path_id_scratch: Vec::new(),
            hover_key_prev: Vec::new(),
            hover_key_next: Vec::new(),
            rule_bucket_scratch: Vec::new(),
            anim_scheduler: AnimationScheduler::new(),
            anim_overrides: BTreeMap::new(),
            live_node_ids: HashSet::new(),
            skip_prev_state_ids: HashSet::new(),
            last_frame_stats: FrameStats::default(),
        }
    }

    pub fn take_dirty(&mut self) -> bool {
        let was_dirty = self.dirty;
        self.dirty = false;
        was_dirty
    }

    pub fn set_media_env(&mut self, env: MediaEnv) {
        if self.media_env != env {
            self.media_env = env;
            self.invalidate_styles();
            self.dirty = true;
        }
    }

    pub fn register_font_bytes(&mut self, bytes: Vec<u8>) {
        self.fonts.push(bytes);
        self.dirty = true;
    }

    pub fn set_on_key<F: Fn(&super::node::KeyEvent) -> bool + Send + Sync + 'static>(
        &mut self,
        handler: F,
    ) {
        self.global_on_key = Some(Arc::new(handler));
    }

    pub fn request_window_action(&mut self, action: WindowAction) {
        self.window_actions.push(action);
    }

    pub fn take_window_actions(&mut self) -> Vec<WindowAction> {
        std::mem::take(&mut self.window_actions)
    }

    /// Computes the active [`VirtualWindow`] for a `VirtualRows` node using live scroll state.
    #[must_use]
    pub fn virtual_window(&self, id: NodeId) -> Option<VirtualWindow> {
        let spec = find_node(&self.root, id)?.virtual_rows?;
        let scroll_y = self.scroll_offset(id)[1];
        let viewport_h =
            self.resolved.iter().find(|n| n.id == id).map_or(spec.viewport_height, |n| {
                if n.bounds.height > 0.0 {
                    n.bounds.height
                } else {
                    spec.viewport_height
                }
            });
        Some(spec.window_at(scroll_y, viewport_h))
    }

    /// Returns the active visible row range for a `VirtualRows` container node.
    #[must_use]
    pub fn virtual_slice(&self, id: NodeId) -> Option<Range<usize>> {
        self.virtual_window(id).map(|w| w.visible_range)
    }

    pub fn set_resolved(&mut self, resolved: Vec<ResolvedNode>, stacking: Vec<StackingItem>) {
        self.resolved = resolved;
        self.stacking = stacking;
        self.dirty = true;
    }

    /// Hot-reloads the stylesheet while preserving focus, scroll offsets, and pseudo-states.
    pub fn set_stylesheet(&mut self, stylesheet: Stylesheet) {
        self.stylesheet = stylesheet;
        self.style_cache_dirty = true;
        self.invalidate_styles();
        self.dirty = true;
    }

    /// Replaces the node tree while keeping IDs, focus, input caret, and scroll offsets alive.
    pub fn set_root(&mut self, mut root: Node) {
        let reset_ids = preserve_root_state(&self.root, &mut root, &self.live_node_ids);
        for id in &reset_ids {
            self.anim_scheduler.clear_node(*id);
            self.anim_overrides.remove(id);
        }
        self.skip_prev_state_ids.extend(reset_ids);
        self.root = root;
        if self.focused.is_some_and(|id| find_node(&self.root, id).is_none()) {
            self.focused = None;
            self.focus_visible = false;
        }
        if self.hovered.is_some_and(|id| find_node(&self.root, id).is_none()) {
            self.hovered = None;
        }
        if self.active.is_some_and(|id| find_node(&self.root, id).is_none()) {
            self.active = None;
        }
        self.scroll_offsets.retain(|id, _| find_node(&self.root, *id).is_some());
        self.root_classes_dirty = true;
        self.invalidate_styles();
        self.refresh_pseudo_states();
        self.dirty = true;
    }

    pub(super) fn invalidate_styles(&mut self) {
        self.style_cache_epoch = self.style_cache_epoch.wrapping_add(1);
    }

    pub(super) const fn event_result(
        &self,
        needs_redraw: bool,
        clicked: Option<NodeId>,
        scrolled: Option<(NodeId, [f32; 2])>,
        focus_changed: Option<NodeId>,
    ) -> EventResult {
        EventResult {
            needs_redraw,
            clicked,
            scrolled,
            focus_changed,
            cursor: self.cursor,
        }
    }

    pub(super) fn refresh_pseudo_states(&mut self) {
        self.pseudo_states.clear();
        if let Some(id) = self.hovered
            && collect_node_path_ids(&self.root, id, &mut self.path_id_scratch)
        {
            for &nid in &self.path_id_scratch {
                self.pseudo_states.entry(nid).or_default().hovered = true;
            }
        }
        if let Some(id) = self.active
            && collect_node_path_ids(&self.root, id, &mut self.path_id_scratch)
        {
            for &nid in &self.path_id_scratch {
                self.pseudo_states.entry(nid).or_default().active = true;
            }
        }
        if let Some(id) = self.focused {
            let entry = self.pseudo_states.entry(id).or_default();
            entry.focused = true;
            entry.focus_visible = self.focus_visible;
        }
        compute_group_peer_states(&self.root, &mut self.pseudo_states);
    }

    pub(super) fn focused_is_enabled_input(&self) -> bool {
        self.focused.is_some_and(|id| {
            !super::hit_targets::is_disabled_in_path(&self.root, id)
                && find_node(&self.root, id).is_some_and(|n| n.kind == NodeKind::Input)
        })
    }
}
