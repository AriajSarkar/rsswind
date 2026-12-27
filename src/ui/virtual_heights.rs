//! Prefix-sum variable-height row table supporting `O(log N)` virtualization windows.

use std::ops::Range;

use super::virtual_rows::{ScrollAlign, clamp_scroll_y, compute_aligned_scroll, finite_pos};

/// Prefix-sum offset table supporting variable/dynamic row heights in `O(log N)` window lookup.
#[derive(Debug, Clone, PartialEq)]
pub struct VirtualHeights {
    prefix: Vec<f32>,
    overscan: usize,
}

impl VirtualHeights {
    /// Builds a prefix-sum table from per-row heights (negative/non-finite heights clamp to `0`).
    #[must_use]
    pub fn new(heights: &[f32]) -> Self {
        let mut prefix = Vec::with_capacity(heights.len() + 1);
        prefix.push(0.0);
        let mut acc = 0.0f32;
        for &h in heights {
            if h.is_finite() && h > 0.0 {
                acc += h;
            }
            prefix.push(acc);
        }
        Self {
            prefix,
            overscan: 2,
        }
    }

    #[must_use]
    pub const fn overscan(mut self, overscan: usize) -> Self {
        self.overscan = overscan;
        self
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.prefix.len().saturating_sub(1)
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    #[must_use]
    pub fn total_height(&self) -> f32 {
        self.prefix.last().copied().unwrap_or(0.0)
    }

    #[must_use]
    pub fn row_offset_y(&self, index: usize) -> f32 {
        let clamped = index.min(self.len());
        self.prefix.get(clamped).copied().unwrap_or(0.0)
    }

    #[must_use]
    pub fn row_height(&self, index: usize) -> f32 {
        if index >= self.len() {
            return 0.0;
        }
        (self.prefix[index + 1] - self.prefix[index]).max(0.0)
    }

    /// Computes `(visible_range, top_spacer, bottom_spacer)` via binary search in `O(log N)`.
    #[must_use]
    pub fn window_at(&self, scroll_offset: f32, viewport_height: f32) -> (Range<usize>, f32, f32) {
        let count = self.len();
        if count == 0 {
            return (0..0, 0.0, 0.0);
        }
        let total = self.total_height();
        let vh = finite_pos(viewport_height, 0.0);
        let max_scroll = (total - vh).max(0.0);
        let y0 = clamp_scroll_y(scroll_offset, max_scroll);
        let y1 = y0 + vh;
        let first = self.prefix[1..].partition_point(|&end| end <= y0);
        let last = self.prefix[..count].partition_point(|&start| start < y1);
        let start = first.saturating_sub(self.overscan);
        let end = last.saturating_add(self.overscan).min(count);
        let top = self.row_offset_y(start);
        let bottom = (total - self.row_offset_y(end)).max(0.0);
        (start.min(end)..end, top, bottom)
    }

    /// Computes a clamped vertical scroll offset that brings variable-height `index` into view.
    #[must_use]
    pub fn scroll_offset_for_index(
        &self,
        index: usize,
        current_scroll: f32,
        viewport_height: f32,
        align: ScrollAlign,
    ) -> f32 {
        let count = self.len();
        if count == 0 {
            return 0.0;
        }
        let vh = finite_pos(viewport_height, 0.0);
        let max_scroll = (self.total_height() - vh).max(0.0);
        let cur = clamp_scroll_y(current_scroll, max_scroll);
        let idx = index.min(count - 1);
        compute_aligned_scroll(
            self.row_offset_y(idx),
            self.row_height(idx),
            cur,
            vh,
            max_scroll,
            align,
        )
    }
}
