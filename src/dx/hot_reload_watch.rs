//! Filesystem stylesheet watcher supporting recursive `@import` dependency directories.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use notify::{RecommendedWatcher, RecursiveMode, Watcher};

use super::hot_reload::{CssReloader, StylesheetDiff, watch_parent};
use crate::error::Result;
use crate::ui::AppState;

/// Filesystem stylesheet watcher backed by `notify 9.0.1` under the `shell` feature.
///
/// Watches the root `.css` file's parent directory plus every resolved `@import` dependency's
/// parent directory non-recursively so atomic editor saves continue emitting notifications.
pub struct StylesheetWatcher {
    target: PathBuf,
    reloader: CssReloader,
    watcher: RecommendedWatcher,
    watched_dirs: HashSet<PathBuf>,
    watched_files: Vec<PathBuf>,
    rx: Receiver<notify::Result<notify::Event>>,
}

impl StylesheetWatcher {
    /// Starts watching `path` (and all recursive local `@import`s) with `debounce`.
    ///
    /// # Errors
    ///
    /// Returns [`crate::RsswindError::Watch`] if the file cannot be read or watched, or
    /// [`crate::RsswindError::CssParse`] if its initial contents fail parsing.
    pub fn watch(path: impl Into<PathBuf>, debounce: Duration) -> Result<Self> {
        let target = path.into();
        let reloader = CssReloader::from_file(&target, debounce)?;
        let (tx, rx) = std::sync::mpsc::channel();
        let watcher = notify::recommended_watcher(move |event| {
            let _ = tx.send(event);
        })
        .map_err(|err| crate::RsswindError::Watch {
            message: format!("failed to create watcher: {err}"),
        })?;
        let mut this = Self {
            target,
            reloader,
            watcher,
            watched_dirs: HashSet::new(),
            watched_files: Vec::new(),
            rx,
        };
        this.sync_watched_sources()?;
        Ok(this)
    }

    /// Returns the root file plus all currently resolved `@import` paths being watched.
    #[must_use]
    pub fn watched_files(&self) -> &[PathBuf] {
        &self.watched_files
    }

    /// Drains pending filesystem events and applies a debounced reload when ready.
    ///
    /// # Errors
    ///
    /// Returns [`crate::RsswindError::Watch`] on I/O or watcher errors, or
    /// [`crate::RsswindError::CssParse`] if the updated stylesheet graph is invalid.
    pub fn poll_reload(
        &mut self,
        now: Instant,
        app: &mut AppState,
    ) -> Result<Option<StylesheetDiff>> {
        while let Ok(res) = self.rx.try_recv() {
            let event = res.map_err(|err| crate::RsswindError::Watch {
                message: format!("watcher event error: {err}"),
            })?;
            if event.paths.iter().any(|p| path_matches_any(p, &self.watched_files)) {
                self.reloader.queue_change(now);
            }
        }
        let diff = self.reloader.reload_file_if_ready(now, app)?;
        if diff.is_some() {
            self.sync_watched_sources()?;
        }
        Ok(diff)
    }

    fn sync_watched_sources(&mut self) -> Result<()> {
        let mut files: Vec<PathBuf> = self.reloader.sources().to_vec();
        if !files.iter().any(|p| p == &self.target) {
            files.insert(0, self.target.clone());
        }
        for file in &files {
            let dir = watch_parent(file).to_path_buf();
            if self.watched_dirs.insert(dir.clone()) {
                self.watcher.watch(&dir, RecursiveMode::NonRecursive).map_err(|err| {
                    crate::RsswindError::Watch {
                        message: format!("failed to watch {}: {err}", dir.display()),
                    }
                })?;
            }
        }
        self.watched_files = files;
        Ok(())
    }
}

fn path_matches_any(event_path: &Path, watched: &[PathBuf]) -> bool {
    let event_canon = std::fs::canonicalize(event_path).ok();
    let event_name = event_path.file_name();
    watched.iter().any(|target| {
        if event_path == target {
            return true;
        }
        if let (Some(ec), Ok(tc)) = (event_canon.as_ref(), std::fs::canonicalize(target))
            && ec == &tc
        {
            return true;
        }
        event_name.is_some() && target.file_name() == event_name
    })
}
