//! Debounced CSS/token hot-reload preserving UI focus and scroll state.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use crate::css::{Stylesheet, parse_stylesheet};
use crate::error::Result;
use crate::ui::AppState;

/// Token and rule differences between two parsed [`Stylesheet`] snapshots.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StylesheetDiff {
    pub added_tokens: Vec<String>,
    pub removed_tokens: Vec<String>,
    pub changed_tokens: Vec<String>,
    pub rules_changed: bool,
    pub layers_changed: bool,
}

impl StylesheetDiff {
    /// Returns `true` when no `@theme` tokens, layers, or style rules changed.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.added_tokens.is_empty()
            && self.removed_tokens.is_empty()
            && self.changed_tokens.is_empty()
            && !self.rules_changed
            && !self.layers_changed
    }
}

/// Pure debounced stylesheet diff/apply engine usable without filesystem watchers.
#[derive(Debug, Clone)]
pub struct CssReloader {
    current: Stylesheet,
    last_source: String,
    debounce: Duration,
    pending_since: Option<Instant>,
}

impl CssReloader {
    /// Parses the initial stylesheet and initializes the debounce timer.
    ///
    /// # Errors
    ///
    /// Returns [`crate::RsswindError::CssParse`] if `initial_css` is invalid.
    pub fn new(initial_css: &str, debounce: Duration) -> Result<Self> {
        let current = parse_stylesheet(initial_css)?;
        Ok(Self {
            current,
            last_source: initial_css.to_owned(),
            debounce,
            pending_since: None,
        })
    }

    #[must_use]
    pub const fn current(&self) -> &Stylesheet {
        &self.current
    }

    #[must_use]
    pub const fn debounce(&self) -> Duration {
        self.debounce
    }

    /// Marks a stylesheet modification event at `now`, resetting the debounce window.
    pub const fn queue_change(&mut self, now: Instant) {
        self.pending_since = Some(now);
    }

    /// Returns `true` when a pending change has settled for at least `debounce`.
    #[must_use]
    pub fn ready_to_reload(&self, now: Instant) -> bool {
        self.pending_since
            .is_some_and(|since| now.saturating_duration_since(since) >= self.debounce)
    }

    /// Reloads `new_css` into `app` once the debounce interval has elapsed.
    ///
    /// # Errors
    ///
    /// Returns [`crate::RsswindError::CssParse`] if `new_css` fails validation; the
    /// previously valid stylesheet remains active.
    pub fn apply_if_ready(
        &mut self,
        now: Instant,
        new_css: &str,
        app: &mut AppState,
    ) -> Result<Option<StylesheetDiff>> {
        if !self.ready_to_reload(now) {
            return Ok(None);
        }
        self.pending_since = None;
        self.reload_into(new_css, app).map(Some)
    }

    /// Immediately parses `new_css`, diffs `@theme` tokens/rules, and updates `app`.
    ///
    /// Focus, scroll offsets, and pseudo-states inside `app` are preserved.
    ///
    /// # Errors
    ///
    /// Returns [`crate::RsswindError::CssParse`] if `new_css` is invalid; the existing
    /// stylesheet in both `self` and `app` stays untouched.
    pub fn reload_into(&mut self, new_css: &str, app: &mut AppState) -> Result<StylesheetDiff> {
        if new_css == self.last_source {
            return Ok(StylesheetDiff::default());
        }
        let next = parse_stylesheet(new_css)?;
        let diff = diff_stylesheets(&self.current, &next);
        self.current = next.clone();
        new_css.clone_into(&mut self.last_source);
        if !diff.is_empty() {
            app.set_stylesheet(next);
        }
        Ok(diff)
    }
}

fn diff_stylesheets(prev: &Stylesheet, next: &Stylesheet) -> StylesheetDiff {
    let prev_tokens = collect_tokens(prev);
    let next_tokens = collect_tokens(next);
    let mut added_tokens = Vec::new();
    let mut removed_tokens = Vec::new();
    let mut changed_tokens = Vec::new();

    for (key, value) in &next_tokens {
        match prev_tokens.get(key) {
            None => added_tokens.push(key.clone()),
            Some(old) if old != value => changed_tokens.push(key.clone()),
            Some(_) => {}
        }
    }
    for key in prev_tokens.keys() {
        if !next_tokens.contains_key(key) {
            removed_tokens.push(key.clone());
        }
    }
    StylesheetDiff {
        added_tokens,
        removed_tokens,
        changed_tokens,
        rules_changed: prev.rules != next.rules || prev.cascade_rules != next.cascade_rules,
        layers_changed: prev.layers != next.layers,
    }
}

fn collect_tokens(sheet: &Stylesheet) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for block in &sheet.themes {
        for decl in &block.tokens {
            map.insert(decl.property.clone(), decl.value.clone());
        }
    }
    map
}

/// Returns the non-empty parent directory to watch for `target` (defaulting to `.`).
#[cfg(any(feature = "shell", test))]
pub(crate) fn watch_parent(target: &std::path::Path) -> &std::path::Path {
    match target.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => std::path::Path::new("."),
    }
}

/// Filesystem stylesheet watcher backed by `notify 9.0.1` under the `shell` feature.
///
/// Watches the target file's parent directory non-recursively so atomic editor saves
/// (write temp file + rename) continue emitting change notifications.
#[cfg(feature = "shell")]
pub struct StylesheetWatcher {
    target: std::path::PathBuf,
    reloader: CssReloader,
    _watcher: notify::RecommendedWatcher,
    rx: std::sync::mpsc::Receiver<notify::Result<notify::Event>>,
}

#[cfg(feature = "shell")]
impl StylesheetWatcher {
    /// Starts watching `path` with the given debounce interval.
    ///
    /// # Errors
    ///
    /// Returns [`crate::RsswindError::Watch`] if the file cannot be read or watched, or
    /// [`crate::RsswindError::CssParse`] if its initial contents fail parsing.
    pub fn watch(path: impl Into<std::path::PathBuf>, debounce: Duration) -> Result<Self> {
        use notify::{RecursiveMode, Watcher};

        let target = path.into();
        let initial =
            std::fs::read_to_string(&target).map_err(|err| crate::RsswindError::Watch {
                message: format!("failed to read {}: {err}", target.display()),
            })?;
        let reloader = CssReloader::new(&initial, debounce)?;
        let parent = watch_parent(&target).to_path_buf();
        let (tx, rx) = std::sync::mpsc::channel();
        let mut watcher = notify::recommended_watcher(move |event| {
            let _ = tx.send(event);
        })
        .map_err(|err| crate::RsswindError::Watch {
            message: format!("failed to create watcher: {err}"),
        })?;
        watcher.watch(&parent, RecursiveMode::NonRecursive).map_err(|err| {
            crate::RsswindError::Watch {
                message: format!("failed to watch {}: {err}", parent.display()),
            }
        })?;

        Ok(Self {
            target,
            reloader,
            _watcher: watcher,
            rx,
        })
    }

    /// Drains pending filesystem events and applies a debounced reload when ready.
    ///
    /// # Errors
    ///
    /// Returns [`crate::RsswindError::Watch`] on I/O or watcher errors, or
    /// [`crate::RsswindError::CssParse`] if the updated file contains invalid CSS.
    pub fn poll_reload(
        &mut self,
        now: Instant,
        app: &mut AppState,
    ) -> Result<Option<StylesheetDiff>> {
        let target_name = self.target.file_name();
        while let Ok(res) = self.rx.try_recv() {
            let event = res.map_err(|err| crate::RsswindError::Watch {
                message: format!("watcher event error: {err}"),
            })?;
            let matches_target =
                event.paths.iter().any(|p| p == &self.target || p.file_name() == target_name);
            if matches_target {
                self.reloader.queue_change(now);
            }
        }
        if !self.reloader.ready_to_reload(now) {
            return Ok(None);
        }
        let css =
            std::fs::read_to_string(&self.target).map_err(|err| crate::RsswindError::Watch {
                message: format!("failed to reload {}: {err}", self.target.display()),
            })?;
        self.reloader.apply_if_ready(now, &css, app)
    }
}
