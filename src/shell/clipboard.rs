//! Cross-platform clipboard wrapper backed by `arboard` under the `shell` feature.

use crate::error::Result;
use crate::ir::RgbaImage;

/// Persistent platform clipboard handle.
///
/// Keeping one `ClipboardHandle` alive inside the shell host avoids repeated Wayland/X11
/// reconnects and preserves selection ownership on Linux when no clipboard manager runs.
#[derive(Default)]
pub struct ClipboardHandle {
    #[cfg(feature = "shell")]
    inner: Option<arboard::Clipboard>,
}

impl std::fmt::Debug for ClipboardHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        #[cfg(feature = "shell")]
        let initialized = self.inner.is_some();
        #[cfg(not(feature = "shell"))]
        let initialized = false;
        f.debug_struct("ClipboardHandle").field("initialized", &initialized).finish()
    }
}

impl ClipboardHandle {
    /// Creates a lazily initialized clipboard handle.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            #[cfg(feature = "shell")]
            inner: None,
        }
    }

    #[cfg(feature = "shell")]
    fn ensure(&mut self) -> Result<&mut arboard::Clipboard> {
        if self.inner.is_none() {
            let cb = arboard::Clipboard::new().map_err(|err| crate::RsswindError::Shell {
                message: format!("clipboard unavailable: {err}"),
            })?;
            self.inner = Some(cb);
        }
        self.inner.as_mut().ok_or_else(|| crate::RsswindError::Shell {
            message: "clipboard initialization failed".to_owned(),
        })
    }

    /// Reads UTF-8 text from the platform clipboard.
    ///
    /// # Errors
    ///
    /// Returns [`crate::RsswindError::Shell`] if the clipboard is unavailable or non-text.
    pub fn read_text(&mut self) -> Result<String> {
        #[cfg(feature = "shell")]
        {
            self.ensure()?.get_text().map_err(|err| crate::RsswindError::Shell {
                message: format!("clipboard read failed: {err}"),
            })
        }
        #[cfg(not(feature = "shell"))]
        {
            Err(shell_feature_error())
        }
    }

    /// Writes UTF-8 text to the platform clipboard.
    ///
    /// # Errors
    ///
    /// Returns [`crate::RsswindError::Shell`] if writing fails or `shell` is disabled.
    pub fn write_text(&mut self, text: &str) -> Result<()> {
        #[cfg(feature = "shell")]
        {
            self.ensure()?.set_text(text).map_err(|err| crate::RsswindError::Shell {
                message: format!("clipboard write failed: {err}"),
            })
        }
        #[cfg(not(feature = "shell"))]
        {
            let _ = text;
            Err(shell_feature_error())
        }
    }

    /// Writes rich HTML with optional plain-text fallback to the platform clipboard.
    ///
    /// # Errors
    ///
    /// Returns [`crate::RsswindError::Shell`] if writing fails or `shell` is disabled.
    pub fn write_html(&mut self, html: &str, alt_text: Option<&str>) -> Result<()> {
        #[cfg(feature = "shell")]
        {
            self.ensure()?
                .set_html(html, alt_text)
                .map_err(|err| crate::RsswindError::Shell {
                    message: format!("clipboard HTML write failed: {err}"),
                })
        }
        #[cfg(not(feature = "shell"))]
        {
            let _ = (html, alt_text);
            Err(shell_feature_error())
        }
    }

    /// Reads an RGBA8 image from the platform clipboard.
    ///
    /// # Errors
    ///
    /// Returns [`crate::RsswindError::Shell`] if unavailable, non-image, or oversized.
    pub fn read_image_rgba(&mut self) -> Result<RgbaImage> {
        #[cfg(feature = "shell")]
        {
            let img = self.ensure()?.get_image().map_err(|err| crate::RsswindError::Shell {
                message: format!("clipboard image read failed: {err}"),
            })?;
            let width = u32::try_from(img.width).map_err(|_| crate::RsswindError::Shell {
                message: "clipboard image width overflows u32".to_owned(),
            })?;
            let height = u32::try_from(img.height).map_err(|_| crate::RsswindError::Shell {
                message: "clipboard image height overflows u32".to_owned(),
            })?;
            Ok(RgbaImage {
                width,
                height,
                rgba: img.bytes.into_owned(),
            })
        }
        #[cfg(not(feature = "shell"))]
        {
            Err(shell_feature_error())
        }
    }

    /// Writes an RGBA8 image to the platform clipboard.
    ///
    /// # Errors
    ///
    /// Returns [`crate::RsswindError::Shell`] if writing fails or `shell` is disabled.
    pub fn write_image_rgba(&mut self, image: &RgbaImage) -> Result<()> {
        #[cfg(feature = "shell")]
        {
            let data = arboard::ImageData {
                width: image.width as usize,
                height: image.height as usize,
                bytes: std::borrow::Cow::Borrowed(&image.rgba),
            };
            self.ensure()?.set_image(data).map_err(|err| crate::RsswindError::Shell {
                message: format!("clipboard image write failed: {err}"),
            })
        }
        #[cfg(not(feature = "shell"))]
        {
            let _ = image;
            Err(shell_feature_error())
        }
    }
}

#[cfg(not(feature = "shell"))]
fn shell_feature_error() -> crate::RsswindError {
    crate::RsswindError::Shell {
        message: "clipboard requires the `shell` feature".to_owned(),
    }
}

/// Reads UTF-8 text from the platform clipboard using a one-shot handle.
///
/// # Errors
///
/// Returns [`crate::RsswindError::Shell`] when no clipboard backend is available,
/// contents are empty/non-text, or the `shell` feature is disabled.
pub fn read_clipboard_text() -> Result<String> {
    ClipboardHandle::new().read_text()
}

/// Writes UTF-8 text to the platform clipboard using a one-shot handle.
///
/// # Errors
///
/// Returns [`crate::RsswindError::Shell`] when no clipboard backend is available,
/// writing fails, or the `shell` feature is disabled.
pub fn write_clipboard_text(text: &str) -> Result<()> {
    ClipboardHandle::new().write_text(text)
}

/// Writes rich HTML with optional plain-text fallback using a one-shot handle.
///
/// # Errors
///
/// Returns [`crate::RsswindError::Shell`] when no clipboard backend is available,
/// writing fails, or the `shell` feature is disabled.
pub fn write_clipboard_html(html: &str, alt_text: Option<&str>) -> Result<()> {
    ClipboardHandle::new().write_html(html, alt_text)
}

/// Reads an RGBA8 image from the platform clipboard using a one-shot handle.
///
/// # Errors
///
/// Returns [`crate::RsswindError::Shell`] when unavailable, non-image, or disabled.
pub fn read_clipboard_image_rgba() -> Result<RgbaImage> {
    ClipboardHandle::new().read_image_rgba()
}

/// Writes an RGBA8 image to the platform clipboard using a one-shot handle.
///
/// # Errors
///
/// Returns [`crate::RsswindError::Shell`] when unavailable, invalid, or disabled.
pub fn write_clipboard_image_rgba(image: &RgbaImage) -> Result<()> {
    ClipboardHandle::new().write_image_rgba(image)
}
