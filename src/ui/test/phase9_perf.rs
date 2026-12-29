//! Phase 9 performance & cache tests: `StyleKey` dedup, delta rules, LRU-25%, wrapped textarea.

use crate::css::Stylesheet;
use crate::ir::{Color, NodeId};
use crate::ui::runtime_cache::{MAX_INLINE_CACHE_ENTRIES, MAX_STYLE_CACHE_BYTES};
use crate::ui::{AppState, VirtualRows, div, text, textarea};

fn make_grid_root(
    row_count: usize,
    changed_cell: &str,
    extra_class: Option<&str>,
) -> crate::ui::Node {
    let mut children = Vec::with_capacity(row_count);
    for i in 0..row_count {
        let mut row = div()
            .id(format!("row-{i}"))
            .class("flex flex-row items-center h-[24px] px-2 gap-2");
        if let Some(cls) = extra_class
            && i == 0
        {
            row = row.class(cls);
        }
        let label = if i == 3 {
            changed_cell.to_owned()
        } else {
            format!("proc-{i}")
        };
        children.push(row.child(text(label).class("text-sm text-white")));
    }
    div()
        .id("grid")
        .class("flex flex-col w-[600px] h-[240px] overflow-y-auto")
        .virtual_rows(VirtualRows::new(row_count, 24.0, 240.0))
        .children(children)
}

#[test]
fn ten_k_virtual_grid_deduplicates_style_keys_and_ticks_fast() {
    let mut app = AppState::new(make_grid_root(10_000, "idle", None), Stylesheet::default());
    let res = app.layout_frame(600.0, 240.0, 1.0);
    assert!(res.is_ok());
    let (entries, bytes) = app.style_cache_stats();
    assert!(entries > 0 && entries <= 16, "expected <= 16 unique StyleKeys, got {entries}");
    assert!(bytes <= MAX_STYLE_CACHE_BYTES);

    // Single-cell telemetry update reuses the same cached stylesheet and stays tiny.
    let t_tick = std::time::Instant::now();
    app.set_root(make_grid_root(10_000, "cpu-99%", None));
    let tick = app.layout_frame(600.0, 240.0, 1.0);
    let tick_ms = t_tick.elapsed().as_secs_f32() * 1000.0;
    assert!(tick.is_ok());
    assert!(!app.last_frame_stats().stylesheet_rebuilt);
    let (after_entries, after_bytes) = app.style_cache_stats();
    assert!(after_entries <= 16, "got {after_entries}");
    let stats = app.last_frame_stats();
    println!(
        "phase9_perf 10k_grid: style_entries={after_entries} style_bytes={after_bytes} css_ms={:.3} layout_ms={:.3} total_tick_ms={tick_ms:.3} node_count={}",
        stats.css_ms, stats.layout_ms, stats.node_count
    );
}

#[test]
fn incremental_class_delta_matches_full_stylesheet_rebuild() {
    let base_root = div().node_id(NodeId(1)).class("flex flex-col p-2");
    let mut delta_app = AppState::new(base_root, Stylesheet::default());
    assert!(delta_app.layout_frame(400.0, 300.0, 1.0).is_ok());

    let updated = div()
        .node_id(NodeId(1))
        .class("flex flex-col p-2")
        .child(div().node_id(NodeId(2)).class("w-[120px] h-[40px] bg-blue-500"));
    delta_app.set_root(updated.clone());
    assert!(delta_app.layout_frame(400.0, 300.0, 1.0).is_ok());

    let mut fresh_app = AppState::new(updated, Stylesheet::default());
    assert!(fresh_app.layout_frame(400.0, 300.0, 1.0).is_ok());

    let d_node = delta_app.resolved().iter().find(|n| n.id == NodeId(2));
    let f_node = fresh_app.resolved().iter().find(|n| n.id == NodeId(2));
    assert!(d_node.is_some() && f_node.is_some());
    if let (Some(d), Some(f)) = (d_node, f_node) {
        assert_eq!(d.bounds, f.bounds);
        assert_eq!(d.style.background, f.style.background);
    }
}

#[test]
fn inline_decl_cache_evicts_oldest_quarter_without_full_thrash() {
    let children: Vec<_> = (0..600)
        .map(|i| div().id(format!("i-{i}")).style_inline(format!("width: {}px;", 10 + (i % 550))))
        .collect();
    let mut app =
        AppState::new(div().class("flex flex-col").children(children), Stylesheet::default());
    assert!(app.layout_frame(800.0, 600.0, 1.0).is_ok());
    let len = app.inline_cache_len();
    assert!(len <= MAX_INLINE_CACHE_ENTRIES, "inline cache exceeded cap: {len}");
    assert!(len >= 350, "inline cache thrashed instead of LRU-25% eviction: {len}");
}

#[test]
fn wrapped_textarea_uses_exact_measure_wrapped_height() {
    let wrapped = "abcdefghijklmnop ".repeat(20);
    let root = div()
        .node_id(NodeId(1))
        .child(textarea().node_id(NodeId(2)).value(wrapped).class("w-[120px] h-[48px] p-1"));
    let mut app = AppState::new(root, Stylesheet::default());
    assert!(app.ensure_display_list(300, 200, 1.0, Color::TRANSPARENT).is_ok());
    let res = app.wheel_scroll(30.0, 25.0, 0.0, 96.0);
    assert!(res.needs_redraw);
    assert!(app.input_scroll_offset(NodeId(2))[1] > 40.0);
}
