//! Headless UI runtime core struct, accessors, configuration, and tree replacement.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;
use std::sync::Arc;

use crate::anim::AnimationScheduler;
use crate::css::{Declaration, MediaEnv, RuleIndex, Stylesheet};
use crate::ir::{ComputedStyle, CursorKind, Diagnostic, NodeId, ResolvedNode, StackingItem};
use crate::layout::LayoutTree;
use crate::paint::DisplayList;

use super::events::{PseudoState, compute_group_peer_states};
use super::node::{KeyHandler, Node, NodeKind, WindowAction};
use super::query::{
    collect_auto_focus_ids, find_auto_focus, find_new_auto_focus, find_node, preserve_root_state,
};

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
    pub(super) interaction: super::interaction_state::InteractionState,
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
    pub(super) started_anims: HashSet<(NodeId, String)>,
    pub(super) live_node_ids: HashSet<NodeId>,
    pub(super) skip_prev_state_ids: HashSet<NodeId>,
    pub(super) input_history: HashMap<NodeId, super::input_history::InputHistory>,
    pub(super) input_focus_baseline: HashMap<NodeId, String>,
    pub(super) last_caret_rect: Option<crate::ir::Rect>,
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
        let initial_focus = find_auto_focus(&root);
        let mut input_focus_baseline = HashMap::new();
        if let Some(fid) = initial_focus
            && let Some(n) = find_node(&root, fid)
            && n.kind == NodeKind::Input
        {
            input_focus_baseline.insert(fid, n.value.clone());
        }
        let mut pseudo_states: HashMap<NodeId, PseudoState> = HashMap::new();
        if let Some(fid) = initial_focus {
            pseudo_states.entry(fid).or_default().focused = true;
            let mut path = Vec::new();
            if super::query::collect_node_path_ids(&root, fid, &mut path) {
                for nid in path {
                    pseudo_states.entry(nid).or_default().focus_within = true;
                }
            }
        }
        compute_group_peer_states(&root, &mut pseudo_states);
        Self {
            root,
            stylesheet,
            media_env: MediaEnv::default(),
            resolved: Vec::new(),
            stacking: Vec::new(),
            pseudo_states,
            scroll_offsets: HashMap::new(),
            focused: initial_focus,
            focus_visible: false,
            hovered: None,
            active: None,
            cursor: CursorKind::Default,
            dirty: true,
            interaction: super::interaction_state::InteractionState::default(),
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
            started_anims: HashSet::new(),
            live_node_ids: HashSet::new(),
            skip_prev_state_ids: HashSet::new(),
            input_history: HashMap::new(),
            input_focus_baseline,
            last_caret_rect: None,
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
        let mut prev_auto_focus = HashSet::new();
        collect_auto_focus_ids(&self.root, &mut prev_auto_focus);
        let reset_ids = preserve_root_state(&self.root, &mut root, &self.live_node_ids);
        for id in &reset_ids {
            self.anim_scheduler.clear_node(*id);
            self.anim_overrides.remove(id);
            self.started_anims.retain(|(nid, _)| nid != id);
            self.input_history.remove(id);
            self.input_focus_baseline.remove(id);
        }
        self.skip_prev_state_ids.extend(reset_ids);
        self.root = root;
        let disabled_or_missing = |root: &Node, id: NodeId| {
            find_node(root, id).is_none() || super::hit_targets::is_disabled_in_path(root, id)
        };
        if self.focused.is_some_and(|id| disabled_or_missing(&self.root, id)) {
            let prev = self.focused.take();
            self.focus_visible = false;
            self.last_caret_rect = None;
            if let Some(id) = prev {
                self.input_focus_baseline.remove(&id);
            }
        }
        if let Some(af_id) = find_new_auto_focus(&self.root, &prev_auto_focus) {
            self.focused = Some(af_id);
            self.focus_visible = false;
            if let Some(n) = find_node(&self.root, af_id)
                && n.kind == NodeKind::Input
            {
                self.input_focus_baseline.insert(af_id, n.value.clone());
            }
        }
        if self.hovered.is_some_and(|id| disabled_or_missing(&self.root, id)) {
            self.hovered = None;
        }
        if self.active.is_some_and(|id| disabled_or_missing(&self.root, id)) {
            self.active = None;
        }
        self.scroll_offsets.retain(|id, _| find_node(&self.root, *id).is_some());
        self.interaction.retain_live(&self.root);
        self.root_classes_dirty = true;
        self.invalidate_styles();
        self.refresh_pseudo_states();
        self.dirty = true;
    }

    pub(super) fn invalidate_styles(&mut self) {
        self.style_cache_epoch = self.style_cache_epoch.wrapping_add(1);
    }
}
