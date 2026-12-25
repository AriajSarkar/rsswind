#![deny(unsafe_code)]
//! Shared headless PNG writer and UI-to-frame renderer for `rsswind` pilot examples.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use rsswind::css::{ElementState, MediaEnv, Stylesheet, resolve_node_style};
use rsswind::error::{Result, RsswindError};
use rsswind::ir::{Color, ComputedStyle, NodeId, Rect};
use rsswind::layout::LayoutTree;
use rsswind::paint::{RenderedFrame, render_scene};
use rsswind::ui::Node;

/// Parses `--headless-out <path>` from process arguments.
#[must_use]
pub fn parse_headless_out() -> Option<PathBuf> {
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--headless-out" {
            return args.next().map(PathBuf::from);
        }
    }
    None
}

/// Resolves CSS styles on `root`, computes layout, and rasterizes via `vello_cpu`.
///
/// # Errors
///
/// Returns [`RsswindError`] if layout computation or rasterization fails.
pub fn render_ui_frame(
    root: &Node,
    sheet: &Stylesheet,
    env: &MediaEnv,
    width: u32,
    height: u32,
    clear: Color,
) -> Result<RenderedFrame> {
    let mut tree = LayoutTree::new();
    let mut next_id = 1_u64;
    let root_id = insert_styled_node(root, sheet, None, &[], env, &mut tree, &mut next_id)?;
    tree.set_root(root_id)?;
    #[allow(clippy::cast_precision_loss)]
    let viewport = Rect {
        x: 0.0,
        y: 0.0,
        width: width as f32,
        height: height as f32,
    };
    let snapshot = tree.compute_layout(viewport)?;
    render_scene(width, height, clear, &snapshot.nodes, &snapshot.stacking)
}

fn insert_styled_node(
    node: &Node,
    sheet: &Stylesheet,
    parent_style: Option<&ComputedStyle>,
    ancestors: &[ElementState],
    env: &MediaEnv,
    tree: &mut LayoutTree,
    next_id: &mut u64,
) -> Result<NodeId> {
    let id = if node.node_id.0 != 0 {
        node.node_id
    } else {
        let assigned = NodeId(*next_id);
        *next_id = next_id.saturating_add(1);
        assigned
    };
    let elem = ElementState {
        tag: if node.text.is_some() {
            "span".to_owned()
        } else {
            "div".to_owned()
        },
        id: node.element_id.clone(),
        classes: node.classes.clone(),
        attrs: BTreeMap::new(),
        ancestors: ancestors.to_vec(),
        ..ElementState::default()
    };
    let mut resolved = resolve_node_style(sheet, &elem, parent_style, env);
    merge_inline_overrides(&mut resolved.style, &node.style);

    if node.children.is_empty() {
        tree.insert_leaf(id, resolved.style, node.text.clone())?;
        return Ok(id);
    }
    let mut child_ancestors = ancestors.to_vec();
    child_ancestors.push(elem);
    let mut child_ids = Vec::with_capacity(node.children.len());
    for child in &node.children {
        child_ids.push(insert_styled_node(
            child,
            sheet,
            Some(&resolved.style),
            &child_ancestors,
            env,
            tree,
            next_id,
        )?);
    }
    tree.insert_container(id, resolved.style, &child_ids)?;
    Ok(id)
}

fn merge_inline_overrides(dst: &mut ComputedStyle, src: &ComputedStyle) {
    let def = ComputedStyle::default();
    if src.width.is_some() {
        dst.width = src.width;
    }
    if src.height.is_some() {
        dst.height = src.height;
    }
    if src.background != def.background {
        dst.background = src.background;
    }
    if src.inset != def.inset {
        dst.inset = src.inset;
    }
    if src.position != def.position {
        dst.position = src.position;
    }
    if src.z_index.is_some() {
        dst.z_index = src.z_index;
    }
    if src.radii != def.radii {
        dst.radii = src.radii;
    }
    if src.display != def.display {
        dst.display = src.display;
    }
    if (src.flex_grow - def.flex_grow).abs() > f32::EPSILON {
        dst.flex_grow = src.flex_grow;
    }
}

/// Writes an RGBA8 frame as a valid uncompressed-DEFLATE PNG without extra dependencies.
///
/// # Errors
///
/// Returns [`RsswindError::Shell`] if dimensions overflow or file writing fails.
pub fn write_png_file(path: &Path, frame: &RenderedFrame) -> Result<()> {
    let png = encode_png_rgba8(frame.width, frame.height, &frame.rgba)?;
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|err| RsswindError::Shell {
            message: format!("failed to create output directory: {err}"),
        })?;
    }
    fs::write(path, png).map_err(|err| RsswindError::Shell {
        message: format!("failed to write PNG output: {err}"),
    })
}

fn encode_png_rgba8(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>> {
    let row_bytes = (width as usize).checked_mul(4).ok_or_else(|| RsswindError::Shell {
        message: "PNG row width overflow".to_owned(),
    })?;
    let expected = row_bytes.checked_mul(height as usize).ok_or_else(|| RsswindError::Shell {
        message: "PNG buffer size overflow".to_owned(),
    })?;
    if width == 0 || height == 0 || rgba.len() != expected {
        return Err(RsswindError::Shell {
            message: "invalid RGBA8 dimensions or byte length".to_owned(),
        });
    }

    let mut raw = Vec::with_capacity((row_bytes + 1) * (height as usize));
    for row in rgba.chunks_exact(row_bytes) {
        raw.push(0);
        raw.extend_from_slice(row);
    }
    let zlib = zlib_stored(&raw);

    let mut out = Vec::with_capacity(zlib.len() + 64);
    out.extend_from_slice(&[137, 80, 78, 71, 13, 10, 26, 10]);

    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    push_chunk(&mut out, *b"IHDR", &ihdr);
    push_chunk(&mut out, *b"IDAT", &zlib);
    push_chunk(&mut out, *b"IEND", &[]);
    Ok(out)
}

fn zlib_stored(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + (data.len() / 65_535 + 1) * 5 + 6);
    out.extend_from_slice(&[0x78, 0x01]);
    let mut offset = 0_usize;
    while offset < data.len() || data.is_empty() {
        let end = (offset + 65_535).min(data.len());
        let final_flag = u8::from(end == data.len());
        let len = u16::try_from(end - offset).unwrap_or(0);
        out.push(final_flag);
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&(!len).to_le_bytes());
        out.extend_from_slice(&data[offset..end]);
        offset = end;
        if data.is_empty() {
            break;
        }
    }
    out.extend_from_slice(&adler32(data).to_be_bytes());
    out
}

fn push_chunk(out: &mut Vec<u8>, tag: [u8; 4], data: &[u8]) {
    let len = u32::try_from(data.len()).unwrap_or(0);
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(&tag);
    out.extend_from_slice(data);
    let crc = crc32(tag, data);
    out.extend_from_slice(&crc.to_be_bytes());
}

fn crc32(tag: [u8; 4], data: &[u8]) -> u32 {
    let mut crc = 0xffff_ffff_u32;
    for &byte in tag.iter().chain(data.iter()) {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xedb8_8320 & mask);
        }
    }
    !crc
}

fn adler32(data: &[u8]) -> u32 {
    let mut s1 = 1_u32;
    let mut s2 = 0_u32;
    for &b in data {
        s1 = (s1 + u32::from(b)) % 65_521;
        s2 = (s2 + s1) % 65_521;
    }
    (s2 << 16) | s1
}
