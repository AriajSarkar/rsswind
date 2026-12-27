//! Corner resize drag-handle interaction and grip rendering for resizable `textarea`/containers.

use crate::ir::{Color, CornerRadii, CursorKind, Rect, ResizeMode, ResolvedNode};
use crate::paint::{DisplayList, DrawCommand};

use super::events::{EventResult, hit_test};
use super::interaction_state::ResizeDrag;
use super::node::NodeKind;
use super::query::find_node;
use super::runtime::AppState;

const RESIZE_HANDLE_PX: f32 = 14.0;
const MIN_RESIZE_PX: f32 = 40.0;

impl AppState {
    pub(super) fn resize_handle_cursor_at(&self, x: f32, y: f32) -> Option<CursorKind> {
        let (_, mode) = self.hit_resize_handle(x, y)?;
        Some(match mode {
            ResizeMode::Horizontal => CursorKind::EwResize,
            ResizeMode::Vertical | ResizeMode::Both => CursorKind::NsResize,
            ResizeMode::None => CursorKind::Default,
        })
    }

    pub(super) fn try_resize_pointer_down(&mut self, x: f32, y: f32) -> Option<EventResult> {
        let (rn, mode) = self.hit_resize_handle(x, y)?;
        self.interaction.active_resize_drag = Some(ResizeDrag {
            node_id: rn.id,
            start_pointer: [x, y],
            start_size: [rn.bounds.width, rn.bounds.height],
            mode,
        });
        self.dirty = true;
        Some(self.event_result(true, None, None, None))
    }

    pub(super) fn try_resize_drag_move(&mut self, x: f32, y: f32) -> Option<EventResult> {
        let drag = self.interaction.active_resize_drag?;
        let dx = x - drag.start_pointer[0];
        let dy = y - drag.start_pointer[1];
        let w = if matches!(drag.mode, ResizeMode::Horizontal | ResizeMode::Both) {
            (drag.start_size[0] + dx).max(MIN_RESIZE_PX)
        } else {
            drag.start_size[0]
        };
        let h = if matches!(drag.mode, ResizeMode::Vertical | ResizeMode::Both) {
            (drag.start_size[1] + dy).max(MIN_RESIZE_PX)
        } else {
            drag.start_size[1]
        };
        let prev = self.interaction.resize_overrides.insert(drag.node_id, [w, h]);
        let changed = prev != Some([w, h]);
        if changed {
            self.dirty = true;
        }
        Some(self.event_result(changed, None, None, None))
    }

    pub(super) fn release_resize_drag(&mut self) -> bool {
        self.interaction.active_resize_drag.take().is_some()
    }

    fn hit_resize_handle(&self, x: f32, y: f32) -> Option<(ResolvedNode, ResizeMode)> {
        let hit = hit_test(&self.resolved, &self.stacking, x, y)?;
        let rn = self.resolved.iter().find(|n| n.id == hit)?;
        if rn.style.resize == ResizeMode::None {
            return None;
        }
        let ui = find_node(&self.root, hit)?;
        if ui.disabled || (ui.kind != NodeKind::Input && ui.kind != NodeKind::Container) {
            return None;
        }
        if ui.kind == NodeKind::Input && !ui.multiline {
            return None;
        }
        let r = rn.bounds;
        let in_x = x >= r.x + r.width - RESIZE_HANDLE_PX && x <= r.x + r.width;
        let in_y = y >= r.y + r.height - RESIZE_HANDLE_PX && y <= r.y + r.height;
        (in_x && in_y).then(|| (rn.clone(), rn.style.resize))
    }

    pub(super) fn inject_resize_grips(&self, dl: &mut DisplayList) {
        let grip = Color::from_srgb_u8(148, 163, 184, 170);
        for rn in &self.resolved {
            if rn.style.resize == ResizeMode::None {
                continue;
            }
            let r = rn.bounds;
            for offset in [4.0_f32, 8.0_f32] {
                dl.commands.push(DrawCommand::FillRect {
                    rect: Rect {
                        x: r.x + r.width - offset - 2.0,
                        y: r.y + r.height - offset - 2.0,
                        width: offset,
                        height: 1.5,
                    },
                    radii: CornerRadii::ZERO,
                    color: grip,
                    clip: rn.clip_rect.or(Some(r)),
                });
            }
        }
    }
}
