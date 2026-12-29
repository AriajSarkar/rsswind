//! Bounded `ThemeSheet` DX helpers: `safelist`, `source_dir` (`@source`), and `override_tokens`.

use std::collections::BTreeSet;
use std::path::Path;

use crate::error::Result;

use super::Stylesheet;
use super::rule_index::RuleIndex;
use super::theme_sheet::ThemeSheet;
use super::tw_expand::{expand_class_list, expand_utility_class};

/// Maximum number of custom-property token overrides retained by [`ThemeSheet::override_tokens`].
pub const MAX_THEME_OVERRIDES: usize = 2_048;

/// Maximum total byte size retained by [`ThemeSheet::override_tokens`] (`128 KiB`).
pub const MAX_THEME_OVERRIDE_BYTES: usize = 128 * 1024;

/// Maximum files scanned by [`ThemeSheet::source_dir`] (`DoS` guard).
pub const MAX_SOURCE_SCAN_FILES: usize = 512;

/// Maximum bytes read per scanned source file (`1 MiB`, `DoS` guard).
pub const MAX_SOURCE_FILE_BYTES: u64 = 1024 * 1024;

/// Result of compiling only newly discovered Tailwind class tokens for delta insertion.
#[derive(Debug, Clone, Default)]
pub struct ClassDelta {
    pub rules: Vec<super::cascade::CascadeRule>,
    pub unexpanded: Vec<String>,
}

/// Expands ONLY `new_tokens` into [`super::cascade::CascadeRule`] entries without cloning `base`.
#[must_use]
pub fn expand_class_delta(new_tokens: &[&str]) -> ClassDelta {
    if new_tokens.is_empty() {
        return ClassDelta::default();
    }
    let mut unexpanded = Vec::new();
    let mut css = String::new();
    for &tok in new_tokens {
        if expand_utility_class(tok).is_some() {
            css.push_str(&expand_class_list(&[tok]));
        } else if !matches!(tok, "group" | "peer" | "dark") {
            unexpanded.push(tok.to_owned());
        }
    }
    let rules = if css.is_empty() {
        Vec::new()
    } else {
        super::parse_stylesheet(&css).map_or_else(|_| Vec::new(), |s| s.cascade_rules)
    };
    ClassDelta {
        rules,
        unexpanded,
    }
}

impl ThemeSheet {
    /// Registers safelisted Tailwind utility class tokens (emitted even if absent from a tree).
    #[must_use]
    pub fn safelist(mut self, classes: &[&str]) -> Self {
        let mut seen: BTreeSet<String> = self.safelisted.iter().cloned().collect();
        for &cls in classes {
            let trimmed = cls.trim();
            if !trimmed.is_empty() && seen.insert(trimmed.to_owned()) {
                self.safelisted.push(trimmed.to_owned());
            }
        }
        self
    }

    /// Scans `.rs`/`.html`/`.tsx`/`.jsx` files under `dir` for quoted Tailwind utility tokens.
    ///
    /// Bounded by [`MAX_SOURCE_SCAN_FILES`] and [`MAX_SOURCE_FILE_BYTES`] to prevent runaway scans.
    ///
    /// # Errors
    /// Returns [`crate::RsswindError::CssParse`] if `dir` cannot be read.
    pub fn source_dir(mut self, dir: impl AsRef<Path>) -> Result<Self> {
        let mut files_seen = 0_usize;
        let mut found: BTreeSet<String> = self.safelisted.iter().cloned().collect();
        scan_dir_recursive(dir.as_ref(), &mut files_seen, &mut found, &mut self.safelisted)?;
        Ok(self)
    }

    /// Applies bounded design-token overrides onto `self` (enforces `2,048` / `128 KiB` cap).
    ///
    /// Replaces existing entries with the same token name in place for fast theme switching.
    #[must_use]
    pub fn override_tokens<'a>(
        mut self,
        overrides: impl IntoIterator<Item = (&'a str, &'a str)>,
    ) -> Self {
        let mut bytes: usize = self.tokens.iter().map(|(k, v)| k.len() + v.len()).sum();
        for (name, value) in overrides {
            let key = if name.starts_with("--") {
                name.to_owned()
            } else {
                format!("--{name}")
            };
            if let Some(pos) = self.tokens.iter().position(|(k, _)| k == &key) {
                let prev = self.tokens[pos].1.len();
                let next_bytes = bytes.saturating_sub(prev).saturating_add(value.len());
                if next_bytes > MAX_THEME_OVERRIDE_BYTES {
                    continue;
                }
                bytes = next_bytes;
                value.clone_into(&mut self.tokens[pos].1);
            } else {
                let entry_bytes = key.len() + value.len();
                if self.tokens.len() >= MAX_THEME_OVERRIDES
                    || bytes.saturating_add(entry_bytes) > MAX_THEME_OVERRIDE_BYTES
                {
                    break;
                }
                bytes = bytes.saturating_add(entry_bytes);
                self.tokens.push((key, value.to_owned()));
            }
        }
        self
    }

    /// Fast `O(overrides)` theme switch updating an existing [`RuleIndex`] without rebuilding rules.
    pub fn apply_token_overrides(&self, sheet: &mut Stylesheet, index: &mut RuleIndex) {
        let refs = self.tokens.iter().map(|(k, v)| (k.as_str(), v.as_str()));
        index.override_theme_tokens(refs);
        if let Some(theme) = sheet.themes.first_mut() {
            theme.tokens.clear();
            for (k, v) in &self.tokens {
                theme.tokens.push(super::Declaration {
                    property: k.clone(),
                    value: v.clone(),
                    important: false,
                });
            }
        } else if !self.tokens.is_empty() {
            sheet.themes.push(super::ThemeBlock {
                tokens: self
                    .tokens
                    .iter()
                    .map(|(k, v)| super::Declaration {
                        property: k.clone(),
                        value: v.clone(),
                        important: false,
                    })
                    .collect(),
            });
        }
    }
}

fn scan_dir_recursive(
    dir: &Path,
    files_seen: &mut usize,
    found: &mut BTreeSet<String>,
    out: &mut Vec<String>,
) -> Result<()> {
    let entries = std::fs::read_dir(dir).map_err(|err| crate::RsswindError::CssParse {
        message: format!("failed to scan {}: {err}", dir.display()),
        line: 1,
        column: 1,
    })?;
    for entry in entries.flatten() {
        if *files_seen >= MAX_SOURCE_SCAN_FILES {
            return Ok(());
        }
        let path = entry.path();
        if path.is_dir() {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if !matches!(name, "target" | ".git" | "node_modules") {
                scan_dir_recursive(&path, files_seen, found, out)?;
            }
            continue;
        }
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        if !matches!(ext, "rs" | "html" | "tsx" | "jsx" | "ts") {
            continue;
        }
        let Ok(meta) = std::fs::metadata(&path) else {
            continue;
        };
        if !meta.is_file() || meta.len() > MAX_SOURCE_FILE_BYTES {
            continue;
        }
        *files_seen += 1;
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        extract_valid_tw_tokens(&text, found, out);
    }
    Ok(())
}

fn extract_valid_tw_tokens(src: &str, found: &mut BTreeSet<String>, out: &mut Vec<String>) {
    for seg in src.split('"').skip(1).step_by(2) {
        if seg.len() > 512 {
            continue;
        }
        for tok in seg.split_whitespace() {
            if tok.len() <= 64
                && !tok.contains('{')
                && !tok.contains('}')
                && !found.contains(tok)
                && expand_utility_class(tok).is_some()
            {
                found.insert(tok.to_owned());
                out.push(tok.to_owned());
            }
        }
    }
}
