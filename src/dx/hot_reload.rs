//! Debounced CSS/token hot-reload (inline or `.css` files with `@import` dependencies).

use std::collections::BTreeMap;
#[cfg(any(feature = "shell", test))]
use std::path::Path;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use crate::css::{Stylesheet, parse_stylesheet, parse_stylesheet_file};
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
    source_path: Option<PathBuf>,
    debounce: Duration,
    pending_since: Option<Instant>,
}

impl CssReloader {
    /// Parses the initial stylesheet text and initializes the debounce timer.
    ///
    /// # Errors
    ///
    /// Returns [`crate::RsswindError::CssParse`] if `initial_css` is invalid.
    pub fn new(initial_css: &str, debounce: Duration) -> Result<Self> {
        let current = parse_stylesheet(initial_css)?;
        Ok(Self {
            current,
            last_source: initial_css.to_owned(),
            source_path: None,
            debounce,
            pending_since: None,
        })
    }

    /// Loads an initial `.css` file (and all recursive local `@import`s) from disk.
    ///
    /// # Errors
    ///
    /// Returns [`crate::RsswindError::CssParse`] on I/O, cycle, or syntax errors.
    pub fn from_file(path: impl Into<PathBuf>, debounce: Duration) -> Result<Self> {
        let target = path.into();
        let current = parse_stylesheet_file(&target)?;
        Ok(Self {
            current,
            last_source: String::new(),
            source_path: Some(target),
            debounce,
            pending_since: None,
        })
    }

    #[must_use]
    pub const fn current(&self) -> &Stylesheet {
        &self.current
    }

    /// Returns resolved source file paths (root + recursive `@import` dependencies).
    #[must_use]
    pub fn sources(&self) -> &[PathBuf] {
        &self.current.sources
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

    /// Reloads the configured `.css` file and its `@import` graph once debounce elapses.
    ///
    /// # Errors
    ///
    /// Returns [`crate::RsswindError::Watch`] if no source path is configured, or
    /// [`crate::RsswindError::CssParse`] if reloading fails (previous stylesheet stays active).
    pub fn reload_file_if_ready(
        &mut self,
        now: Instant,
        app: &mut AppState,
    ) -> Result<Option<StylesheetDiff>> {
        if !self.ready_to_reload(now) {
            return Ok(None);
        }
        self.pending_since = None;
        self.reload_file_into(app).map(Some)
    }

    /// Immediately re-parses the backing `.css` file (plus `@import`s) and updates `app`.
    ///
    /// # Errors
    ///
    /// Returns [`crate::RsswindError::Watch`] if constructed from inline text, or
    /// [`crate::RsswindError::CssParse`] on I/O, cycle, or syntax errors.
    pub fn reload_file_into(&mut self, app: &mut AppState) -> Result<StylesheetDiff> {
        let Some(path) = self.source_path.as_deref() else {
            return Err(crate::RsswindError::Watch {
                message: "CssReloader has no backing file path".to_owned(),
            });
        };
        let next = parse_stylesheet_file(path)?;
        let diff = diff_stylesheets(&self.current, &next);
        self.current = next.clone();
        if !diff.is_empty() {
            app.set_stylesheet(next);
        }
        Ok(diff)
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

pub(super) fn diff_stylesheets(prev: &Stylesheet, next: &Stylesheet) -> StylesheetDiff {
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
pub(crate) fn watch_parent(target: &Path) -> &Path {
    match target.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    }
}
