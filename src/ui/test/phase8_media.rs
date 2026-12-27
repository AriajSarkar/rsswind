//! Phase 8A opt-in `media-svg` and `media-raster` runtime caching & rendering tests.

use crate::css::parse_stylesheet;
use crate::ir::{Color, NodeId};
use crate::paint::DrawCommand;
use crate::ui::{AppState, div, svg};

#[cfg(feature = "media-svg")]
#[test]
fn inline_svg_node_renders_with_fill_stroke_and_current_color_via_cache() {
    let css = ".ico { width: 24px; height: 24px; color: rgb(255, 0, 0); fill: rgb(255, 0, 0); }";
    let sheet = match parse_stylesheet(css) {
        Ok(s) => s,
        Err(err) => unreachable!("css failed: {err}"),
    };
    let markup = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><rect width="24" height="24" fill="currentColor"/></svg>"#;
    let root = div()
        .node_id(NodeId(1))
        .class("w-[40px] h-[40px]")
        .child(svg(markup).node_id(NodeId(2)).class("ico"));
    let mut app = AppState::new(root, sheet);
    let dl = match app.layout_and_build_display_list(40, 40, 1.0, Color::TRANSPARENT) {
        Ok(d) => d,
        Err(err) => unreachable!("dl failed: {err}"),
    };
    let img = dl.commands.iter().find_map(|c| match c {
        DrawCommand::Image {
            image,
            ..
        } => Some(image),
        _ => None,
    });
    assert!(img.is_some(), "expected rendered SVG DrawCommand::Image");
    if let Some(rgba) = img {
        assert_eq!((rgba.width, rgba.height), (24, 24));
        let center = ((12 * 24 + 12) * 4) as usize;
        assert!(
            rgba.rgba[center] > 200 && rgba.rgba[center + 1] < 20 && rgba.rgba[center + 3] > 200
        );
    }
}

#[cfg(feature = "media-raster")]
#[test]
fn background_image_data_uri_decodes_into_draw_command() {
    // Minimal valid 1x1 red PNG as a base64 data URI (works with `media-raster` alone).
    let uri = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8DwHwAFBQIAX8jx0gAAAABJRU5ErkJggg==";
    let css = format!(
        r#".bg {{ width: 32px; height: 32px; background-image: url("{uri}"); background-repeat: repeat; }}"#
    );
    let sheet = match parse_stylesheet(&css) {
        Ok(s) => s,
        Err(err) => unreachable!("css failed: {err}"),
    };
    let root = div().node_id(NodeId(1)).class("bg");
    let mut app = AppState::new(root, sheet);
    let dl = match app.layout_and_build_display_list(32, 32, 1.0, Color::TRANSPARENT) {
        Ok(d) => d,
        Err(err) => unreachable!("dl failed: {err}"),
    };
    let bg = dl.commands.iter().find_map(|c| match c {
        DrawCommand::BackgroundImage {
            image,
            ..
        } => Some(image),
        _ => None,
    });
    assert!(bg.is_some(), "expected BackgroundImage draw command for PNG data URI");
    if let Some(rgba) = bg {
        assert_eq!((rgba.width, rgba.height), (1, 1));
        assert!(rgba.rgba[0] > 200 && rgba.rgba[3] == 255);
    }
}
