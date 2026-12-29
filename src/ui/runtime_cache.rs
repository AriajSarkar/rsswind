//! Bounded `StyleKey -> Arc<ComputedStyle>` deduplication cache and LRU-25% inline decl cache.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use crate::css::{Declaration, ElementState};
use crate::ir::{ComputedStyle, Diagnostic, NodeId};

/// Maximum unique style entries retained in [`StyleCache`].
pub const MAX_STYLE_CACHE_ENTRIES: usize = 2_048;
/// Maximum estimated byte footprint retained in [`StyleCache`] (`4 MiB`).
pub const MAX_STYLE_CACHE_BYTES: usize = 4 * 1024 * 1024;
/// Maximum unique inline declaration lists retained in [`InlineDeclCache`].
pub const MAX_INLINE_CACHE_ENTRIES: usize = 512;
/// Maximum estimated byte footprint retained in [`InlineDeclCache`] (`256 KiB`).
pub const MAX_INLINE_CACHE_BYTES: usize = 256 * 1024;

/// Collision-safe key capturing everything that can change a node's resolved style.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) struct StyleKey {
    tag: String,
    element_id: Option<String>,
    classes: Vec<String>,
    attrs: Vec<(String, String)>,
    inline_css: Option<String>,
    state_bits: u32,
    sibling_parity: u8,
    type_parity: u8,
    exact_pos: Option<(usize, usize)>,
    parent_style_ptr: usize,
    parent_vars_ptr: usize,
    container_sig: u64,
    ancestor_sig: u64,
}

impl StyleKey {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn new(
        elem: &ElementState,
        inline_css: Option<&str>,
        parent_style_ptr: usize,
        parent_vars_ptr: usize,
        container_sig: u64,
        ancestor_sig: u64,
        include_exact_pos: bool,
    ) -> Self {
        let mut state_bits = 0_u32;
        let flags = [
            elem.hover,
            elem.focus,
            elem.focus_visible,
            elem.focus_within,
            elem.active,
            elem.disabled,
            elem.checked,
            elem.open,
            elem.required,
            elem.invalid,
            elem.read_only,
            elem.is_first_child,
            elem.is_last_child,
            elem.is_root,
            elem.is_rtl,
            elem.is_empty,
            elem.placeholder_shown,
            elem.indeterminate,
        ];
        for (bit, flag) in flags.into_iter().enumerate() {
            if flag {
                state_bits |= 1_u32 << bit;
            }
        }
        Self {
            tag: elem.tag.clone(),
            element_id: elem.id.clone(),
            classes: elem.classes.clone(),
            attrs: elem.attrs.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
            inline_css: inline_css.map(str::to_owned),
            state_bits,
            #[allow(clippy::cast_possible_truncation)]
            sibling_parity: (elem.sibling_index & 1) as u8,
            #[allow(clippy::cast_possible_truncation)]
            type_parity: (elem.type_index & 1) as u8,
            exact_pos: include_exact_pos.then_some((elem.sibling_index, elem.type_index)),
            parent_style_ptr,
            parent_vars_ptr,
            container_sig,
            ancestor_sig,
        }
    }

    fn approx_bytes(&self) -> usize {
        self.tag.len()
            + self.element_id.as_ref().map_or(0, String::len)
            + self.classes.iter().map(String::len).sum::<usize>()
            + self.attrs.iter().map(|(k, v)| k.len() + v.len()).sum::<usize>()
            + self.inline_css.as_ref().map_or(0, String::len)
            + std::mem::size_of::<Self>()
    }
}

/// Deduplicated resolved style entry shared across identical nodes via `Arc`.
#[derive(Debug, Clone)]
pub(super) struct SharedNodeStyle {
    pub(super) style: Arc<ComputedStyle>,
    pub(super) vars: Arc<BTreeMap<String, String>>,
    pub(super) diagnostics: Vec<Diagnostic>,
}

struct StyleEntry {
    value: SharedNodeStyle,
    approx_bytes: usize,
    last_used_frame: u64,
}

/// Bounded deduplicated style cache with frame-age eviction.
#[derive(Default)]
pub(super) struct StyleCache {
    by_key: HashMap<StyleKey, StyleEntry>,
    by_node: HashMap<NodeId, SharedNodeStyle>,
    total_bytes: usize,
    frame: u64,
}

impl StyleCache {
    pub(super) const fn advance_frame(&mut self) {
        self.frame = self.frame.wrapping_add(1);
    }

    pub(super) fn clear_all(&mut self) {
        self.by_key.clear();
        self.by_node.clear();
        self.total_bytes = 0;
    }

    pub(super) fn retain_nodes(&mut self, live: &std::collections::HashSet<NodeId>) {
        self.by_node.retain(|id, _| live.contains(id));
    }

    pub(super) fn get_node(&self, id: NodeId) -> Option<&SharedNodeStyle> {
        self.by_node.get(&id)
    }

    pub(super) fn insert_node(&mut self, id: NodeId, value: SharedNodeStyle) {
        self.by_node.insert(id, value);
    }

    pub(super) fn get_by_key(&mut self, key: &StyleKey) -> Option<SharedNodeStyle> {
        let entry = self.by_key.get_mut(key)?;
        entry.last_used_frame = self.frame;
        Some(entry.value.clone())
    }

    pub(super) fn insert_by_key(&mut self, key: StyleKey, value: SharedNodeStyle) {
        let entry_bytes = key.approx_bytes()
            + std::mem::size_of::<ComputedStyle>()
            + value.vars.iter().map(|(k, v)| k.len() + v.len()).sum::<usize>()
            + value.diagnostics.len() * std::mem::size_of::<Diagnostic>();
        if entry_bytes > MAX_STYLE_CACHE_BYTES / 4 {
            return;
        }
        if let Some(prev) = self.by_key.remove(&key) {
            self.total_bytes = self.total_bytes.saturating_sub(prev.approx_bytes);
        }
        while self.by_key.len() >= MAX_STYLE_CACHE_ENTRIES
            || self.total_bytes.saturating_add(entry_bytes) > MAX_STYLE_CACHE_BYTES
        {
            if !self.evict_oldest_quarter() {
                break;
            }
        }
        self.total_bytes = self.total_bytes.saturating_add(entry_bytes);
        self.by_key.insert(
            key,
            StyleEntry {
                value,
                approx_bytes: entry_bytes,
                last_used_frame: self.frame,
            },
        );
    }

    fn evict_oldest_quarter(&mut self) -> bool {
        if self.by_key.is_empty() {
            return false;
        }
        let drop_count = (self.by_key.len() / 4).max(1);
        let mut ages: Vec<(u64, StyleKey)> =
            self.by_key.iter().map(|(k, v)| (v.last_used_frame, k.clone())).collect();
        ages.sort_unstable_by_key(|(age, _)| *age);
        for (_, key) in ages.into_iter().take(drop_count) {
            if let Some(removed) = self.by_key.remove(&key) {
                self.total_bytes = self.total_bytes.saturating_sub(removed.approx_bytes);
            }
        }
        true
    }

    pub(super) fn stats(&self) -> (usize, usize) {
        (self.by_key.len(), self.total_bytes)
    }
}

struct InlineEntry {
    decls: Vec<Declaration>,
    approx_bytes: usize,
    last_used: u64,
}

/// Bounded LRU-25% cache for parsed inline `style="..."` declaration lists.
#[derive(Default)]
pub(super) struct InlineDeclCache {
    entries: HashMap<String, InlineEntry>,
    total_bytes: usize,
    tick: u64,
}

impl InlineDeclCache {
    pub(super) fn get(&mut self, css: &str) -> Option<&[Declaration]> {
        self.tick = self.tick.wrapping_add(1);
        let entry = self.entries.get_mut(css)?;
        entry.last_used = self.tick;
        Some(&entry.decls)
    }

    pub(super) fn insert(&mut self, css: String, decls: Vec<Declaration>) -> &[Declaration] {
        let entry_bytes = css.len()
            + decls.iter().map(|d| d.property.len() + d.value.len() + 24).sum::<usize>()
            + 32;
        if let Some(prev) = self.entries.remove(&css) {
            self.total_bytes = self.total_bytes.saturating_sub(prev.approx_bytes);
        }
        while self.entries.len() >= MAX_INLINE_CACHE_ENTRIES
            || (self.total_bytes.saturating_add(entry_bytes) > MAX_INLINE_CACHE_BYTES
                && !self.entries.is_empty())
        {
            let drop_count = (self.entries.len() / 4).max(1);
            let mut ages: Vec<(u64, String)> =
                self.entries.iter().map(|(k, v)| (v.last_used, k.clone())).collect();
            ages.sort_unstable_by_key(|(t, _)| *t);
            for (_, key) in ages.into_iter().take(drop_count) {
                if let Some(removed) = self.entries.remove(&key) {
                    self.total_bytes = self.total_bytes.saturating_sub(removed.approx_bytes);
                }
            }
        }
        self.tick = self.tick.wrapping_add(1);
        self.total_bytes = self.total_bytes.saturating_add(entry_bytes);
        let slot = self.entries.entry(css).or_insert(InlineEntry {
            decls,
            approx_bytes: entry_bytes,
            last_used: self.tick,
        });
        &slot.decls
    }

    pub(super) fn len(&self) -> usize {
        self.entries.len()
    }
}
