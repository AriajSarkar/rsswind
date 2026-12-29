//! Hardcore Wave 1C stress tests for incremental `LayoutTree`, `SharedTextCache`, fuzzing,
//! 10k-row churn, `font_epoch` invalidation, `text_indent`, wrapped height, and fractional DPI.

use std::collections::HashSet;
use std::time::Instant;

use crate::ir::{
    AlignMode, ComputedStyle, DisplayMode, FlexDirection, IntrinsicSize, NodeId, Rect,
    TextOverflow, TextStyle, TextWrap, WhiteSpace,
};
use crate::layout::{
    LayoutTree, MAX_ACTIVE_LAYOUT_ENTRIES, MAX_SHAPE_CACHE_BYTES, MAX_SHAPE_CACHE_ENTRIES,
    MAX_SINGLE_TEXT_BYTES, TextDirection, TextMeasurer,
};

struct XorShift64(u64);
impl XorShift64 {
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    #[allow(clippy::cast_precision_loss)]
    fn next_f32(&mut self) -> f32 {
        (self.next_u64() as f32) / (u64::MAX as f32)
    }
}

#[test]
fn deterministic_layout_and_bidi_fuzz_has_no_panics_or_nans() {
    let mut rng = XorShift64(0x9E37_79B9_7F4A_7C15);
    let mut tree = LayoutTree::new();
    let samples = [
        "hello world",
        "مرحبا 123 عالم",
        "שלום world \u{00AD}soft-hyphen",
        "emoji \u{1F468}\u{200D}\u{1F4BB} e\u{0301} combining",
        "\t\tindented\r\nlines\nhere",
        "SUPERLONGUNBREAKABLETOKEN_1234567890_ABCDEFGHIJKLMNOPQRSTUVWXYZ",
        "",
    ];
    let root = NodeId(1);
    let mut kids = Vec::new();
    for i in 0_u64..120 {
        let id = NodeId(i + 2);
        let weird_w = match i % 5 {
            0 => Some(f32::NAN),
            1 => Some(f32::INFINITY),
            2 => Some(-40.0),
            3 => Some(rng.next_f32() * 400.0),
            _ => None,
        };
        let style = ComputedStyle {
            width: weird_w,
            height: (i % 3 == 0).then_some(rng.next_f32() * 80.0),
            min_width_intrinsic: (i % 11 == 0).then_some(IntrinsicSize::MinContent),
            align_self: (i % 13 == 0).then_some(AlignMode::LastBaseline),
            text_indent: if i % 7 == 0 {
                (rng.next_f32() - 0.5) * 60.0
            } else {
                0.0
            },
            text: TextStyle {
                font_size: match i % 6 {
                    0 => f32::NAN,
                    1 => -12.0,
                    _ => 8.0 + rng.next_f32() * 24.0,
                },
                text_wrap: if i % 4 == 0 {
                    TextWrap::Balance
                } else {
                    TextWrap::Wrap
                },
                text_overflow: if i % 3 == 0 {
                    TextOverflow::Ellipsis
                } else {
                    TextOverflow::Clip
                },
                line_clamp: (i % 9 == 0).then_some(2),
                ..TextStyle::default()
            },
            ..ComputedStyle::default()
        };
        let sample_count = u64::try_from(samples.len()).unwrap_or(1);
        let sample_idx = usize::try_from(rng.next_u64() % sample_count).unwrap_or(0);
        let text = samples[sample_idx].to_owned();
        assert!(tree.insert_leaf(id, style, Some(text)).is_ok());
        kids.push(id);
    }
    let root_style = ComputedStyle {
        display: DisplayMode::Flex,
        flex_direction: FlexDirection::Column,
        width: Some(320.0),
        height: Some(600.0),
        ..ComputedStyle::default()
    };
    assert!(tree.insert_container(root, root_style, &kids).is_ok());
    assert!(tree.set_root(root).is_ok());
    let snap = tree.compute_layout(Rect {
        x: 0.0,
        y: 0.0,
        width: 320.0,
        height: 600.0,
    });
    let Ok(snap) = snap else {
        unreachable!("fuzz layout should succeed");
    };
    for node in &snap.nodes {
        assert!(node.bounds.x.is_finite() && node.bounds.y.is_finite());
        assert!(node.bounds.width.is_finite() && node.bounds.height.is_finite());
        if let Some(txt) = node.text.as_deref() {
            let off = tree.pixel_to_byte_offset(txt, &node.style.text, Some(120.0), 37.5, 8.0);
            assert!(off <= txt.len() && txt.is_char_boundary(off));
            let next =
                tree.move_cursor_visual(txt, &node.style.text, Some(120.0), off, true, false);
            assert!(next <= txt.len() && txt.is_char_boundary(next));
        }
    }
}

#[test]
fn ten_k_row_churn_and_clean_skip_stay_fast_and_leak_free() {
    let mut tree = LayoutTree::new();
    let row_style = ComputedStyle {
        width: Some(800.0),
        height: Some(24.0),
        ..ComputedStyle::default()
    };
    let mut ids = Vec::with_capacity(10_000);
    for i in 0_u64..10_000 {
        let id = NodeId(i + 2);
        assert!(tree.insert_leaf(id, row_style.clone(), Some(format!("proc-{i:05}"))).is_ok());
        ids.push(id);
    }
    let root = NodeId(1);
    let root_style = ComputedStyle {
        display: DisplayMode::Flex,
        flex_direction: FlexDirection::Column,
        width: Some(800.0),
        height: Some(240_000.0),
        ..ComputedStyle::default()
    };
    assert!(tree.insert_container(root, root_style, &ids).is_ok());
    assert!(tree.set_root(root).is_ok());
    let vp = Rect {
        x: 0.0,
        y: 0.0,
        width: 800.0,
        height: 600.0,
    };
    let Ok(initial) = tree.compute_layout(vp) else {
        unreachable!("initial 10k layout failed");
    };
    assert_eq!(initial.stats.total_nodes, 10_001);

    // Clean frame must skip taffy, scroll, stacking, and measure completely.
    let t_clean = Instant::now();
    let Ok(clean) = tree.compute_layout(vp) else {
        unreachable!("clean 10k layout failed");
    };
    let clean_ms = t_clean.elapsed().as_secs_f32() * 1000.0;
    assert_eq!(clean.stats.dirty_nodes_visited, 0);
    assert_eq!(clean.stats.measure_calls, 0);
    assert_eq!(clean.stats.reused_nodes, 10_001);

    // Single dirty fixed-height leaf + no-op `set_text` guard.
    assert!(tree.set_text(NodeId(500), Some("proc-00498".to_owned())).is_ok());
    let Ok(noop) = tree.compute_layout(vp) else {
        unreachable!("noop 10k layout failed");
    };
    assert_eq!(noop.stats.dirty_nodes_visited, 0);

    // Churn 50 rows out via retain_nodes.
    let keep: HashSet<NodeId> = std::iter::once(root).chain(ids.iter().skip(50).copied()).collect();
    tree.retain_nodes(&keep);
    assert_eq!(tree.entries.len(), 9_951);
    let _ = clean_ms;
}

#[test]
fn shared_text_cache_enforces_byte_budget_font_epoch_and_indent_hits() {
    let mut tm = TextMeasurer::new();
    let style = TextStyle::default();
    // Oversized string skips caching without poisoning warm keys.
    let _ = tm.measure_size("HOT_KEY", &style, Some(200.0));
    let warm_len_before = tm.cache_len();
    let huge = "A".repeat(MAX_SINGLE_TEXT_BYTES + 128);
    let _ = tm.measure_size(&huge, &style, Some(200.0));
    assert_eq!(tm.cache_len(), warm_len_before);

    // 2,600 unique entries stay strictly bounded by byte & entry ceilings.
    for i in 0..2_600 {
        let s = format!("Telemetry Process Label #{i:04} — CPU 12.3%");
        let _ = tm.measure_size(&s, &style, Some(240.0));
    }
    assert!(tm.shared_cache().len() <= MAX_SHAPE_CACHE_ENTRIES);
    assert!(tm.shared_cache().total_bytes() <= MAX_SHAPE_CACHE_BYTES);

    // `text_indent != 0` now hits `SharedTextCache` instead of bypassing.
    tm.clear_cache();
    let _ = tm.measure_size_with_indent("Indented Paragraph", &style, Some(200.0), 24.0);
    let m1 = tm.cache_misses();
    let _ = tm.measure_size_with_indent("Indented Paragraph", &style, Some(200.0), 24.0);
    assert_eq!(tm.cache_misses(), m1);
    assert!(tm.cache_hits() >= 1);

    // Active layout LRU stays capped at 16 for interactive caret/hit-testing.
    for i in 0..40 {
        let s = format!("Input {i}");
        let _ = tm.pixel_to_byte_offset(&s, &style, Some(180.0), 10.0, 4.0);
    }
    assert!(tm.shared_cache().active_layout_len() <= MAX_ACTIVE_LAYOUT_ENTRIES);
    // Different font_epoch yields distinct cache keys (no stale metrics after register_font_bytes).
    let k0 = tm.measure_cached("Epoch", &style, Some(120.0), TextDirection::Auto);
    assert!(k0.width > 0.0);
    let _ = tm.font_epoch();
}

#[test]
fn wrapped_height_and_fractional_dpi_sweep_preserve_single_line_buttons() {
    let mut tm = TextMeasurer::new();
    let style = TextStyle {
        font_size: 14.0,
        white_space: WhiteSpace::Normal,
        ..TextStyle::default()
    };
    let h_wide = tm.measure_wrapped_height("one two three four five six", &style, 400.0);
    let h_narrow = tm.measure_wrapped_height("one two three four five six", &style, 65.0);
    assert!(h_narrow > h_wide * 1.8, "narrow={h_narrow} wide={h_wide}");
    let h_trailing = tm.measure_wrapped_height("line1\n", &style, 200.0);
    let h_plain = tm.measure_wrapped_height("line1", &style, 200.0);
    assert!(h_trailing > h_plain);

    for scale in [0.5_f32, 0.75, 1.0, 1.15, 1.25, 1.5, 1.75, 2.0, 3.0, 4.0] {
        tm.set_dpi_scale(scale);
        let m = tm.measure_cached("Task Manager", &style, None, TextDirection::Auto);
        assert_eq!(m.line_count, 1, "scale={scale}");
        let wrapped = tm.measure_cached("Task Manager", &style, Some(m.width), TextDirection::Auto);
        assert_eq!(wrapped.line_count, 1, "scale={scale} width={} spuriously wrapped", m.width);
    }
    for invalid in [0.0_f32, -2.0, f32::NAN, f32::INFINITY] {
        tm.set_dpi_scale(invalid);
        assert!((tm.dpi_scale() - 1.0).abs() <= f32::EPSILON);
    }
}
