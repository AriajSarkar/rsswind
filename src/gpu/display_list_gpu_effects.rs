//! Layer, shadow, outline, and gradient encoders for `vello_gpu::Scene`.
//!
//! Upstream gap (`vello_common 0.5.0` / `vello_gpu 0.5.0`): `Scene::push_layer(..., Some(mask), ..)`
//! panics with `unimplemented!("mask layers are currently not supported")`; gradient alpha masks
//! therefore compose via `Compose::DestIn` blend layers (and luminance masks use `pooled_layer.rs`
//! + `luminance_mask_gpu.rs`). Remove the `DestIn` fallback once `vello_gpu` supports mask layers.

use vello_gpu::Scene;
use vello_gpu::filter_effects::{EdgeMode, Filter, FilterFunction, FilterGraph, FilterPrimitive};
use vello_gpu::kurbo::Affine;
use vello_gpu::peniko::{BlendMode, Compose, Mix};

use super::display_list_gpu_gradient::to_peniko_gradient;
use super::display_list_gpu_helpers::{
    has_radius, rounded_path, to_alpha_color, to_kurbo_rect, to_peniko_blend, transform_to_affine,
};
use super::display_list_gpu_text::with_clip;
use crate::ir::{
    BlendMode as IrBlendMode, BoxShadow, CornerRadii, DropShadow, Gradient as IrGradient, MaskMode,
    MaskSpec, Rect, Transform2D,
};

pub(super) struct LayerFrame {
    pub(super) prev_transform: Affine,
    pub(super) pushed_layers: u8,
    pub(super) pushed_clips: u8,
    pub(super) is_identity_transform: bool,
    pub(super) clip_rect: Option<Rect>,
    pub(super) mask: Option<(IrGradient, MaskMode, Rect, Affine)>,
}

fn build_layer_filter(blur_radius: f32, drop_shadows: &[DropShadow]) -> Option<Filter> {
    let has_blur = blur_radius > 0.05;
    if !has_blur && drop_shadows.is_empty() {
        return None;
    }
    let mut graph = FilterGraph::new();
    let mut last_id = None;
    if has_blur {
        last_id = Some(
            graph.add(FilterPrimitive::gaussian_blur(blur_radius * 0.5, EdgeMode::None), None),
        );
    }
    for ds in drop_shadows {
        if ds.color.a <= 0.0 {
            continue;
        }
        last_id = Some(graph.add(
            FilterPrimitive::DropShadow {
                dx: ds.offset_x,
                dy: ds.offset_y,
                std_deviation: ds.blur.max(0.0) * 0.5,
                color: to_alpha_color(ds.color),
                edge_mode: EdgeMode::None,
            },
            None,
        ));
    }
    let output = last_id?;
    graph.set_output(output);
    Some(Filter {
        graph: std::sync::Arc::new(graph),
    })
}

#[allow(clippy::too_many_arguments)]
pub(super) fn encode_layer_begin(
    scene: &mut Scene,
    opacity: f32,
    blur_radius: f32,
    blend_mode: IrBlendMode,
    mask: &MaskSpec,
    mask_mode: MaskMode,
    mask_rect: Rect,
    drop_shadows: &[DropShadow],
    clip_rect: Option<Rect>,
    clip_radii: Option<(Rect, CornerRadii)>,
    transform: Transform2D,
    current_transform: &mut Affine,
    layer_stack: &mut Vec<LayerFrame>,
) {
    let prev_transform = *current_transform;
    let (mut pushed_clips, mut pushed_layers) = (0_u8, 0_u8);
    if let Some(cr) = clip_rect {
        scene.push_clip_rect(&to_kurbo_rect(cr));
        pushed_clips = pushed_clips.saturating_add(1);
    }
    let is_identity_transform = transform.is_identity();
    if !is_identity_transform {
        *current_transform *= transform_to_affine(transform, mask_rect);
        scene.set_transform(*current_transform);
    }
    let clip_path = clip_radii.map(|(r, rad)| rounded_path(r, rad));
    let filter = build_layer_filter(blur_radius, drop_shadows);
    let op = (opacity < 0.999).then_some(opacity.clamp(0.0, 1.0));
    let blend = to_peniko_blend(blend_mode);
    if clip_path.is_some() || op.is_some() || filter.is_some() || blend.is_some() {
        scene.push_layer(clip_path.as_ref(), blend, op, None, filter);
        pushed_layers = pushed_layers.saturating_add(1);
    }
    let grad_mask = match mask {
        MaskSpec::None => None,
        MaskSpec::RoundedRect(radii) => {
            let path = rounded_path(mask_rect, *radii);
            scene.push_layer(Some(&path), None, None, None, None);
            pushed_layers = pushed_layers.saturating_add(1);
            None
        }
        MaskSpec::LinearGradient(g) | MaskSpec::RadialGradient(g) | MaskSpec::ConicGradient(g) => {
            scene.push_clip_rect(&to_kurbo_rect(mask_rect));
            pushed_clips = pushed_clips.saturating_add(1);
            scene.push_layer(None, None, None, None, None);
            pushed_layers = pushed_layers.saturating_add(1);
            Some((g.clone(), mask_mode, mask_rect, *current_transform))
        }
    };
    layer_stack.push(LayerFrame {
        prev_transform,
        pushed_layers,
        pushed_clips,
        is_identity_transform,
        clip_rect,
        mask: grad_mask,
    });
}

pub(super) fn encode_layer_end(
    scene: &mut Scene,
    current_transform: &mut Affine,
    layer_stack: &mut Vec<LayerFrame>,
) {
    if let Some(frame) = layer_stack.pop() {
        if let Some((grad, _mode, mask_rect, mask_xf)) = frame.mask {
            let (peniko_grad, grad_xf) = to_peniko_gradient(mask_rect, &grad);
            scene.set_transform(mask_xf);
            scene.push_blend_layer(BlendMode::new(Mix::Normal, Compose::DestIn));
            scene.set_paint(peniko_grad);
            scene.set_paint_transform(grad_xf);
            scene.fill_rect(&to_kurbo_rect(mask_rect));
            scene.reset_paint_transform();
            scene.pop_layer();
        }
        *current_transform = frame.prev_transform;
        scene.set_transform(*current_transform);
        for _ in 0..frame.pushed_layers {
            scene.pop_layer();
        }
        for _ in 0..frame.pushed_clips {
            scene.pop_clip();
        }
    }
}

pub(super) fn encode_fill(
    scene: &mut Scene,
    rect: Rect,
    radii: CornerRadii,
    clip: Option<Rect>,
    paint: impl Into<vello_gpu::PaintType>,
) {
    with_clip(scene, clip, |s| {
        s.set_paint(paint);
        if super::display_list_gpu_helpers::has_radius(radii) {
            s.fill_path(&rounded_path(rect, radii));
        } else {
            s.fill_rect(&to_kurbo_rect(rect));
        }
    });
}

pub(super) fn encode_fill_with_transform(
    scene: &mut Scene,
    rect: Rect,
    radii: CornerRadii,
    clip: Option<Rect>,
    paint: impl Into<vello_gpu::PaintType>,
    paint_xf: Affine,
) {
    with_clip(scene, clip, |s| {
        s.set_paint(paint);
        s.set_paint_transform(paint_xf);
        if has_radius(radii) {
            s.fill_path(&rounded_path(rect, radii));
        } else {
            s.fill_rect(&to_kurbo_rect(rect));
        }
        s.reset_paint_transform();
    });
}

pub(super) fn encode_blended_gradient(
    scene: &mut Scene,
    rect: Rect,
    radii: CornerRadii,
    gradient: &IrGradient,
    blend_mode: IrBlendMode,
    clip: Option<Rect>,
) {
    let (grad, grad_xf) = to_peniko_gradient(rect, gradient);
    let bm = to_peniko_blend(blend_mode);
    if bm.is_some() {
        scene.push_layer(None, bm, None, None, None);
    }
    encode_fill_with_transform(scene, rect, radii, clip, grad, grad_xf);
    if bm.is_some() {
        scene.pop_layer();
    }
}

pub(super) fn emit_clear_if_blended(
    cmds: &[crate::paint::DrawCommand],
    scene: &mut Scene,
    viewport: Rect,
    fallback_clear: Option<crate::ir::Color>,
    clear: &mut crate::ir::Color,
) -> bool {
    use crate::paint::DrawCommand;
    let has_blend = cmds.iter().any(|c| {
        matches!(
            c,
            DrawCommand::FillGradient { blend_mode, .. }
                | DrawCommand::BackgroundImage { blend_mode, .. }
                | DrawCommand::BeginLayer { blend_mode, .. }
                if *blend_mode != IrBlendMode::Normal
        )
    });
    if has_blend && let Some(DrawCommand::Clear(c)) = cmds.first() {
        let bg = if *c == crate::ir::Color::TRANSPARENT {
            fallback_clear.unwrap_or(*c)
        } else {
            *c
        };
        *clear = bg;
        if bg.a >= 0.999 {
            encode_fill(scene, viewport, CornerRadii::ZERO, None, to_alpha_color(bg));
        }
        return true;
    }
    false
}

pub(super) fn is_uniform_radii(r: CornerRadii) -> bool {
    (r.top_left - r.top_right).abs() < 0.05
        && (r.top_left - r.bottom_right).abs() < 0.05
        && (r.top_left - r.bottom_left).abs() < 0.05
}

pub(super) fn encode_box_shadow(
    scene: &mut Scene,
    rect: Rect,
    radii: CornerRadii,
    shadow: BoxShadow,
    clip: Option<Rect>,
) {
    let sr = Rect {
        x: rect.x + shadow.offset_x - shadow.spread,
        y: rect.y + shadow.offset_y - shadow.spread,
        width: (rect.width + shadow.spread * 2.0).max(0.0),
        height: (rect.height + shadow.spread * 2.0).max(0.0),
    };
    with_clip(scene, clip, |s| {
        let sigma = shadow.blur.max(0.0) * 0.5;
        let rad = radii.top_left.max(0.0);
        s.set_paint(to_alpha_color(shadow.color));
        if shadow.inset {
            s.fill_blurred_rounded_rect_in(
                &rounded_path(rect, radii),
                &to_kurbo_rect(sr),
                rad,
                sigma,
                true,
            );
        } else if is_uniform_radii(radii) {
            s.fill_blurred_rounded_rect(&to_kurbo_rect(sr), rad, sigma);
        } else {
            let has_blur = sigma > 0.05;
            if has_blur {
                let filter = Filter::from_function(FilterFunction::Blur {
                    radius: sigma,
                });
                s.push_layer(None, None, None, None, Some(filter));
            }
            s.fill_path(&rounded_path(sr, radii));
            if has_blur {
                s.pop_layer();
            }
        }
    });
}
