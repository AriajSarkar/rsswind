//! Mouse caret placement, drag/word/line text selection, `user-select`, and `textarea` resize.

use std::time::Instant;

use crate::ir::{Color, CornerRadii, NodeId, UserSelect};
use crate::paint::{DisplayList, DrawCommand, inner_border_box};
use crate::shell::clipboard::write_clipboard_text;

use super::events::EventResult;
use super::input_history::{line_end, line_start, next_word_boundary, prev_word_boundary};
use super::interaction_state::TextDrag;
use super::node::NodeKind;
use super::query::{find_node, find_node_mut};
use super::runtime::AppState;
use super::runtime_events::DOUBLE_CLICK_WINDOW;
use super::runtime_style::clamp_boundary;

impl AppState {
    pub(super) fn record_click_streak(&mut self, id: NodeId) {
        let now = Instant::now();
        let count = match self.interaction.click_streak {
            Some((prev, when, n))
                if prev == id && now.duration_since(when) <= DOUBLE_CLICK_WINDOW =>
            {
                n.saturating_add(1).min(3)
            }
            _ => 1,
        };
        self.interaction.click_streak = Some((id, now, count));
    }

    pub(super) fn handle_text_pointer_down(
        &mut self,
        hit: Option<NodeId>,
        x: f32,
        y: f32,
        shift: bool,
    ) -> bool {
        let Some(id) = hit else {
            return self.interaction.text_selection.take().is_some();
        };
        let Some((kind, text, multiline, cur_caret, cur_sel)) =
            find_node(&self.root, id).map(|n| {
                let t = if n.kind == NodeKind::Input {
                    n.value.clone()
                } else {
                    n.text.clone().unwrap_or_default()
                };
                (n.kind, t, n.multiline, n.caret, n.selection)
            })
        else {
            return false;
        };
        let Some(rn) = self.resolved.iter().find(|n| n.id == id).cloned() else {
            return false;
        };
        if kind == NodeKind::Input && !super::hit_targets::is_disabled_in_path(&self.root, id) {
            let _ = self.interaction.text_selection.take();
            let byte = self.byte_offset_at(&rn, &text, x, y);
            let streak = self.interaction.click_streak.map_or(1, |(_, _, n)| n);
            let (next_caret, next_sel, anchor) =
                compute_click_selection(&text, multiline, byte, cur_caret, cur_sel, streak, shift);
            if let Some(node) = find_node_mut(&mut self.root, id) {
                node.preferred_col = None;
                node.caret = next_caret;
                node.selection = next_sel;
            }
            if streak == 1 {
                self.interaction.active_text_drag = Some(TextDrag {
                    node_id: id,
                    anchor_byte: anchor,
                    is_input: true,
                });
            }
            return true;
        }
        if kind == NodeKind::Text {
            match rn.style.user_select {
                UserSelect::None => return self.interaction.text_selection.take().is_some(),
                UserSelect::All => {
                    if text.is_empty() {
                        return false;
                    }
                    self.interaction.text_selection = Some((id, 0, text.len()));
                    return true;
                }
                UserSelect::Auto | UserSelect::Text => {
                    let byte = self.byte_offset_at(&rn, &text, x, y);
                    let streak = self.interaction.click_streak.map_or(1, |(_, _, n)| n);
                    let (_, sel, anchor) =
                        compute_click_selection(&text, true, byte, byte, None, streak, false);
                    self.interaction.text_selection = sel.map(|(a, b)| (id, a, b));
                    if streak == 1 {
                        self.interaction.active_text_drag = Some(TextDrag {
                            node_id: id,
                            anchor_byte: anchor,
                            is_input: false,
                        });
                    }
                    return true;
                }
            }
        }
        self.interaction.text_selection.take().is_some()
    }

    pub(super) fn try_text_drag_move(&mut self, x: f32, y: f32) -> Option<EventResult> {
        let drag = self.interaction.active_text_drag?;
        let Some(rn) = self.resolved.iter().find(|n| n.id == drag.node_id).cloned() else {
            self.interaction.active_text_drag = None;
            return Some(self.event_result(false, None, None, None));
        };
        let text = find_node(&self.root, drag.node_id)
            .map(|n| {
                if drag.is_input {
                    n.value.clone()
                } else {
                    n.text.clone().unwrap_or_default()
                }
            })
            .unwrap_or_default();
        let byte = self.byte_offset_at(&rn, &text, x, y);
        let sel = (byte != drag.anchor_byte)
            .then_some((drag.anchor_byte.min(byte), drag.anchor_byte.max(byte)));
        let changed = if drag.is_input {
            if let Some(node) = find_node_mut(&mut self.root, drag.node_id) {
                let c = node.caret != byte || node.selection != sel;
                node.caret = byte;
                node.selection = sel;
                c
            } else {
                false
            }
        } else {
            let next = sel.map(|(a, b)| (drag.node_id, a, b));
            let c = self.interaction.text_selection != next;
            self.interaction.text_selection = next;
            c
        };
        if changed {
            self.dirty = true;
        }
        Some(self.event_result(changed, None, None, None))
    }

    pub(super) fn release_text_drag(&mut self) -> bool {
        self.interaction.active_text_drag.take().is_some()
    }

    pub(super) fn copy_text_node_selection(&self) -> bool {
        let Some((id, a, b)) = self.interaction.text_selection else {
            return false;
        };
        let Some(text) = find_node(&self.root, id).and_then(|n| n.text.as_deref()) else {
            return false;
        };
        let (s, e) = (clamp_boundary(text, a.min(b)), clamp_boundary(text, a.max(b)));
        if s >= e {
            return false;
        }
        let _ = write_clipboard_text(&text[s..e]);
        true
    }

    pub(super) fn inject_text_node_selection(&mut self, dl: &mut DisplayList) {
        self.inject_resize_grips(dl);
        let Some((id, a, b)) = self.interaction.text_selection else {
            return;
        };
        let Some(rn) = self.resolved.iter().find(|n| n.id == id).cloned() else {
            return;
        };
        let Some(text) = rn.text.as_deref() else {
            return;
        };
        let (content_rect, _) = inner_border_box(rn.bounds, rn.style.radii, rn.style.borders);
        let (_, sel_rects) = self.layout_tree.measure_input_caret_and_selection(
            text,
            &rn.style.text,
            content_rect,
            a,
            Some((a, b)),
        );
        let sel_bg = rn.style.selection_bg.unwrap_or_else(|| Color::from_srgb_u8(59, 130, 246, 96));
        let clip = rn.clip_rect.or(Some(content_rect));
        let insert_at = dl
            .commands
            .iter()
            .position(
                |cmd| matches!(cmd, DrawCommand::TextRun { bounds, .. } if *bounds == content_rect),
            )
            .unwrap_or(dl.commands.len());
        for rect in sel_rects.into_iter().rev() {
            dl.commands.insert(
                insert_at,
                DrawCommand::FillRect {
                    rect,
                    radii: CornerRadii::ZERO,
                    color: sel_bg,
                    clip,
                },
            );
        }
    }

    fn byte_offset_at(
        &mut self,
        rn: &crate::ir::ResolvedNode,
        text: &str,
        x: f32,
        y: f32,
    ) -> usize {
        if text.is_empty() {
            return 0;
        }
        let (content_rect, _) = inner_border_box(rn.bounds, rn.style.radii, rn.style.borders);
        let [sx, sy] = self.input_scroll_offset(rn.id);
        self.layout_tree.pixel_to_byte_offset(
            text,
            &rn.style.text,
            Some(content_rect.width),
            x - content_rect.x + sx,
            y - content_rect.y + sy,
        )
    }
}

fn compute_click_selection(
    text: &str,
    multiline: bool,
    byte: usize,
    cur_caret: usize,
    cur_sel: Option<(usize, usize)>,
    streak: u8,
    shift: bool,
) -> (usize, Option<(usize, usize)>, usize) {
    let idx = clamp_boundary(text, byte);
    match streak {
        2 => {
            let (s, e) = (prev_word_boundary(text, idx), next_word_boundary(text, idx));
            let sel = (s < e).then_some((s, e));
            (e, sel, s)
        }
        3 => {
            let (s, e) = (line_start(text, idx, multiline), line_end(text, idx, multiline));
            let sel = (s < e).then_some((s, e));
            (e, sel, s)
        }
        _ if shift => {
            let anchor = match cur_sel {
                Some((a, b)) => {
                    if cur_caret == a {
                        b
                    } else {
                        a
                    }
                }
                None => clamp_boundary(text, cur_caret),
            };
            let sel = (anchor != idx).then_some((anchor.min(idx), anchor.max(idx)));
            (idx, sel, anchor)
        }
        _ => (idx, None, idx),
    }
}
