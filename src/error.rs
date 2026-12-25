//! Unified error types for `rsswind`.

use thiserror::Error;

/// Crate-wide result alias using [`RsswindError`].
pub type Result<T> = std::result::Result<T, RsswindError>;

/// Errors returned by `rsswind` parsing, layout, painting, GPU, shell, and watch APIs.
#[derive(Debug, Clone, PartialEq, Error)]
pub enum RsswindError {
    /// A stylesheet failed syntax validation.
    #[error("CSS parse error at line {line}, column {column}: {message}")]
    CssParse {
        /// Human-readable parser diagnostic.
        message: String,
        /// 1-based line number of the failing token.
        line: u32,
        /// 1-based column number of the failing token.
        column: u32,
    },

    /// A layout constraint or `taffy` tree operation failed.
    #[error("layout error: {message}")]
    Layout {
        /// Human-readable layout diagnostic.
        message: String,
    },

    /// Requested render target dimensions are zero or exceed `vello_cpu` bounds (`u16::MAX`).
    #[error("invalid canvas size: {width}x{height} (must be 1..={} per axis)", u16::MAX)]
    InvalidCanvasSize {
        /// Requested width in pixels.
        width: u32,
        /// Requested height in pixels.
        height: u32,
    },

    /// GPU initialization, shader/pipeline cache, or rendering failed.
    #[error("GPU error: {message}")]
    Gpu {
        /// Human-readable GPU diagnostic.
        message: String,
    },

    /// Windowing, input, accessibility, or clipboard operation failed.
    #[error("shell error: {message}")]
    Shell {
        /// Human-readable shell diagnostic.
        message: String,
    },

    /// Stylesheet watching or hot-reload operation failed.
    #[error("watch error: {message}")]
    Watch {
        /// Human-readable watcher diagnostic.
        message: String,
    },
}
