//! Single-call style resolution, virtualized layout, and display-list rendering for [`AppState`].

use std::time::Instant;

use crate::css::RuleIndex;
use crate::error::Result;
use crate::ir::{Color, Rect};
use crate::layout::text::sanitize_dpi_scale;
use crate::layout::{LayoutSnapshot, LayoutTree};
use crate::paint::{
    DisplayList, RasterOptions, RenderedFrame, build_display_list_with_scrollbars,
    rasterize_display_list_with_options,
};

use super::runtime::{AppState, FrameStats};
use super::runtime_populate::{LayoutBuildCtx, populate_layout_node};
use super::runtime_style::{
    apply_class_delta, build_combined_stylesheet_from_sig, collect_class_signature,
    sync_clamped_scroll_offsets,
};
use super::runtime_style_resolve::collect_prev_snapshots;

const SYNTHETIC_ID_BASE: u64 = u64::MAX - 1_000_000;

impl AppState {
    /// Resolves CSS + Tailwind styles, runs `taffy`/`parley` layout with unified scroll offsets,
    /// and syncs `self.resolved`, `self.stacking`, `self.scroll_offsets`, and diagnostics.
    ///
    /// # Errors
    ///
    /// Returns [`crate::RsswindError::Layout`] if layout computation fails.
    pub fn layout_frame(
        &mut self,
        logical_width: f32,
        logical_height: f32,
        dpi_scale: f32,
    ) -> Result<LayoutSnapshot> {
        let mut snapshot = self.run_layout_pass(logical_width, logical_height, dpi_scale)?;
        snapshot.nodes.clone_from(&self.resolved);
        snapshot.stacking.clone_from(&self.stacking);
        Ok(snapshot)
    }

    fn run_layout_pass(
        &mut self,
        logical_width: f32,
        logical_height: f32,
        dpi_scale: f32,
    ) -> Result<LayoutSnapshot> {
        let t_start = Instant::now();
        let scale = sanitize_dpi_scale(dpi_scale);
        self.layout_tree.set_dpi_scale(scale);
        while self.registered_font_count < self.fonts.len() {
            let bytes = self.fonts[self.registered_font_count].clone();
            let _ = self.layout_tree.register_font_bytes(bytes);
            self.registered_font_count += 1;
        }
        let sheet_rebuilt = self.ensure_stylesheet_cache();
        let css_ms = t_start.elapsed().as_secs_f32() * 1000.0;
        let t_layout = Instant::now();
        let reuse_styles = !sheet_rebuilt && self.cached_style_epoch == self.style_cache_epoch;
        self.style_cache.advance_frame();
        if !reuse_styles {
            self.style_cache.clear_all();
            self.cached_style_epoch = self.style_cache_epoch;
        }
        let (Some(combined), Some(rule_index)) =
            (self.cached_sheet.as_ref(), self.cached_rule_index.as_ref())
        else {
            unreachable!("cached_sheet populated in ensure_stylesheet_cache");
        };
        self.diagnostics.clear();
        let (prev_bounds, prev_styles) =
            collect_prev_snapshots(&self.resolved, &self.skip_prev_state_ids);
        self.skip_prev_state_ids.clear();
        self.live_node_ids.clear();
        let mut containers = Vec::new();
        let mut ctx = LayoutBuildCtx {
            sheet: combined,
            rule_index,
            has_sibling_comb: self.cached_has_sibling_comb,
            has_descendant_pseudo: self.cached_has_descendant_pseudo,
            has_exact_nth: self.cached_has_exact_nth,
            reuse_styles,
            env: &self.media_env,
            pseudo_states: &self.pseudo_states,
            scroll_offsets: &self.scroll_offsets,
            resize_overrides: &self.interaction.resize_overrides,
            #[cfg(feature = "media-svg")]
            media_cache: &mut self.interaction.media_cache,
            #[cfg(feature = "media-svg")]
            dpi_scale: scale,
            prev_bounds: &prev_bounds,
            prev_styles: &prev_styles,
            anim_scheduler: &mut self.anim_scheduler,
            anim_overrides: &self.anim_overrides,
            started_anims: &mut self.started_anims,
            inline_cache: &mut self.inline_decl_cache,
            style_cache: &mut self.style_cache,
            candidate_buf: &mut self.rule_bucket_scratch,
            live_ids: &mut self.live_node_ids,
            containers: &mut containers,
            synthetic_id: SYNTHETIC_ID_BASE,
            images: std::collections::HashMap::new(),
            diagnostics: Vec::new(),
            tree: &mut self.layout_tree,
        };
        let _ =
            populate_layout_node(&self.root, &[], &[], None, None, (0, 1, 0, 1), true, &mut ctx)?;
        let mut images = ctx.images;
        self.diagnostics = ctx.diagnostics;
        self.layout_tree.retain_nodes(&self.live_node_ids);
        self.style_cache.retain_nodes(&self.live_node_ids);
        self.layout_tree.set_root(self.root.node_id)?;

        let viewport = Rect {
            x: 0.0,
            y: 0.0,
            width: logical_width.max(1.0),
            height: logical_height.max(1.0),
        };
        let mut snapshot =
            self.layout_tree.compute_layout_with_scroll(viewport, &self.scroll_offsets)?;
        sync_clamped_scroll_offsets(&mut self.scroll_offsets, &snapshot.nodes);
        for node in &mut snapshot.nodes {
            node.image = images.remove(&node.id);
        }
        let layout_ms = t_layout.elapsed().as_secs_f32() * 1000.0;
        let node_count = snapshot.nodes.len();
        self.resolved = std::mem::take(&mut snapshot.nodes);
        self.stacking = std::mem::take(&mut snapshot.stacking);
        self.last_frame_stats = FrameStats {
            css_ms,
            layout_ms,
            dl_ms: self.last_frame_stats.dl_ms,
            node_count,
            stylesheet_rebuilt: sheet_rebuilt,
        };
        Ok(snapshot)
    }

    fn ensure_stylesheet_cache(&mut self) -> bool {
        let need_sig = self.root_classes_dirty || self.cached_sheet.is_none();
        if !need_sig && !self.style_cache_dirty {
            return false;
        }
        let sig = if need_sig {
            self.root_classes_dirty = false;
            collect_class_signature(&self.root)
        } else {
            self.cached_classes_sig.clone()
        };
        if !self.style_cache_dirty
            && let (Some(combined), Some(rule_index)) =
                (self.cached_sheet.as_mut(), self.cached_rule_index.as_mut())
        {
            let mut flags = (
                self.cached_has_sibling_comb,
                self.cached_has_descendant_pseudo,
                self.cached_has_exact_nth,
            );
            let (changed, needs_compact) = apply_class_delta(
                &self.stylesheet,
                &sig,
                combined,
                rule_index,
                &mut self.cached_classes_sig,
                &mut self.unexpanded_classes,
                &mut flags,
            );
            (
                self.cached_has_sibling_comb,
                self.cached_has_descendant_pseudo,
                self.cached_has_exact_nth,
            ) = flags;
            if !changed {
                return false;
            }
            if !needs_compact {
                return true;
            }
        }
        let (combined, unexpanded, (sib, desc, exact_nth)) =
            build_combined_stylesheet_from_sig(&sig, &self.stylesheet);
        self.unexpanded_classes = unexpanded;
        self.cached_has_sibling_comb = sib;
        self.cached_has_descendant_pseudo = desc;
        self.cached_has_exact_nth = exact_nth;
        self.cached_rule_index = Some(RuleIndex::from_stylesheet(&combined));
        self.cached_sheet = Some(combined);
        self.cached_classes_sig = sig;
        self.style_cache_dirty = false;
        true
    }

    /// Runs layout on an external `LayoutTree` using `self.scroll_offsets` as the single source
    /// of truth, updating `self.scroll_offsets` with the clamped offsets returned by layout.
    ///
    /// # Errors
    ///
    /// Returns [`crate::RsswindError::Layout`] if `tree.compute_layout_with_scroll` fails.
    pub fn sync_layout_scroll(
        &mut self,
        tree: &mut LayoutTree,
        viewport: Rect,
    ) -> Result<LayoutSnapshot> {
        let snapshot = tree.compute_layout_with_scroll(viewport, &self.scroll_offsets)?;
        sync_clamped_scroll_offsets(&mut self.scroll_offsets, &snapshot.nodes);
        Ok(snapshot)
    }

    /// Performs style resolution, layout, and builds a cached [`DisplayList`] without cloning.
    ///
    /// # Errors
    ///
    /// Returns [`crate::RsswindError::Layout`] if layout computation fails.
    pub fn ensure_display_list(
        &mut self,
        width: u32,
        height: u32,
        dpi_scale: f32,
        clear_color: Color,
    ) -> Result<&DisplayList> {
        let scale = sanitize_dpi_scale(dpi_scale);
        #[allow(clippy::cast_precision_loss)]
        let (lw, lh) = ((width as f32) / scale, (height as f32) / scale);
        let _ = self.run_layout_pass(lw, lh, scale)?;
        let t_dl = Instant::now();
        let active_sb = self.interaction.active_scrollbar_drag.map(|d| (d.node_id, d.axis));
        let mut dl = build_display_list_with_scrollbars(
            width,
            height,
            clear_color,
            &self.resolved,
            &self.stacking,
            self.interaction.hovered_scrollbar,
            active_sb,
        );
        super::runtime_media::inject_background_images(self, &mut dl);
        super::runtime_widgets::inject_widget_primitives(self, &mut dl);
        super::runtime_caret::inject_focused_input_caret_and_selection(self, &mut dl, scale);
        self.inject_text_node_selection(&mut dl);
        self.last_frame_stats.dl_ms = t_dl.elapsed().as_secs_f32() * 1000.0;
        self.last_render_size = Some((width, height, scale));
        Ok(self.last_display_list.insert(dl))
    }

    /// Performs style resolution, layout, and returns a cloned [`DisplayList`].
    ///
    /// # Errors
    ///
    /// Returns [`crate::RsswindError::Layout`] if layout computation fails.
    pub fn layout_and_build_display_list(
        &mut self,
        width: u32,
        height: u32,
        dpi_scale: f32,
        clear_color: Color,
    ) -> Result<DisplayList> {
        self.ensure_display_list(width, height, dpi_scale, clear_color).cloned()
    }

    /// Performs style resolution, layout, and deterministic CPU rasterization in one call.
    ///
    /// # Errors
    ///
    /// Returns [`crate::RsswindError::Layout`] or [`crate::RsswindError::InvalidCanvasSize`].
    pub fn render_cpu(
        &mut self,
        width: u32,
        height: u32,
        dpi_scale: f32,
        clear_color: Color,
    ) -> Result<RenderedFrame> {
        let scale = sanitize_dpi_scale(dpi_scale);
        let _ = self.ensure_display_list(width, height, scale, clear_color)?;
        let Some(dl) = self.last_display_list.as_ref() else {
            unreachable!("ensure_display_list populated last_display_list");
        };
        rasterize_display_list_with_options(
            dl,
            &RasterOptions {
                dpi_scale: scale,
                fonts: &self.fonts,
            },
        )
    }
}
