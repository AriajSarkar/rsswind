#![deny(unsafe_code)]
//! `criterion` benchmarks for `rsswind` cascade, flex/grid layout, incremental relayout,
//! and deterministic `vello_cpu` frame rendering.

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use rsswind::css::{ElementState, MediaEnv, parse_stylesheet, resolve_node_style};
use rsswind::ir::{Color, ComputedStyle, DisplayMode, FlexDirection, NodeId, Rect};
use rsswind::layout::LayoutTree;
use rsswind::paint::render_scene;

const TW_SAMPLE_CSS: &str = r#"
@layer theme, utilities;
@theme {
    --color-brand: oklch(0.62 0.21 255);
    --color-surface: oklch(0.20 0.02 260);
}
@layer utilities {
    .row {
        display: flex;
        flex-direction: row;
        padding: 4px 12px;
        gap: 8px;
        background-color: var(--color-surface);
        border: 1px solid oklch(0.32 0.02 260);
        border-radius: 6px;
        font-feature-settings: "tnum" 1;
        color: oklch(0.95 0.01 255);
    }
    .row:hover {
        background-color: color-mix(in oklch, var(--color-brand) 25%, var(--color-surface));
    }
}
"#;

fn build_1000_row_tree() -> (LayoutTree, NodeId) {
    let mut tree = LayoutTree::new();
    let mut row_ids = Vec::with_capacity(1_000);
    let row_style = ComputedStyle {
        display: DisplayMode::Flex,
        flex_direction: FlexDirection::Row,
        height: Some(24.0),
        width: Some(800.0),
        ..ComputedStyle::default()
    };
    for i in 0_u64..1_000 {
        let id = NodeId(i + 2);
        let _ = tree.insert_leaf(id, row_style.clone(), Some(format!("proc-{i:04}")));
        row_ids.push(id);
    }
    let root_id = NodeId(1);
    let root_style = ComputedStyle {
        display: DisplayMode::Flex,
        flex_direction: FlexDirection::Column,
        width: Some(800.0),
        height: Some(24_000.0),
        ..ComputedStyle::default()
    };
    let _ = tree.insert_container(root_id, root_style, &row_ids);
    let _ = tree.set_root(root_id);
    (tree, NodeId(502))
}

fn bench_cascade(c: &mut Criterion) {
    let Ok(sheet) = parse_stylesheet(TW_SAMPLE_CSS) else {
        return;
    };
    let env = MediaEnv::default();
    let elem = ElementState {
        tag: "div".to_owned(),
        classes: vec!["row".to_owned()],
        hover: true,
        ..ElementState::default()
    };
    c.bench_function("tw_v4_3_cascade", |b| {
        b.iter(|| black_box(resolve_node_style(&sheet, &elem, None, &env)));
    });
}

fn bench_full_layout(c: &mut Criterion) {
    let viewport = Rect {
        x: 0.0,
        y: 0.0,
        width: 800.0,
        height: 600.0,
    };
    c.bench_function("full_flex_layout_1000_rows", |b| {
        b.iter(|| {
            let (mut tree, _) = build_1000_row_tree();
            black_box(tree.compute_layout(viewport).ok())
        });
    });
}

fn bench_incremental_relayout(c: &mut Criterion) {
    let viewport = Rect {
        x: 0.0,
        y: 0.0,
        width: 800.0,
        height: 600.0,
    };
    let (mut tree, target) = build_1000_row_tree();
    let _ = tree.compute_layout(viewport);
    let mut toggle = false;
    c.bench_function("incremental_1_dirty_node_in_1000_rows", |b| {
        b.iter(|| {
            toggle = !toggle;
            let text = if toggle {
                "proc-0500-a".to_owned()
            } else {
                "proc-0500-b".to_owned()
            };
            let _ = tree.set_text(target, Some(text));
            black_box(tree.compute_layout(viewport).ok())
        });
    });
}

fn bench_vello_cpu_frame(c: &mut Criterion) {
    let mut tree = LayoutTree::new();
    let mut children = Vec::with_capacity(24);
    for i in 0_u64..24 {
        let id = NodeId(i + 2);
        #[allow(clippy::cast_precision_loss)]
        let style = ComputedStyle {
            width: Some(360.0),
            height: Some(20.0),
            background: Color::from_srgb_u8(40 + ((i * 7) % 120) as u8, 92, 168, 255),
            ..ComputedStyle::default()
        };
        let _ = tree.insert_leaf(id, style, Some(format!("Row {i:02} - 12.4%")));
        children.push(id);
    }
    let root = NodeId(1);
    let root_style = ComputedStyle {
        display: DisplayMode::Flex,
        flex_direction: FlexDirection::Column,
        width: Some(400.0),
        height: Some(520.0),
        ..ComputedStyle::default()
    };
    let _ = tree.insert_container(root, root_style, &children);
    let _ = tree.set_root(root);
    let viewport = Rect {
        x: 0.0,
        y: 0.0,
        width: 400.0,
        height: 520.0,
    };
    let Ok(snap) = tree.compute_layout(viewport) else {
        return;
    };
    let bg = Color::from_srgb_u8(15, 23, 42, 255);
    c.bench_function("vello_cpu_frame_400x520", |b| {
        b.iter(|| black_box(render_scene(400, 520, bg, &snap.nodes, &snap.stacking).ok()));
    });
}

fn build_n_row_tree(count: u64) -> (LayoutTree, NodeId) {
    let mut tree = LayoutTree::new();
    let mut row_ids = Vec::with_capacity(usize::try_from(count).unwrap_or(0));
    let row_style = ComputedStyle {
        display: DisplayMode::Flex,
        flex_direction: FlexDirection::Row,
        height: Some(24.0),
        width: Some(800.0),
        ..ComputedStyle::default()
    };
    for i in 0_u64..count {
        let id = NodeId(i + 2);
        let _ = tree.insert_leaf(id, row_style.clone(), Some(format!("proc-{i:05}")));
        row_ids.push(id);
    }
    let root_id = NodeId(1);
    #[allow(clippy::cast_precision_loss)]
    let root_style = ComputedStyle {
        display: DisplayMode::Flex,
        flex_direction: FlexDirection::Column,
        width: Some(800.0),
        height: Some((count as f32) * 24.0),
        ..ComputedStyle::default()
    };
    let _ = tree.insert_container(root_id, root_style, &row_ids);
    let _ = tree.set_root(root_id);
    (tree, NodeId(count / 2 + 2))
}

fn bench_10k_row_storms(c: &mut Criterion) {
    let viewport = Rect {
        x: 0.0,
        y: 0.0,
        width: 800.0,
        height: 600.0,
    };
    let (mut tree, target) = build_n_row_tree(10_000);
    let _ = tree.compute_layout(viewport);
    c.bench_function("clean_skip_10000_rows", |b| {
        b.iter(|| black_box(tree.compute_layout(viewport).ok()));
    });
    let mut toggle = false;
    c.bench_function("telemetry_tick_1_dirty_in_10000_rows", |b| {
        b.iter(|| {
            toggle = !toggle;
            let text = if toggle {
                "proc-05000-14%".to_owned()
            } else {
                "proc-05000-27%".to_owned()
            };
            let _ = tree.set_text(target, Some(text));
            black_box(tree.compute_layout(viewport).ok())
        });
    });
    let mut wide = false;
    c.bench_function("resize_storm_10000_rows", |b| {
        b.iter(|| {
            wide = !wide;
            let vp = Rect {
                x: 0.0,
                y: 0.0,
                width: if wide {
                    1280.0
                } else {
                    640.0
                },
                height: 600.0,
            };
            black_box(tree.compute_layout(vp).ok())
        });
    });
}

criterion_group!(
    benches,
    bench_cascade,
    bench_full_layout,
    bench_incremental_relayout,
    bench_10k_row_storms,
    bench_vello_cpu_frame
);
criterion_main!(benches);
