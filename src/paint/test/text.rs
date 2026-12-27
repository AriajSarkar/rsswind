//! Regression tests for text alignment, wrapping, ellipsis, vertical centering, and button borders.

use crate::ir::{
    BorderSide, Borders, Color, ComputedStyle, DisplayMode, EdgeSizes, FlexDirection, LineStyle,
    NodeId, Rect, TextAaMode, TextAlign, TextOverflow, TextStyle, WhiteSpace,
};
use crate::layout::LayoutTree;

use super::*;

fn px(buf: &[u8], w: u32, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * w + x) * 4) as usize;
    [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
}

fn dark_pixel_x_range(
    buf: &[u8],
    w: u32,
    x0: u32,
    x1: u32,
    y0: u32,
    y1: u32,
) -> Option<(u32, u32)> {
    let mut min_x = u32::MAX;
    let mut max_x = 0;
    for y in y0..y1 {
        for x in x0..x1 {
            if px(buf, w, x, y)[0] < 200 {
                min_x = min_x.min(x);
                max_x = max_x.max(x);
            }
        }
    }
    (min_x <= max_x).then_some((min_x, max_x))
}

#[test]
fn multi_word_text_keeps_last_word_and_right_border_intact() {
    let mut tree = LayoutTree::new();
    let red_side = BorderSide {
        width: 1.0,
        color: Color::from_srgb_u8(220, 38, 38, 255),
        style: LineStyle::Solid,
    };
    let btn_border = Borders {
        top: red_side,
        right: red_side,
        bottom: red_side,
        left: red_side,
    };
    let text_style = TextStyle {
        font_size: 14.0,
        color: Color::BLACK,
        white_space: WhiteSpace::Nowrap,
        ..TextStyle::default()
    };
    let ids = [NodeId(2), NodeId(3), NodeId(4)];
    let labels = ["Task Manager", "6.8 GiB", "Efficiency mode"];
    for (&id, label) in ids.iter().zip(labels.iter()) {
        assert!(
            tree.insert_leaf(
                id,
                ComputedStyle {
                    flex_shrink: 0.0,
                    padding: EdgeSizes::xy(8.0, 4.0),
                    borders: btn_border,
                    background: Color::WHITE,
                    text: text_style.clone(),
                    ..ComputedStyle::default()
                },
                Some((*label).to_owned()),
            )
            .is_ok()
        );
    }
    assert!(
        tree.insert_container(
            NodeId(1),
            ComputedStyle {
                display: DisplayMode::Flex,
                flex_direction: FlexDirection::Row,
                gap: [8.0, 0.0],
                width: Some(500.0),
                height: Some(40.0),
                background: Color::WHITE,
                ..ComputedStyle::default()
            },
            &ids,
        )
        .is_ok()
    );
    assert!(tree.set_root(NodeId(1)).is_ok());
    let vp = Rect {
        x: 0.0,
        y: 0.0,
        width: 500.0,
        height: 40.0,
    };
    let Ok(snap) = tree.compute_layout(vp) else {
        unreachable!("layout failed");
    };
    let Ok(frame) = render_scene(500, 40, Color::WHITE, &snap.nodes, &snap.stacking) else {
        unreachable!("render failed");
    };

    for &id in &ids {
        let Some(node) = snap.nodes.iter().find(|n| n.id == id) else {
            unreachable!("missing node");
        };
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let (x0, x1, y0, y1) = (
            node.bounds.x as u32,
            (node.bounds.x + node.bounds.width).round() as u32,
            node.bounds.y as u32,
            (node.bounds.y + node.bounds.height).round() as u32,
        );
        let rb = px(&frame.rgba, 500, x1 - 1, u32::midpoint(y0, y1));
        assert!(rb[0] > 180 && rb[1] < 80, "right border damaged: {rb:?}");
        let mid_x = u32::midpoint(x0, x1);
        assert!(
            dark_pixel_x_range(&frame.rgba, 500, mid_x, x1 - 2, y0 + 1, y1 - 1).is_some(),
            "last word missing in button {id:?}"
        );
    }
}

#[test]
fn text_align_ellipsis_and_vertical_centering() {
    let mut font_ctx = parley::FontContext::new();
    let mut layout_ctx = parley::LayoutContext::<()>::new();
    let bounds = Rect {
        x: 0.0,
        y: 0.0,
        width: 180.0,
        height: 48.0,
    };
    let mut left_buf = vec![255_u8; 180 * 48 * 4];
    let mut right_buf = vec![255_u8; 180 * 48 * 4];
    let left_style = TextStyle {
        font_size: 14.0,
        color: Color::BLACK,
        white_space: WhiteSpace::Nowrap,
        text_align: TextAlign::Left,
        ..TextStyle::default()
    };
    let right_style = TextStyle {
        text_align: TextAlign::Right,
        ..left_style.clone()
    };
    let aa = TextAaMode::GrayscaleStemDarkened;
    render_styled_text(
        &mut left_buf,
        180,
        48,
        bounds,
        "Hi",
        &left_style,
        aa,
        None,
        &mut font_ctx,
        &mut layout_ctx,
    );
    render_styled_text(
        &mut right_buf,
        180,
        48,
        bounds,
        "Hi",
        &right_style,
        aa,
        None,
        &mut font_ctx,
        &mut layout_ctx,
    );
    let Some((lx0, _)) = dark_pixel_x_range(&left_buf, 180, 0, 180, 0, 48) else {
        unreachable!("left blank");
    };
    let Some((rx0, _)) = dark_pixel_x_range(&right_buf, 180, 0, 180, 0, 48) else {
        unreachable!("right blank");
    };
    assert!(rx0 > lx0 + 100);
    assert!(dark_pixel_x_range(&left_buf, 180, 0, 180, 0, 10).is_none());

    let mut ell_buf = vec![255_u8; 60 * 24 * 4];
    let ell_style = TextStyle {
        font_size: 14.0,
        color: Color::BLACK,
        white_space: WhiteSpace::Nowrap,
        text_overflow: TextOverflow::Ellipsis,
        ..TextStyle::default()
    };
    let ell_rect = Rect {
        x: 0.0,
        y: 0.0,
        width: 60.0,
        height: 24.0,
    };
    render_styled_text(
        &mut ell_buf,
        60,
        24,
        ell_rect,
        "Very long label that definitely overflows",
        &ell_style,
        aa,
        None,
        &mut font_ctx,
        &mut layout_ctx,
    );
    assert!(dark_pixel_x_range(&ell_buf, 60, 0, 60, 0, 24).is_some());
}

#[test]
fn cpu_paints_input_selection_and_caret_via_fill_rect() {
    let mut font_ctx = parley::FontContext::new();
    let mut layout_ctx = parley::LayoutContext::<()>::new();
    let content = Rect {
        x: 4.0,
        y: 4.0,
        width: 120.0,
        height: 24.0,
    };
    let style = TextStyle {
        font_size: 13.0,
        color: Color::BLACK,
        white_space: WhiteSpace::Nowrap,
        ..TextStyle::default()
    };
    let (Some(caret), sel_rects) = crate::layout::measure_input_caret_and_selection(
        &mut font_ctx,
        &mut layout_ctx,
        "search",
        &style,
        content,
        6,
        Some((0, 4)),
        1.0,
    ) else {
        unreachable!("missing caret");
    };
    let mut cmds = vec![DrawCommand::Clear(Color::WHITE)];
    for sr in sel_rects {
        cmds.push(DrawCommand::FillRect {
            rect: sr,
            radii: crate::ir::CornerRadii::ZERO,
            color: Color::from_srgb_u8(59, 130, 246, 128),
            clip: Some(content),
        });
    }
    cmds.push(DrawCommand::TextRun {
        bounds: content,
        text: "search".to_owned(),
        style,
        aa_mode: TextAaMode::GrayscaleStemDarkened,
        text_indent: 0.0,
        clip: Some(content),
    });
    cmds.push(DrawCommand::FillRect {
        rect: caret,
        radii: crate::ir::CornerRadii::ZERO,
        color: Color::from_srgb_u8(220, 38, 38, 255),
        clip: Some(content),
    });
    let Ok(frame) = rasterize_display_list(&DisplayList {
        width: 128,
        height: 32,
        commands: cmds,
    }) else {
        unreachable!("input paint failed");
    };
    assert!(px(&frame.rgba, 128, 10, 16)[2] > px(&frame.rgba, 128, 10, 16)[0]);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let cx = caret.x.round() as u32;
    assert!(px(&frame.rgba, 128, cx, 16)[0] > 180);
}
