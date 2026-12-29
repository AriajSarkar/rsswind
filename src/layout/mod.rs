//! Layout engine (`taffy 0.17` + `parley 0.14`) with text shaping, scrolling, and stacking.

mod intrinsic_limits;
mod last_baseline;
pub mod scroll;
mod scroll_math;
mod scrollbar;
pub mod shared_text_cache;
mod shared_text_key;
pub mod stacking;
mod style_convert;
mod style_grid;
mod subgrid;
pub mod text;
mod text_builder;
mod text_caret;
mod text_clamp;
mod text_layout;
mod text_metrics;
mod text_wrap;
pub mod tree;
mod tree_compute;
mod tree_edges;
mod tree_ops;
mod tree_reconcile;
mod tree_types;

#[cfg(test)]
#[path = "test/core.rs"]
mod tests;
#[cfg(test)]
#[path = "test/features.rs"]
mod tests_features;
#[cfg(test)]
#[path = "test/fixes.rs"]
mod tests_fixes;
#[cfg(test)]
#[path = "test/phase2.rs"]
mod tests_phase2;
#[cfg(test)]
#[path = "test/phase2_text.rs"]
mod tests_phase2_text;
#[cfg(test)]
#[path = "test/phase5.rs"]
mod tests_phase5;
#[cfg(test)]
#[path = "test/phase6.rs"]
mod tests_phase6;
#[cfg(test)]
#[path = "test/phase7.rs"]
mod tests_phase7;
#[cfg(test)]
#[path = "test/phase8.rs"]
mod tests_phase8;
#[cfg(test)]
#[path = "test/phase9_hardcore.rs"]
mod tests_phase9_hardcore;
#[cfg(test)]
#[path = "test/round3.rs"]
mod tests_round3;

use taffy::compute_leaf_layout;
use taffy::prelude::*;

pub use self::scroll::{
    SCROLLBAR_WIDTH_AUTO, SCROLLBAR_WIDTH_THIN, ScrollbarGeometry,
    apply_scroll_clip_and_positioning, clamp_scroll_offset, compute_scrollbar_geometry,
    compute_sticky_offset, intersect_rects, reserved_scrollbar_thickness, resolve_fixed_bounds,
    scrollbar_thickness,
};
pub use self::stacking::{build_stacking_order, creates_stacking_context};
pub use self::style_convert::{
    LogicalEdges, resolve_logical_edges, sanitize_zoom, scale_text_style, to_taffy_style,
};
pub use self::text::{
    CachedGlyph, CachedGlyphRun, CachedLineSpan, CachedShapedLayout, MAX_ACTIVE_LAYOUT_ENTRIES,
    MAX_SHAPE_CACHE_BYTES, MAX_SHAPE_CACHE_ENTRIES, MAX_SINGLE_TEXT_BYTES,
    MAX_TEXT_MEASURE_ENTRIES, PAINT_WRAP_EPSILON, ShapeKey, SharedTextCache, TextDirection,
    TextMeasurer, TextMetrics, apply_hyphens, apply_text_transform, compute_half_leading,
    expand_tabs, format_list_marker, measure_input_caret_and_selection, pixel_to_byte_offset,
    resolve_text_layout, resolve_text_layout_with_indent, sanitize_dpi_scale,
};
pub use self::text_wrap::{compute_text_box_trim, move_cursor_visual};
pub use self::tree::{ContainerQuerySize, LayoutSnapshot, LayoutTree, RelayoutStats};
use crate::error::{Result, RsswindError};
use crate::ir::TextStyle;

/// Axis-aligned rectangle computed in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LayoutRect {
    /// Left coordinate relative to the layout root.
    pub x: f32,
    /// Top coordinate relative to the layout root.
    pub y: f32,
    /// Computed width in logical pixels.
    pub width: f32,
    /// Computed height in logical pixels.
    pub height: f32,
}

/// Output geometry for a flex container holding a single measured text child.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BoxLayout {
    /// Container bounding box.
    pub container: LayoutRect,
    /// Measured text node bounding box in root coordinates.
    pub text: LayoutRect,
}

/// Fluent specification for laying out a flex box with a `parley`-measured text node.
#[derive(Debug, Clone, PartialEq)]
pub struct FlexTextBox {
    text: String,
    container_width: f32,
    container_height: f32,
    padding: f32,
    gap: f32,
    font_size: f32,
}

impl FlexTextBox {
    /// Creates a new flex text layout specification with sensible defaults.
    #[must_use]
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            container_width: 240.0,
            container_height: 80.0,
            padding: 12.0,
            gap: 8.0,
            font_size: 16.0,
        }
    }

    /// Sets the fixed outer container dimensions in logical pixels.
    #[must_use]
    pub fn container_size(mut self, width: f32, height: f32) -> Self {
        self.container_width = width;
        self.container_height = height;
        self
    }

    /// Sets uniform inner padding in logical pixels.
    #[must_use]
    pub fn padding(mut self, padding: f32) -> Self {
        self.padding = padding;
        self
    }

    /// Sets the flex item gap in logical pixels.
    #[must_use]
    pub fn gap(mut self, gap: f32) -> Self {
        self.gap = gap;
        self
    }

    /// Sets the text font size in logical pixels.
    #[must_use]
    pub fn font_size(mut self, font_size: f32) -> Self {
        self.font_size = font_size;
        self
    }

    /// Runs `taffy` flex layout with a `parley` text measurement callback.
    ///
    /// # Errors
    ///
    /// Returns [`RsswindError::Layout`] if any dimension is negative/non-finite or if
    /// `taffy` reports a tree error.
    pub fn compute(&self) -> Result<BoxLayout> {
        validate_positive("container_width", self.container_width)?;
        validate_positive("container_height", self.container_height)?;
        validate_non_negative("padding", self.padding)?;
        validate_non_negative("gap", self.gap)?;
        validate_positive("font_size", self.font_size)?;

        let mut tree: TaffyTree<()> = TaffyTree::new();
        let text_node = tree.new_leaf(Style::default()).map_err(|err| map_taffy_error(&err))?;
        let container_style = Style {
            display: Display::Flex,
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::CENTER,
            size: Size {
                width: length(self.container_width),
                height: length(self.container_height),
            },
            padding: Rect {
                left: length(self.padding),
                right: length(self.padding),
                top: length(self.padding),
                bottom: length(self.padding),
            },
            gap: Size {
                width: length(self.gap),
                height: length(self.gap),
            },
            ..Style::default()
        };
        let root = tree
            .new_with_children(container_style, &[text_node])
            .map_err(|err| map_taffy_error(&err))?;

        let mut measurer = TextMeasurer::new();
        let text_style = TextStyle {
            font_size: self.font_size,
            ..TextStyle::default()
        };
        let text = self.text.as_str();

        tree.compute_layout_with_measure(
            root,
            Size {
                width: AvailableSpace::Definite(self.container_width),
                height: AvailableSpace::Definite(self.container_height),
            },
            |inputs, node, _context, style| {
                compute_leaf_layout(
                    inputs,
                    style,
                    |_, _| 0.0,
                    |known_dimensions, available_space| {
                        if node != text_node {
                            return Size::ZERO;
                        }
                        let max_advance = known_dimensions.width.or(match available_space.width {
                            AvailableSpace::Definite(w) => Some(w),
                            AvailableSpace::MinContent => Some(0.0),
                            AvailableSpace::MaxContent => None,
                        });
                        let (w, h) = measurer.measure_size(text, &text_style, max_advance);
                        Size {
                            width: known_dimensions.width.unwrap_or(w),
                            height: known_dimensions.height.unwrap_or(h),
                        }
                    },
                )
            },
        )
        .map_err(|err| map_taffy_error(&err))?;

        let root_layout = tree.layout(root).map_err(|err| map_taffy_error(&err))?;
        let text_layout = tree.layout(text_node).map_err(|err| map_taffy_error(&err))?;

        Ok(BoxLayout {
            container: LayoutRect {
                x: root_layout.location.x,
                y: root_layout.location.y,
                width: root_layout.size.width,
                height: root_layout.size.height,
            },
            text: LayoutRect {
                x: root_layout.location.x + text_layout.location.x,
                y: root_layout.location.y + text_layout.location.y,
                width: text_layout.size.width,
                height: text_layout.size.height,
            },
        })
    }
}

fn validate_positive(name: &str, value: f32) -> Result<()> {
    if !value.is_finite() || value <= 0.0 {
        return Err(RsswindError::Layout {
            message: format!("{name} must be finite and > 0.0 (got {value})"),
        });
    }
    Ok(())
}

fn validate_non_negative(name: &str, value: f32) -> Result<()> {
    if !value.is_finite() || value < 0.0 {
        return Err(RsswindError::Layout {
            message: format!("{name} must be finite and >= 0.0 (got {value})"),
        });
    }
    Ok(())
}

fn map_taffy_error(err: &taffy::TaffyError) -> RsswindError {
    RsswindError::Layout {
        message: err.to_string(),
    }
}
