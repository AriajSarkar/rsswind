//! Focused input caret, selection, `input_scroll_x`, and textarea vertical scroll injection.

use crate::ir::{Color, CornerRadii, NodeId, Rect};
use crate::paint::{DisplayList, DrawCommand, inner_border_box};

use super::node::NodeKind;
use super::runtime::AppState;
use super::runtime_style::clamp_boundary;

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
    let (text_str, eff_caret, eff_sel) = resolve_input_text_and_selection(ui_node);
    let (content_rect, _) = inner_border_box(rn.bounds, rn.style.radii, rn.style.borders);
    let caret_color = rn.style.caret_color.unwrap_or(rn.style.text.color);
    let clip = rn.clip_rect.or(Some(content_rect));
    let sel_fill = rn.style.selection_bg.unwrap_or_else(|| Color::from_srgb_u8(59, 130, 246, 96));
    let sel_text = rn.style.selection_fg;
    let base_text_style = rn.style.text.clone();
    let text_aa = rn.style.text_aa;
    let (mut caret_rect, mut sel_rects) = app.layout_tree.measure_input_caret_and_selection(
        &text_str,
        &base_text_style,
        content_rect,
        eff_caret,
        eff_sel,
    );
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
    }
    app.set_last_caret_rect(caret_rect);
    let _ = scale;
    let insert_at = find_text_run_idx(dl, content_rect, rn.bounds).unwrap_or(dl.commands.len());
    for rect in sel_rects.iter().copied().rev() {
        dl.commands.insert(
            insert_at,
            DrawCommand::FillRect {
                rect,
                radii: CornerRadii::ZERO,
                color: sel_fill,
                clip,
            },
        );
    }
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
                    text: text_str.clone(),
                    style: fg_style.clone(),
                    aa_mode: text_aa,
                    text_indent: 0.0,
                    clip: Some(fg_clip),
                });
            }
        }
    }
    if let Some(cr) = caret_rect {
        dl.commands.push(DrawCommand::FillRect {
            rect: cr,
            radii: CornerRadii::ZERO,
            color: caret_color,
            clip,
        });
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
        let line_px = rn.style.text.line_height.unwrap_or(rn.style.text.font_size * 1.4);
        #[allow(clippy::cast_precision_loss)]
        let est_h = (ui.value.lines().count().max(1) as f32) * line_px;
        let max_sy = (est_h - rn.bounds.height).max(0.0);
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

fn resolve_input_text_and_selection(
    ui_node: &super::node::Node,
) -> (String, usize, Option<(usize, usize)>) {
    if let Some((pre, pre_cur)) = &ui_node.preedit {
        let mut s = ui_node.value.clone();
        let at = clamp_boundary(&s, ui_node.caret);
        s.insert_str(at, pre);
        let c = at + pre_cur.map_or(pre.len(), |(_, end)| clamp_boundary(pre, end));
        let sel = pre_cur
            .map(|(a, b)| (at + clamp_boundary(pre, a.min(b)), at + clamp_boundary(pre, a.max(b))))
            .filter(|(a, b)| a < b)
            .or_else(|| (!pre.is_empty()).then_some((at, at + pre.len())));
        (s, c, sel)
    } else {
        (ui_node.value.clone(), ui_node.caret, ui_node.selection)
    }
}

fn find_text_run_idx(dl: &DisplayList, content_rect: Rect, rn_bounds: Rect) -> Option<usize> {
    dl.commands
        .iter()
        .position(
            |cmd| matches!(cmd, DrawCommand::TextRun { bounds, .. } if *bounds == content_rect),
        )
        .or_else(|| {
            dl.commands.iter().position(
                |cmd| matches!(cmd, DrawCommand::TextRun { bounds, .. } if *bounds == rn_bounds),
            )
        })
}

fn shift_input_draw_commands(
    dl: &mut DisplayList,
    _id: NodeId,
    content_rect: Rect,
    rn_bounds: Rect,
    sx: f32,
    sy: f32,
) {
    if let Some(idx) = find_text_run_idx(dl, content_rect, rn_bounds)
        && let Some(DrawCommand::TextRun {
            bounds,
            ..
        }) = dl.commands.get_mut(idx)
    {
        bounds.x -= sx;
        bounds.y -= sy;
    }
}

fn intersect_rect(a: Rect, b: Rect) -> Rect {
    let (x0, y0) = (a.x.max(b.x), a.y.max(b.y));
    let (x1, y1) = ((a.x + a.width).min(b.x + b.width), (a.y + a.height).min(b.y + b.height));
    Rect {
        x: x0,
        y: y0,
        width: (x1 - x0).max(0.0),
        height: (y1 - y0).max(0.0),
    }
}
