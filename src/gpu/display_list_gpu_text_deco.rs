//! Text-decoration segment stroking and `skip-ink` alpha mask rasterization helpers.

use vello_gpu::Scene;
use vello_gpu::kurbo::Affine;

use super::display_list_gpu_stroke::wavy_segment_path;
use super::text_cache::CachedGlyphRun;
use crate::ir::{LineStyle, Rect};

pub(super) fn stroke_deco_segments(
    scene: &mut Scene,
    segs: &[(f32, f32)],
    yf: f64,
    th: f64,
    st: LineStyle,
) {
    for &(sx0, sx1) in segs {
        let (ax, bx) = (f64::from(sx0), f64::from(sx1));
        if bx <= ax + 0.25 {
            continue;
        }
        match st {
            LineStyle::Wavy => scene.stroke_path(&wavy_segment_path(ax, bx, yf, th)),
            LineStyle::Double => {
                let gap = (th * 0.9).max(1.2);
                for dy in [-gap * 0.5, gap * 0.5] {
                    let mut p = vello_gpu::kurbo::BezPath::new();
                    p.move_to((ax, yf + dy));
                    p.line_to((bx, yf + dy));
                    scene.stroke_path(&p);
                }
            }
            _ => {
                let mut p = vello_gpu::kurbo::BezPath::new();
                p.move_to((ax, yf));
                p.line_to((bx, yf));
                scene.stroke_path(&p);
            }
        }
    }
}

pub(super) fn rasterize_skip_alpha(
    bounds: Rect,
    ox: f32,
    oy: f32,
    eff_scale: f32,
    runs: &[CachedGlyphRun],
) -> Option<(Vec<u8>, u32, u32)> {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let (w, h) = (
        bounds.width.ceil().clamp(1.0, 2048.0) as u16,
        bounds.height.ceil().clamp(1.0, 512.0) as u16,
    );
    if runs.is_empty() || usize::from(w) * usize::from(h) > 512 * 1024 {
        return None;
    }
    let mut ctx = vello_cpu::RenderContext::new(w, h);
    let mut cpu_res = vello_cpu::Resources::new();
    let inv = f64::from(1.0 / eff_scale.max(1e-4));
    ctx.set_transform(Affine::translate((f64::from(ox), f64::from(oy))) * Affine::scale(inv));
    ctx.set_paint(vello_gpu::color::AlphaColor::<vello_gpu::color::Srgb>::WHITE);
    for run in runs {
        let mut gb = ctx
            .glyph_run(&mut cpu_res, &run.font)
            .font_size(run.font_size)
            .hint(true)
            .normalized_coords(&run.coords);
        if let Some(sk) = run.skew {
            gb = gb.glyph_transform(Affine::skew(f64::from(sk.tan()), 0.0));
        }
        let _ = gb.fill_glyphs(run.glyphs.iter().copied());
    }
    ctx.flush();
    let mut pm = vello_cpu::Pixmap::new(w, h);
    ctx.render(&mut pm, &mut cpu_res);
    let rgba = pm.take_rgba8(vello_gpu::peniko::ImageAlphaType::Alpha);
    let alpha = rgba.as_chunks::<4>().0.iter().map(|p| p[3]).collect();
    Some((alpha, u32::from(w), u32::from(h)))
}
