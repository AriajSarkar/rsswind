//! Native vector primitives for `checkbox`, `radio`, and `progress` respecting
//! `accent-color`, `appearance: none`, and `forced-color-adjust`.

use crate::ir::{AppearanceMode, Color, CornerRadii, ForcedColorAdjust, Rect, ResolvedNode};
use crate::paint::{DisplayList, DrawCommand};

use super::node::{Node, NodeKind};
use super::query::find_node;
use super::runtime::AppState;

const DEFAULT_ACCENT_RGB: (u8, u8, u8) = (37, 99, 235);
const HIGH_CONTRAST_FG: (u8, u8, u8) = (255, 255, 255);
const HIGH_CONTRAST_BG: (u8, u8, u8) = (17, 24, 39);

/// Emits native control chrome (`checkbox`, `radio`, `progress`) into `dl`.
pub(super) fn inject_widget_primitives(app: &AppState, dl: &mut DisplayList) {
    for rn in &app.resolved {
        let Some(ui) = find_node(&app.root, rn.id) else {
            continue;
        };
        if !matches!(ui.kind, NodeKind::Checkbox | NodeKind::Radio | NodeKind::Progress)
            || rn.style.appearance == AppearanceMode::None
        {
            continue;
        }
        let accent = resolve_accent_color(rn);
        let clip = rn.clip_rect.or(Some(rn.bounds));
        match ui.kind {
            NodeKind::Checkbox => paint_checkbox(dl, ui, rn, accent, clip),
            NodeKind::Radio => paint_radio(dl, ui, rn, accent, clip),
            NodeKind::Progress => paint_progress(dl, ui, rn, accent, clip),
            _ => {}
        }
    }
}

fn resolve_accent_color(rn: &ResolvedNode) -> Color {
    let base = rn.style.accent_color.unwrap_or_else(|| {
        Color::from_srgb_u8(DEFAULT_ACCENT_RGB.0, DEFAULT_ACCENT_RGB.1, DEFAULT_ACCENT_RGB.2, 255)
    });
    if rn.style.forced_color_adjust == ForcedColorAdjust::Auto {
        let luma = 0.2126 * base.r + 0.7152 * base.g + 0.0722 * base.b;
        if luma < 0.02 {
            return Color::from_srgb_u8(
                HIGH_CONTRAST_FG.0,
                HIGH_CONTRAST_FG.1,
                HIGH_CONTRAST_FG.2,
                255,
            );
        }
    }
    base
}

fn paint_checkbox(
    dl: &mut DisplayList,
    ui: &Node,
    rn: &ResolvedNode,
    accent: Color,
    clip: Option<Rect>,
) {
    let size = rn.bounds.width.min(rn.bounds.height).clamp(12.0, 24.0);
    let box_rect = Rect {
        x: rn.bounds.x + (rn.bounds.width - size) * 0.5,
        y: rn.bounds.y + (rn.bounds.height - size) * 0.5,
        width: size,
        height: size,
    };
    let radii = CornerRadii::all(3.0);
    let active = ui.checked.unwrap_or(false) || ui.indeterminate;
    let fill = if active {
        accent
    } else if rn.style.forced_color_adjust == ForcedColorAdjust::Auto {
        Color::from_srgb_u8(HIGH_CONTRAST_BG.0, HIGH_CONTRAST_BG.1, HIGH_CONTRAST_BG.2, 48)
    } else {
        Color::TRANSPARENT
    };
    dl.commands.push(DrawCommand::FillRect {
        rect: box_rect,
        radii,
        color: fill,
        clip,
    });
    if !active {
        let border_col = Color::from_srgb_u8(148, 163, 184, 210);
        dl.commands.push(DrawCommand::Outline {
            rect: box_rect,
            radii,
            outline: crate::ir::Outline {
                width: 1.5,
                offset: -1.5,
                color: border_col,
                style: crate::ir::LineStyle::Solid,
            },
            clip,
        });
        return;
    }
    let mark = Color::WHITE;
    if ui.indeterminate {
        dl.commands.push(DrawCommand::FillRect {
            rect: Rect {
                x: box_rect.x + size * 0.22,
                y: box_rect.y + size * 0.5 - 1.0,
                width: size * 0.56,
                height: 2.0,
            },
            radii: CornerRadii::all(1.0),
            color: mark,
            clip,
        });
        return;
    }
    // Checkmark rendered with two crisp bars (short left stem + longer right leg).
    dl.commands.push(DrawCommand::FillRect {
        rect: Rect {
            x: box_rect.x + size * 0.24,
            y: box_rect.y + size * 0.52,
            width: size * 0.2,
            height: 2.0,
        },
        radii: CornerRadii::all(0.75),
        color: mark,
        clip,
    });
    dl.commands.push(DrawCommand::FillRect {
        rect: Rect {
            x: box_rect.x + size * 0.42,
            y: box_rect.y + size * 0.34,
            width: size * 0.34,
            height: 2.0,
        },
        radii: CornerRadii::all(0.75),
        color: mark,
        clip,
    });
}

fn paint_radio(
    dl: &mut DisplayList,
    ui: &Node,
    rn: &ResolvedNode,
    accent: Color,
    clip: Option<Rect>,
) {
    let size = rn.bounds.width.min(rn.bounds.height).clamp(12.0, 24.0);
    let outer = Rect {
        x: rn.bounds.x + (rn.bounds.width - size) * 0.5,
        y: rn.bounds.y + (rn.bounds.height - size) * 0.5,
        width: size,
        height: size,
    };
    let checked = ui.checked.unwrap_or(false);
    let ring_col = if checked {
        accent
    } else {
        Color::from_srgb_u8(148, 163, 184, 210)
    };
    dl.commands.push(DrawCommand::Outline {
        rect: outer,
        radii: CornerRadii::all(size * 0.5),
        outline: crate::ir::Outline {
            width: 1.5,
            offset: -1.5,
            color: ring_col,
            style: crate::ir::LineStyle::Solid,
        },
        clip,
    });
    if checked {
        let dot = size * 0.5;
        dl.commands.push(DrawCommand::FillRect {
            rect: Rect {
                x: outer.x + (size - dot) * 0.5,
                y: outer.y + (size - dot) * 0.5,
                width: dot,
                height: dot,
            },
            radii: CornerRadii::all(dot * 0.5),
            color: accent,
            clip,
        });
    }
}

fn paint_progress(
    dl: &mut DisplayList,
    ui: &Node,
    rn: &ResolvedNode,
    accent: Color,
    clip: Option<Rect>,
) {
    let r = rn.bounds;
    let h = r.height.max(4.0);
    let radii = CornerRadii::all(h * 0.5);
    let track = Color::from_srgb_u8(148, 163, 184, 64);
    dl.commands.push(DrawCommand::FillRect {
        rect: r,
        radii,
        color: track,
        clip,
    });
    let max = ui.progress_max.max(f32::EPSILON);
    let frac = ui.progress_value.map_or(0.35, |v| (v / max).clamp(0.0, 1.0));
    if frac > 0.0 {
        dl.commands.push(DrawCommand::FillRect {
            rect: Rect {
                x: r.x,
                y: r.y,
                width: (r.width * frac).max(0.0),
                height: r.height,
            },
            radii,
            color: accent,
            clip,
        });
    }
}
