//! Styled stroke, border (`Double`/`Dashed`/`Dotted`/`Solid`), outline, and wavy-line helpers.

use vello_gpu::Scene;
use vello_gpu::kurbo::{BezPath, Cap, Line, Shape, Stroke};

use super::display_list_gpu_helpers::{has_radius, rounded_path, to_alpha_color};
use super::display_list_gpu_text::with_clip;
use crate::ir::{BorderSide, Borders, CornerRadii, LineStyle, Outline, Rect};

pub(crate) fn stroke_for_style(width: f32, style: LineStyle) -> Stroke {
    let w = f64::from(width.max(0.0));
    match style {
        LineStyle::Solid | LineStyle::None | LineStyle::Double | LineStyle::Wavy => Stroke::new(w),
        LineStyle::Dashed => Stroke::new(w).with_dashes(0.0, [w.max(1.0) * 2.5, w.max(1.0) * 1.5]),
        LineStyle::Dotted => {
            Stroke::new(w).with_caps(Cap::Round).with_dashes(0.0, [0.01, w.max(1.0) * 2.0])
        }
    }
}

pub(crate) fn wavy_segment_path(x0: f64, x1: f64, y: f64, thickness: f64) -> BezPath {
    let amp = thickness.max(1.0) * 1.15;
    let period = (thickness.max(1.0) * 4.0).max(4.0);
    let step = (period * 0.25).max(1.0);
    let mut path = BezPath::new();
    path.move_to((x0, y));
    let mut x = x0 + step;
    while x < x1 {
        let phase = (x - x0) * (std::f64::consts::TAU / period);
        path.line_to((x, y + phase.sin() * amp));
        x += step;
    }
    let end_phase = (x1 - x0) * (std::f64::consts::TAU / period);
    path.line_to((x1, y + end_phase.sin() * amp));
    path
}

fn expand_radii(radii: CornerRadii, delta: f32, preserve_zero: bool) -> CornerRadii {
    let adj = |r: f32| {
        if preserve_zero && r <= 0.05 {
            0.0
        } else {
            (r + delta).max(0.0)
        }
    };
    CornerRadii {
        top_left: adj(radii.top_left),
        top_right: adj(radii.top_right),
        bottom_right: adj(radii.bottom_right),
        bottom_left: adj(radii.bottom_left),
    }
}

fn stroke_double_rect(
    scene: &mut Scene,
    rect: Rect,
    radii: CornerRadii,
    offsets: [f32; 2],
    line_w: f32,
    preserve_zero: bool,
) {
    scene.set_stroke(Stroke::new(f64::from(line_w)));
    for off in offsets {
        scene.stroke_path(&rounded_path(
            expand_rect(rect, off),
            expand_radii(radii, off, preserve_zero),
        ));
    }
}

pub(crate) fn draw_borders(scene: &mut Scene, rect: Rect, radii: CornerRadii, borders: Borders) {
    let uniform = borders.top.width > 0.0
        && borders.top.style != LineStyle::None
        && borders.top.style == borders.right.style
        && borders.top.style == borders.bottom.style
        && borders.top.style == borders.left.style
        && (borders.top.width - borders.right.width).abs() < 0.01
        && (borders.top.width - borders.bottom.width).abs() < 0.01
        && (borders.top.width - borders.left.width).abs() < 0.01
        && borders.top.color == borders.right.color
        && borders.top.color == borders.bottom.color
        && borders.top.color == borders.left.color;
    if uniform && borders.top.color.a > 0.0 {
        let w = borders.top.width;
        scene.set_paint(to_alpha_color(borders.top.color));
        if borders.top.style == LineStyle::Double && w >= 2.5 {
            let lw = w / 3.0;
            stroke_double_rect(scene, rect, radii, [-lw * 0.5, -(w - lw * 0.5)], lw, false);
            return;
        }
        let inset = Rect {
            x: rect.x + w * 0.5,
            y: rect.y + w * 0.5,
            width: (rect.width - w).max(0.0),
            height: (rect.height - w).max(0.0),
        };
        scene.set_stroke(stroke_for_style(w, borders.top.style));
        scene.stroke_path(&rounded_path(inset, expand_radii(radii, -w * 0.5, false)));
        return;
    }
    let rounded = has_radius(radii);
    if rounded {
        scene.push_clip_path(&rounded_path(rect, radii));
    }
    let (x0, y0) = (f64::from(rect.x), f64::from(rect.y));
    let (x1, y1) = (x0 + f64::from(rect.width.max(0.0)), y0 + f64::from(rect.height.max(0.0)));
    let sw = |s: BorderSide| {
        if s.style == LineStyle::None {
            0.0
        } else {
            f64::from(s.width.max(0.0))
        }
    };
    let (tw, rw, bw, lw) =
        (sw(borders.top), sw(borders.right), sw(borders.bottom), sw(borders.left));
    draw_side_poly(
        scene,
        borders.top,
        [(x0, y0), (x1, y0), (x1 - rw, y0 + tw), (x0 + lw, y0 + tw)],
        (x0, y0 + tw * 0.5, x1, y0 + tw * 0.5),
    );
    draw_side_poly(
        scene,
        borders.bottom,
        [(x0 + lw, y1 - bw), (x1 - rw, y1 - bw), (x1, y1), (x0, y1)],
        (x0, y1 - bw * 0.5, x1, y1 - bw * 0.5),
    );
    draw_side_poly(
        scene,
        borders.left,
        [(x0, y0), (x0 + lw, y0 + tw), (x0 + lw, y1 - bw), (x0, y1)],
        (x0 + lw * 0.5, y0, x0 + lw * 0.5, y1),
    );
    draw_side_poly(
        scene,
        borders.right,
        [(x1 - rw, y0 + tw), (x1, y0), (x1, y1), (x1 - rw, y1 - bw)],
        (x1 - rw * 0.5, y0, x1 - rw * 0.5, y1),
    );
    if rounded {
        scene.pop_clip();
    }
}

fn draw_side_poly(
    scene: &mut Scene,
    side: BorderSide,
    pts: [(f64, f64); 4],
    mid: (f64, f64, f64, f64),
) {
    if side.width <= 0.0 || side.style == LineStyle::None || side.color.a <= 0.0 {
        return;
    }
    scene.set_paint(to_alpha_color(side.color));
    if matches!(side.style, LineStyle::Dashed | LineStyle::Dotted) {
        scene.set_stroke(stroke_for_style(side.width, side.style));
        scene.stroke_path(&Line::new((mid.0, mid.1), (mid.2, mid.3)).to_path(0.1));
        return;
    }
    if side.style == LineStyle::Double && side.width >= 2.5 {
        let lw = f64::from(side.width) / 3.0;
        let (dx, dy) = (mid.2 - mid.0, mid.3 - mid.1);
        let len = (dx * dx + dy * dy).sqrt().max(1e-4);
        let (nx, ny) = (-dy / len * lw, dx / len * lw);
        scene.set_stroke(Stroke::new(lw));
        for s in [-1.0, 1.0] {
            let l = Line::new((mid.0 + nx * s, mid.1 + ny * s), (mid.2 + nx * s, mid.3 + ny * s));
            scene.stroke_path(&l.to_path(0.1));
        }
        return;
    }
    let mut path = BezPath::new();
    path.move_to(pts[0]);
    path.line_to(pts[1]);
    path.line_to(pts[2]);
    path.line_to(pts[3]);
    path.close_path();
    scene.fill_path(&path);
}

pub(super) fn encode_outline(
    scene: &mut Scene,
    rect: Rect,
    radii: CornerRadii,
    outline: Outline,
    clip: Option<Rect>,
) {
    if outline.width <= 0.0 || outline.style == LineStyle::None || outline.color.a <= 0.0 {
        return;
    }
    with_clip(scene, clip, |s| {
        s.set_paint(to_alpha_color(outline.color));
        if outline.style == LineStyle::Double && outline.width >= 2.5 {
            let lw = outline.width / 3.0;
            let offs = [outline.offset + lw * 0.5, outline.offset + outline.width - lw * 0.5];
            stroke_double_rect(s, rect, radii, offs, lw, true);
            return;
        }
        let expand = outline.offset + outline.width * 0.5;
        s.set_stroke(stroke_for_style(outline.width, outline.style));
        s.stroke_path(&rounded_path(expand_rect(rect, expand), expand_radii(radii, expand, true)));
    });
}

pub(super) fn encode_scrollbar_cmd(scene: &mut Scene, cmd: &crate::paint::DrawCommand) {
    use crate::paint::{
        DrawCommand, ScrollbarInteractionState, compute_horizontal_scrollbar_ex,
        compute_vertical_scrollbar_ex, resolve_scrollbar_colors,
    };
    let st_of = |h: bool, a: bool| match (a, h) {
        (true, _) => ScrollbarInteractionState::Active,
        (false, true) => ScrollbarInteractionState::Hovered,
        (false, false) => ScrollbarInteractionState::Idle,
    };
    let (geom, style, st, clip) = match cmd {
        DrawCommand::OverlayScrollbar {
            viewport: vp,
            content_height: ch,
            scroll_y: sy,
            style,
            hovered: h,
            active: a,
            reserve_corner: rc,
            clip,
        } => {
            let st = st_of(*h, *a);
            let g = compute_vertical_scrollbar_ex(*vp, *ch, *sy, *style, st, *rc);
            (g, *style, st, *clip)
        }
        DrawCommand::OverlayScrollbarH {
            viewport: vp,
            content_width: cw,
            scroll_x: sx,
            style,
            hovered: h,
            active: a,
            reserve_corner: rc,
            clip,
        } => {
            let st = st_of(*h, *a);
            let g = compute_horizontal_scrollbar_ex(*vp, *cw, *sx, *style, st, *rc);
            (g, *style, st, *clip)
        }
        _ => return,
    };
    let Some(g) = geom else {
        return;
    };
    with_clip(scene, clip, |s| {
        let (tr, th) = resolve_scrollbar_colors(style, st);
        let rad = CornerRadii::all(g.radius);
        if tr.a > 0.0 {
            s.set_paint(to_alpha_color(tr));
            s.fill_path(&rounded_path(g.track, rad));
        }
        s.set_paint(to_alpha_color(th));
        s.fill_path(&rounded_path(g.thumb, rad));
    });
}

fn expand_rect(rect: Rect, expand: f32) -> Rect {
    Rect {
        x: rect.x - expand,
        y: rect.y - expand,
        width: (rect.width + expand * 2.0).max(0.0),
        height: (rect.height + expand * 2.0).max(0.0),
    }
}

pub(super) fn encode_ring(
    scene: &mut Scene,
    rect: Rect,
    radii: CornerRadii,
    ring: crate::ir::RingSpec,
    clip: Option<Rect>,
) {
    if ring.width <= 0.0 && ring.offset_width <= 0.0 {
        return;
    }
    with_clip(scene, clip, |s| {
        if ring.offset_width > 0.0 && ring.offset_color.a > 0.0 && !ring.inset {
            let e = ring.offset_width * 0.5;
            s.set_paint(to_alpha_color(ring.offset_color));
            s.set_stroke(Stroke::new(f64::from(ring.offset_width)));
            s.stroke_path(&rounded_path(expand_rect(rect, e), expand_radii(radii, e, true)));
        }
        if ring.width > 0.0 && ring.color.a > 0.0 {
            let d = if ring.inset {
                -(ring.offset_width + ring.width * 0.5)
            } else {
                ring.offset_width + ring.width * 0.5
            };
            s.set_paint(to_alpha_color(ring.color));
            s.set_stroke(Stroke::new(f64::from(ring.width)));
            s.stroke_path(&rounded_path(expand_rect(rect, d), expand_radii(radii, d, true)));
        }
    });
}
