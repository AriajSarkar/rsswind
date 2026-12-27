//! Virtualized row windowing helper for dense lists and tables (10,000+ rows).

use std::ops::Range;

use super::node::Node;

/// Active virtualization window computed from scroll state and container viewport height.
#[derive(Debug, Clone, PartialEq)]
pub struct VirtualWindow {
    pub spec: VirtualRows,
    pub visible_range: Range<usize>,
    pub top_spacer: f32,
    pub bottom_spacer: f32,
    pub total_height: f32,
}

/// Windowing configuration for large virtualized tables or lists.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VirtualRows {
    pub total_count: usize,
    pub row_height: f32,
    pub overscan: usize,
    pub scroll_offset: f32,
    pub viewport_height: f32,
}

impl VirtualRows {
    /// Creates a new virtualization window description.
    #[must_use]
    pub const fn new(total_count: usize, row_height: f32, viewport_height: f32) -> Self {
        Self {
            total_count,
            row_height,
            overscan: 2,
            scroll_offset: 0.0,
            viewport_height,
        }
    }

    /// Sets the number of extra rows materialized above and below the viewport.
    #[must_use]
    pub const fn overscan(mut self, overscan: usize) -> Self {
        self.overscan = overscan;
        self
    }

    /// Sets the current vertical scroll offset in logical pixels.
    #[must_use]
    pub const fn scroll_offset(mut self, scroll_offset: f32) -> Self {
        self.scroll_offset = scroll_offset;
        self
    }

    /// Total logical content height across all rows.
    #[must_use]
    #[allow(clippy::cast_precision_loss)]
    pub fn total_height(self) -> f32 {
        (self.total_count as f32) * self.row_height.max(0.0)
    }

    /// Logical Y coordinate of the top edge of `index`.
    #[must_use]
    #[allow(clippy::cast_precision_loss)]
    pub fn row_offset_y(self, index: usize) -> f32 {
        (index as f32) * self.row_height.max(0.0)
    }

    /// Returns the half-open range of row indices visible in the viewport plus overscan.
    #[must_use]
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    pub fn visible_range(self) -> Range<usize> {
        if self.total_count == 0 || !self.row_height.is_finite() || self.row_height <= 0.0 {
            return 0..0;
        }
        let max_scroll = (self.total_height() - self.viewport_height.max(0.0)).max(0.0);
        let offset = clamp_scroll_y(self.scroll_offset, max_scroll);
        let first_visible = (offset / self.row_height).floor() as usize;
        let visible_rows = (self.viewport_height.max(0.0) / self.row_height).ceil() as usize;
        let start = first_visible.saturating_sub(self.overscan);
        let end = first_visible
            .saturating_add(visible_rows)
            .saturating_add(self.overscan)
            .min(self.total_count);
        start.min(end)..end
    }

    /// Computes the active [`VirtualWindow`] and spacer heights for a live scroll/viewport pair.
    #[must_use]
    pub fn window_at(self, scroll_offset: f32, viewport_height: f32) -> VirtualWindow {
        let mut active = self;
        active.scroll_offset = if scroll_offset.is_finite() {
            scroll_offset.max(0.0)
        } else {
            0.0
        };
        if viewport_height.is_finite() && viewport_height > 0.0 {
            active.viewport_height = viewport_height;
        }
        let visible_range = active.visible_range();
        let total_height = active.total_height();
        let top_spacer = active.row_offset_y(visible_range.start);
        let bottom_spacer = (total_height - active.row_offset_y(visible_range.end)).max(0.0);
        VirtualWindow {
            spec: active,
            visible_range,
            top_spacer,
            bottom_spacer,
            total_height,
        }
    }

    /// Computes a clamped vertical scroll offset that brings `index` into view per `align`.
    #[must_use]
    pub fn scroll_offset_for_index(
        self,
        index: usize,
        current_scroll: f32,
        viewport_height: f32,
        align: ScrollAlign,
    ) -> f32 {
        if self.total_count == 0 || !self.row_height.is_finite() || self.row_height <= 0.0 {
            return 0.0;
        }
        let vh = if viewport_height.is_finite() && viewport_height > 0.0 {
            viewport_height
        } else {
            self.viewport_height.max(0.0)
        };
        let max_scroll = (self.total_height() - vh).max(0.0);
        let cur = clamp_scroll_y(current_scroll, max_scroll);
        let idx = index.min(self.total_count - 1);
        let top = self.row_offset_y(idx);
        compute_aligned_scroll(top, self.row_height, cur, vh, max_scroll, align)
    }
}

pub use super::virtual_heights::VirtualHeights;

pub(super) fn clamp_scroll_y(offset: f32, max_scroll: f32) -> f32 {
    if offset.is_finite() {
        offset.clamp(0.0, max_scroll)
    } else {
        0.0
    }
}

pub(super) fn finite_pos(v: f32, fallback: f32) -> f32 {
    if v.is_finite() && v > 0.0 {
        v
    } else {
        fallback
    }
}

pub(super) fn compute_aligned_scroll(
    top: f32,
    height: f32,
    cur: f32,
    vh: f32,
    max_scroll: f32,
    align: ScrollAlign,
) -> f32 {
    let bot = top + height;
    let target = match align {
        ScrollAlign::Start => top,
        ScrollAlign::Center => top - (vh - height) * 0.5,
        ScrollAlign::End => bot - vh,
        ScrollAlign::Nearest => {
            if top < cur {
                top
            } else if bot > cur + vh {
                bot - vh
            } else {
                cur
            }
        }
    };
    target.clamp(0.0, max_scroll)
}

/// Alignment strategy for scrolling a virtualized row index into view.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ScrollAlign {
    Start,
    Center,
    End,
    #[default]
    Nearest,
}

/// Materializes only the visible row slice (plus overscan) for a virtualized table or list.
#[must_use]
pub fn virtual_slice<F>(spec: VirtualRows, mut render_row: F) -> Vec<Node>
where
    F: FnMut(usize, f32) -> Node,
{
    spec.visible_range()
        .map(|idx| render_row(idx, spec.row_offset_y(idx)))
        .collect()
}
