//! Layer, shadow, outline, and gradient encoders for `vello_gpu::Scene`.

use vello_gpu::Scene;
use vello_gpu::filter_effects::{EdgeMode, Filter, FilterGraph, FilterPrimitive};
use vello_gpu::kurbo::{Affine, Stroke};
use vello_gpu::peniko::{BlendMode, Compose, Mix};

pub(super) use super::display_list_gpu_helpers::to_peniko_gradient;
use super::display_list_gpu_helpers::{
    rounded_path, to_alpha_color, to_kurbo_rect, transform_to_affine,
};
use super::display_list_gpu_text::with_clip;
use crate::ir::{
    BoxShadow, CornerRadii, DropShadow, Gradient as IrGradient, MaskSpec, Outline, Rect,
    Transform2D,
};

pub(super) struct LayerFrame {
    pub(super) prev_transform: Affine,
    pub(super) pushed_layers: u8,
    pub(super) pushed_clips: u8,
    pub(super) is_identity_transform: bool,
    pub(super) mask: Option<(IrGradient, Rect, Affine)>,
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
    mask: &MaskSpec,
    mask_rect: Rect,
    drop_shadows: &[DropShadow],
    clip_rect: Option<Rect>,
    clip_radii: Option<(Rect, CornerRadii)>,
    transform: Transform2D,
    current_transform: &mut Affine,
    layer_stack: &mut Vec<LayerFrame>,
) {
    let prev_transform = *current_transform;
    let mut pushed_clips = 0_u8;
    let mut pushed_layers = 0_u8;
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
    if clip_path.is_some() || op.is_some() || filter.is_some() {
        scene.push_layer(clip_path.as_ref(), None, op, None, filter);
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
            Some((g.clone(), mask_rect, *current_transform))
        }
    };
    layer_stack.push(LayerFrame {
        prev_transform,
        pushed_layers,
        pushed_clips,
        is_identity_transform,
        mask: grad_mask,
    });
}

pub(super) fn encode_layer_end(
    scene: &mut Scene,
    current_transform: &mut Affine,
    layer_stack: &mut Vec<LayerFrame>,
) {
    if let Some(frame) = layer_stack.pop() {
        if let Some((grad, mask_rect, mask_xf)) = frame.mask {
            scene.set_transform(mask_xf);
            scene.push_blend_layer(BlendMode::new(Mix::Normal, Compose::DestIn));
            scene.set_paint(to_peniko_gradient(mask_rect, &grad));
            scene.fill_rect(&to_kurbo_rect(mask_rect));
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

pub(super) fn encode_box_shadow(
    scene: &mut Scene,
    rect: Rect,
    radii: CornerRadii,
    shadow: BoxShadow,
    clip: Option<Rect>,
) {
    with_clip(scene, clip, |s| {
        let sr = Rect {
            x: rect.x + shadow.offset_x - shadow.spread,
            y: rect.y + shadow.offset_y - shadow.spread,
            width: (rect.width + shadow.spread * 2.0).max(0.0),
            height: (rect.height + shadow.spread * 2.0).max(0.0),
        };
        let rad = radii.top_left.max(0.0);
        s.set_paint(to_alpha_color(shadow.color));
        if shadow.inset {
            s.fill_blurred_rounded_rect_in(
                &rounded_path(rect, radii),
                &to_kurbo_rect(sr),
                rad,
                shadow.blur.max(0.0) * 0.5,
                true,
            );
        } else {
            s.fill_blurred_rounded_rect(&to_kurbo_rect(sr), rad, shadow.blur.max(0.0) * 0.5);
        }
    });
}

pub(super) fn encode_outline(
    scene: &mut Scene,
    rect: Rect,
    radii: CornerRadii,
    outline: Outline,
    clip: Option<Rect>,
) {
    if outline.width <= 0.0 || outline.color.a <= 0.0 {
        return;
    }
    with_clip(scene, clip, |s| {
        let expand = outline.offset + outline.width * 0.5;
        let or = Rect {
            x: rect.x - expand,
            y: rect.y - expand,
            width: (rect.width + expand * 2.0).max(0.0),
            height: (rect.height + expand * 2.0).max(0.0),
        };
        let rad = CornerRadii {
            top_left: (radii.top_left + expand).max(0.0),
            top_right: (radii.top_right + expand).max(0.0),
            bottom_right: (radii.bottom_right + expand).max(0.0),
            bottom_left: (radii.bottom_left + expand).max(0.0),
        };
        s.set_paint(to_alpha_color(outline.color));
        s.set_stroke(Stroke::new(f64::from(outline.width)));
        s.stroke_path(&rounded_path(or, rad));
    });
}

#[allow(clippy::too_many_arguments)]
pub(super) fn encode_scrollbar(
    scene: &mut Scene,
    viewport: Rect,
    content_height: f32,
    scroll_y: f32,
    style: crate::ir::ScrollbarStyle,
    hovered: bool,
    clip: Option<Rect>,
) {
    with_clip(scene, clip, |s| {
        if let Some(geom) = crate::paint::compute_vertical_scrollbar(
            viewport,
            content_height,
            scroll_y,
            style,
            hovered,
        ) {
            let fallback = crate::ir::Color::from_srgb_u8(160, 160, 160, 140);
            s.set_paint(to_alpha_color(style.thumb_color.unwrap_or(fallback)));
            s.fill_path(&rounded_path(geom.thumb, CornerRadii::all(geom.thumb.width * 0.5)));
        }
    });
}
