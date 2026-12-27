//! Phase 2 paint regression tests for text decoration, `HiDPI` `TextRun`, and gradients.

use crate::ir::{
    Color, ColorSpace, ComputedStyle, Gradient, GradientStop, HueArc as IrHueArc, NodeId, Rect,
    ResolvedNode, TEXT_DECO_UNDERLINE, TextAaMode, TextStyle, WhiteSpace,
};

use super::*;

fn px(buf: &[u8], w: u32, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * w + x) * 4) as usize;
    [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
}

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect {
        x,
        y,
        width,
        height,
    }
}

fn node(id: u64, parent: Option<u64>, bounds: Rect, style: ComputedStyle) -> ResolvedNode {
    ResolvedNode {
        id: NodeId(id),
        parent: parent.map(NodeId),
        bounds,
        clip_rect: None,
        scroll_offset: [0.0, 0.0],
        content_size: [bounds.width, bounds.height],
        style,
        text: None,
        image: None,
        children: Vec::new(),
    }
}

#[test]
fn text_decoration_and_hidpi_text_run_paint() {
    let mut fctx = parley::FontContext::new();
    let mut lctx = parley::LayoutContext::<()>::new();
    let mut buf = vec![255_u8; 160 * 48 * 4];
    let style = TextStyle {
        font_size: 16.0,
        color: Color::BLACK,
        white_space: WhiteSpace::Nowrap,
        decoration_line: TEXT_DECO_UNDERLINE,
        decoration_color: Some(Color::from_srgb_u8(220, 38, 38, 255)),
        decoration_thickness: Some(2.0),
        decoration_offset: Some(3.0),
        ..TextStyle::default()
    };
    render_styled_text(
        &mut buf,
        160,
        48,
        rect(4.0, 4.0, 152.0, 40.0),
        "Link",
        &style,
        TextAaMode::GrayscaleStemDarkened,
        None,
        &mut fctx,
        &mut lctx,
    );
    let mut red_hits = 0usize;
    for y in 20..44_u32 {
        for x in 4..60_u32 {
            let p = px(&buf, 160, x, y);
            if p[0] > 180 && p[1] < 100 && p[2] < 100 {
                red_hits += 1;
            }
        }
    }
    assert!(red_hits >= 15, "expected red underline pixels, got {red_hits}");

    let dl = build_display_list(
        320,
        96,
        Color::WHITE,
        &[ResolvedNode {
            text: Some("HiDPI".to_owned()),
            ..node(
                1,
                None,
                rect(0.0, 0.0, 160.0, 48.0),
                ComputedStyle {
                    text: TextStyle {
                        font_size: 16.0,
                        color: Color::BLACK,
                        white_space: WhiteSpace::Nowrap,
                        ..TextStyle::default()
                    },
                    ..ComputedStyle::default()
                },
            )
        }],
        &[crate::ir::StackingItem {
            node_id: NodeId(1),
            z_index: 0,
            creates_context: false,
            paint_order: 0,
            bounds: rect(0.0, 0.0, 160.0, 48.0),
            clip_rect: None,
        }],
        &[],
    );
    let Ok(hi) = rasterize_display_list_with_options(
        &dl,
        &RasterOptions {
            dpi_scale: 2.0,
            fonts: &[],
        },
    ) else {
        unreachable!("hidpi text failed");
    };
    assert!(hi.rgba.as_chunks::<4>().0.iter().any(|p| p[0] < 120));
}

#[test]
fn radial_circle_repeating_and_unsorted_gradients() {
    let unsorted = [
        GradientStop {
            color: Color::from_srgb_u8(0, 0, 255, 255),
            position: 1.0,
        },
        GradientStop {
            color: Color::from_srgb_u8(255, 0, 0, 255),
            position: 0.0,
        },
    ];
    let mid = sample_stops(&unsorted, 0.5, ColorSpace::LinearSrgb, HueArc::Shorter);
    assert!((mid.r - 0.5).abs() < 0.05 && (mid.b - 0.5).abs() < 0.05);

    let circle = Gradient::Radial {
        center: [0.5, 0.5],
        radius: 0.25,
        radial_circle: true,
        space: ColorSpace::Srgb,
        hue_arc: IrHueArc::Shorter,
        repeating: false,
        stops: vec![
            GradientStop {
                color: Color::WHITE,
                position: 0.0,
            },
            GradientStop {
                color: Color::BLACK,
                position: 1.0,
            },
        ],
    };
    // Equal pixel offsets on a 200x100 box must yield identical circular samples.
    let horiz =
        sample_gradient_in_rect(&circle, 0.5 + 20.0 / 200.0, 0.5, 200.0, 100.0, HueArc::Shorter);
    let vert =
        sample_gradient_in_rect(&circle, 0.5, 0.5 + 20.0 / 100.0, 200.0, 100.0, HueArc::Shorter);
    assert!((horiz.r - vert.r).abs() < 0.02, "horiz={horiz:?} vert={vert:?}");

    let rep = Gradient::Linear {
        angle_deg: 90.0,
        space: ColorSpace::LinearSrgb,
        hue_arc: IrHueArc::Shorter,
        repeating: true,
        stops: vec![
            GradientStop {
                color: Color::from_srgb_u8(255, 0, 0, 255),
                position: 0.0,
            },
            GradientStop {
                color: Color::from_srgb_u8(0, 0, 255, 255),
                position: 0.25,
            },
        ],
    };
    let s0 = sample_gradient_in_rect(&rep, 0.05, 0.5, 100.0, 10.0, HueArc::Shorter);
    let s1 = sample_gradient_in_rect(&rep, 0.30, 0.5, 100.0, 10.0, HueArc::Shorter);
    assert!((s0.r - s1.r).abs() < 0.02 && (s0.b - s1.b).abs() < 0.02);
}
