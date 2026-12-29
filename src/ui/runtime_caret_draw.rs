//! Draw-command emission and input text-run shift helpers for focused text inputs.

use crate::ir::{Color, CornerRadii, NodeId, Rect};
use crate::paint::{DisplayList, DrawCommand};

use super::runtime_style::clamp_boundary;

pub(super) struct ResolvedInputEdit {
    pub(super) text: String,
    pub(super) caret: usize,
    pub(super) selection: Option<(usize, usize)>,
    pub(super) preedit_range: Option<(usize, usize)>,
}

pub(super) fn resolve_input_text_and_selection(ui_node: &super::node::Node) -> ResolvedInputEdit {
    if let Some((pre, pre_cur)) = &ui_node.preedit {
        let mut text = ui_node.value.clone();
        let at = clamp_boundary(&text, ui_node.caret);
        text.insert_str(at, pre);
        let caret = at + pre_cur.map_or(pre.len(), |(_, end)| clamp_boundary(pre, end));
        let preedit_range = (!pre.is_empty()).then_some((at, at + pre.len()));
        // Only treat an explicit non-empty sub-clause cursor range as highlighted; full preedit
        // uses a dedicated IME underline instead of a selection fill.
        let selection = pre_cur
            .map(|(a, b)| (at + clamp_boundary(pre, a.min(b)), at + clamp_boundary(pre, a.max(b))))
            .filter(|(a, b)| a < b && Some((*a, *b)) != preedit_range);
        ResolvedInputEdit {
            text,
            caret,
            selection,
            preedit_range,
        }
    } else {
        ResolvedInputEdit {
            text: ui_node.value.clone(),
            caret: ui_node.caret,
            selection: ui_node.selection,
            preedit_range: None,
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn emit_selection_and_preedit(
    dl: &mut DisplayList,
    insert_at: usize,
    sel_rects: &[Rect],
    preedit_rects: &[Rect],
    caret_rect: Option<Rect>,
    sel_fill: Color,
    caret_color: Color,
    clip: Option<Rect>,
) {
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
    let thickness = if sel_rects.is_empty() {
        1.5
    } else {
        2.5
    };
    for rect in preedit_rects {
        dl.commands.push(DrawCommand::FillRect {
            rect: Rect {
                x: rect.x,
                y: rect.y + (rect.height - thickness).max(0.0),
                width: rect.width,
                height: thickness,
            },
            radii: CornerRadii::ZERO,
            color: caret_color,
            clip,
        });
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

pub(super) fn find_text_run_idx(
    dl: &DisplayList,
    content_rect: Rect,
    rn_bounds: Rect,
) -> Option<usize> {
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

pub(super) fn shift_input_draw_commands(
    dl: &mut DisplayList,
    _id: NodeId,
    content_rect: Rect,
    rn_bounds: Rect,
    sx: f32,
    sy: f32,
) {
    for cmd in &mut dl.commands {
        if let DrawCommand::TextRun {
            bounds,
            ..
        } = cmd
            && (*bounds == content_rect || *bounds == rn_bounds)
        {
            bounds.x -= sx;
            bounds.y -= sy;
        }
    }
}

pub(super) fn intersect_rect(a: Rect, b: Rect) -> Rect {
    let (x0, y0) = (a.x.max(b.x), a.y.max(b.y));
    let (x1, y1) = ((a.x + a.width).min(b.x + b.width), (a.y + a.height).min(b.y + b.height));
    Rect {
        x: x0,
        y: y0,
        width: (x1 - x0).max(0.0),
        height: (y1 - y0).max(0.0),
    }
}
