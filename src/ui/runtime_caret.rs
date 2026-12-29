//! Focused input caret, selection, `input_scroll_x`, and textarea vertical scroll injection.

use crate::ir::{Color, NodeId, Rect};
use crate::paint::{DisplayList, DrawCommand, inner_border_box};

use super::node::NodeKind;
use super::runtime::AppState;
use super::runtime_caret_draw::{
    emit_selection_and_preedit, find_text_run_idx, intersect_rect,
    resolve_input_text_and_selection, shift_input_draw_commands,
};

pub(super) fn inject_focused_input_caret_and_selection(
    app: &mut AppState,
    dl: &mut DisplayList,
    scale: f32,
) {
    app.set_last_caret_rect(None);
    let Some(fid) = app.focused else {
        return;
    };
    if super::hit_targets::is_disabled_in_path(&app.root, fid) {
        return;
    }
    let Some(ui_node) = super::query::find_node(&app.root, fid) else {
        return;
    };
    if ui_node.kind != NodeKind::Input {
        return;
    }
    let Some(rn) = app.resolved.iter().find(|n| n.id == fid).cloned() else {
        return;
    };
    let edit = resolve_input_text_and_selection(ui_node);
    let (content_rect, _) = inner_border_box(rn.bounds, rn.style.radii, rn.style.borders);
    let caret_color = rn.style.caret_color.unwrap_or(rn.style.text.color);
    let clip = rn.clip_rect.or(Some(content_rect));
    let sel_fill = rn.style.selection_bg.unwrap_or_else(|| Color::from_srgb_u8(59, 130, 246, 96));
    let sel_text = rn.style.selection_fg;
    let base_text_style = rn.style.text.clone();
    let text_aa = rn.style.text_aa;
    let (mut caret_rect, mut sel_rects) = app.layout_tree.measure_input_caret_and_selection(
        &edit.text,
        &base_text_style,
        content_rect,
        edit.caret,
        edit.selection,
    );
    let mut preedit_rects = edit.preedit_range.map_or_else(Vec::new, |range| {
        app.layout_tree
            .measure_input_caret_and_selection(
                &edit.text,
                &base_text_style,
                content_rect,
                edit.caret,
                Some(range),
            )
            .1
    });
    let is_multiline = ui_node.multiline;
    let (sx, sy) = app.update_input_scroll(fid, content_rect, &mut caret_rect, is_multiline);
    if sx != 0.0 || sy != 0.0 {
        shift_input_draw_commands(dl, fid, content_rect, rn.bounds, sx, sy);
        if let Some(cr) = &mut caret_rect {
            cr.x -= sx;
            cr.y -= sy;
        }
        for sr in &mut sel_rects {
            sr.x -= sx;
            sr.y -= sy;
        }
        for pr in &mut preedit_rects {
            pr.x -= sx;
            pr.y -= sy;
        }
    }
    app.set_last_caret_rect(caret_rect);
    let _ = scale;
    let insert_at = find_text_run_idx(dl, content_rect, rn.bounds).unwrap_or(dl.commands.len());
    emit_selection_and_preedit(
        dl,
        insert_at,
        &sel_rects,
        &preedit_rects,
        caret_rect,
        sel_fill,
        caret_color,
        clip,
    );
    if let Some(fg) = sel_text
        && !sel_rects.is_empty()
    {
        let mut fg_style = base_text_style;
        fg_style.color = fg;
        let shifted_bounds = Rect {
            x: content_rect.x - sx,
            y: content_rect.y - sy,
            ..content_rect
        };
        for rect in sel_rects {
            let fg_clip = clip.map_or(rect, |c| intersect_rect(c, rect));
            if fg_clip.width > 0.0 && fg_clip.height > 0.0 {
                dl.commands.push(DrawCommand::TextRun {
                    bounds: shifted_bounds,
                    text: edit.text.clone(),
                    style: fg_style.clone(),
                    aa_mode: text_aa,
                    text_indent: 0.0,
                    clip: Some(fg_clip),
                });
            }
        }
    }
}

impl AppState {
    /// Returns the internal `(scroll_x, scroll_y)` offset applied to an overflowing input/textarea.
    #[must_use]
    pub fn input_scroll_offset(&self, id: NodeId) -> [f32; 2] {
        self.interaction.input_scroll.get(&id).copied().unwrap_or([0.0, 0.0])
    }

    pub(super) fn try_wheel_scroll_textarea(
        &mut self,
        rn: &crate::ir::ResolvedNode,
        rem_y: &mut f32,
    ) -> Option<(NodeId, [f32; 2])> {
        let ui = super::query::find_node(&self.root, rn.id)?;
        if ui.kind != NodeKind::Input || !ui.multiline || rem_y.abs() <= 0.01 {
            return None;
        }
        let (content_rect, _) = inner_border_box(rn.bounds, rn.style.radii, rn.style.borders);
        let text_val = ui.value.clone();
        let text_style = rn.style.text.clone();
        let measured_h =
            self.layout_tree
                .measure_wrapped_height(&text_val, &text_style, content_rect.width);
        let max_sy = (measured_h - content_rect.height).max(0.0);
        if max_sy <= 0.5 {
            return None;
        }
        let [sx, sy] = self.input_scroll_offset(rn.id);
        let next_sy = (sy + *rem_y).clamp(0.0, max_sy);
        let used_y = next_sy - sy;
        let scrolled = (used_y.abs() > f32::EPSILON).then(|| {
            self.interaction.input_scroll.insert(rn.id, [sx, next_sy]);
            self.dirty = true;
            *rem_y -= used_y;
            (rn.id, [sx, next_sy])
        });
        if rn.style.overscroll_y != crate::ir::OverscrollBehavior::Auto {
            *rem_y = 0.0;
        }
        scrolled
    }

    pub(super) fn update_input_scroll(
        &mut self,
        id: NodeId,
        content: Rect,
        caret_rect: &mut Option<Rect>,
        multiline: bool,
    ) -> (f32, f32) {
        let Some(cr) = *caret_rect else {
            return (0.0, 0.0);
        };
        let [mut sx, mut sy] = self.input_scroll_offset(id);
        let pad = 2.0_f32;
        if multiline {
            sx = 0.0;
            if cr.y + cr.height - sy > content.y + content.height - pad {
                sy = (cr.y + cr.height - (content.y + content.height - pad)).max(0.0);
            } else if cr.y - sy < content.y + pad {
                sy = (cr.y - (content.y + pad)).max(0.0);
            }
        } else {
            if cr.x + cr.width - sx > content.x + content.width - pad {
                sx = (cr.x + cr.width - (content.x + content.width - pad)).max(0.0);
            } else if cr.x - sx < content.x + pad {
                sx = (cr.x - (content.x + pad)).max(0.0);
            }
            sy = 0.0;
        }
        if sx == 0.0 && sy == 0.0 {
            self.interaction.input_scroll.remove(&id);
        } else {
            self.interaction.input_scroll.insert(id, [sx, sy]);
        }
        (sx, sy)
    }
}
