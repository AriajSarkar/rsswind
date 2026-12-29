//! Background-image repeat/space/round tile emitter extracted from `display_list_gpu_bg.rs`.

use vello_gpu::Image;
use vello_gpu::Scene;
use vello_gpu::kurbo::Affine;

use super::display_list_gpu_helpers::to_kurbo_rect;
use crate::ir::{BgRepeat, Rect};

pub(super) struct TileSpec {
    pub(super) rect: Rect,
    pub(super) origin: [f32; 2],
    pub(super) size: [f32; 2],
    pub(super) scale: (f64, f64),
    pub(super) repeat: BgRepeat,
}

fn axis_step(cont: f32, tile: f32, repeat: BgRepeat, is_x: bool) -> (f32, f32) {
    let reps = match repeat {
        BgRepeat::Repeat | BgRepeat::Space | BgRepeat::Round => true,
        BgRepeat::NoRepeat => false,
        BgRepeat::RepeatX => is_x,
        BgRepeat::RepeatY => !is_x,
    };
    if !reps {
        return (tile, tile);
    }
    match repeat {
        BgRepeat::Round => {
            let adj = cont / (cont / tile).round().max(1.0);
            (adj, adj)
        }
        BgRepeat::Space => {
            let n = (cont / tile).floor().max(1.0);
            if n <= 1.0 {
                (tile, tile)
            } else {
                (tile, tile + ((cont - n * tile) / (n - 1.0)).max(0.0))
            }
        }
        _ => (tile, tile),
    }
}

pub(super) fn draw_bg_tiles(s: &mut Scene, spec: &TileSpec, img: &Image) {
    let [ox, oy] = spec.origin;
    let [tw0, th0] = spec.size;
    let rect = spec.rect;
    let (tw, step_x) = axis_step(rect.width, tw0, spec.repeat, true);
    let (th, step_y) = axis_step(rect.height, th0, spec.repeat, false);
    let x_rep = matches!(
        spec.repeat,
        BgRepeat::Repeat | BgRepeat::RepeatX | BgRepeat::Space | BgRepeat::Round
    );
    let y_rep = matches!(
        spec.repeat,
        BgRepeat::Repeat | BgRepeat::RepeatY | BgRepeat::Space | BgRepeat::Round
    );
    let scale = (
        spec.scale.0 * f64::from(tw / tw0.max(1e-4)),
        spec.scale.1 * f64::from(th / th0.max(1e-4)),
    );
    let start_x = if x_rep && spec.repeat != BgRepeat::Space {
        rect.x - (rect.x - ox).rem_euclid(step_x)
    } else if spec.repeat == BgRepeat::Space {
        rect.x
    } else {
        ox
    };
    let start_y = if y_rep && spec.repeat != BgRepeat::Space {
        rect.y - (rect.y - oy).rem_euclid(step_y)
    } else if spec.repeat == BgRepeat::Space {
        rect.y
    } else {
        oy
    };
    let mut y = start_y;
    for _ in 0..(if y_rep {
        64
    } else {
        1
    }) {
        if y >= rect.y + rect.height {
            break;
        }
        let mut x = start_x;
        for _ in 0..(if x_rep {
            64
        } else {
            1
        }) {
            if x >= rect.x + rect.width {
                break;
            }
            s.set_paint(img.clone());
            s.set_paint_transform(
                Affine::translate((f64::from(x), f64::from(y)))
                    * Affine::scale_non_uniform(scale.0, scale.1),
            );
            s.fill_rect(&to_kurbo_rect(Rect {
                x,
                y,
                width: tw,
                height: th,
            }));
            s.reset_paint_transform();
            if !x_rep {
                break;
            }
            x += step_x;
        }
        if !y_rep {
            break;
        }
        y += step_y;
    }
}
