//! Cross-platform clipboard wrapper backed by `arboard` under the `shell` feature.

use crate::error::Result;

/// Reads UTF-8 text from the platform clipboard.
///
/// # Errors
///
/// Returns [`crate::RsswindError::Shell`] when no clipboard backend is available,
/// contents are empty/non-text, or the `shell` feature is disabled.
pub fn read_clipboard_text() -> Result<String> {
    #[cfg(feature = "shell")]
    {
        let mut clipboard =
            arboard::Clipboard::new().map_err(|err| crate::RsswindError::Shell {
                message: format!("clipboard unavailable: {err}"),
            })?;
        clipboard.get_text().map_err(|err| crate::RsswindError::Shell {
            message: format!("clipboard read failed: {err}"),
        })
    }
    #[cfg(not(feature = "shell"))]
    {
        Err(crate::RsswindError::Shell {
            message: "clipboard requires the `shell` feature".to_owned(),
        })
    }
}

/// Writes UTF-8 text to the platform clipboard.
///
/// # Errors
///
/// Returns [`crate::RsswindError::Shell`] when no clipboard backend is available,
/// writing fails, or the `shell` feature is disabled.
pub fn write_clipboard_text(text: &str) -> Result<()> {
    #[cfg(feature = "shell")]
    {
        let mut clipboard =
            arboard::Clipboard::new().map_err(|err| crate::RsswindError::Shell {
                message: format!("clipboard unavailable: {err}"),
            })?;
        clipboard.set_text(text).map_err(|err| crate::RsswindError::Shell {
            message: format!("clipboard write failed: {err}"),
        })
    }
    #[cfg(not(feature = "shell"))]
    {
        let _ = text;
        Err(crate::RsswindError::Shell {
            message: "clipboard requires the `shell` feature".to_owned(),
        })
    }
}
