//! Direct `.css` file loading with recursive, cycle-guarded relative `@import` resolution.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::error::{Result, RsswindError};

use super::{CascadeRule, Stylesheet, parse_stylesheet};

/// Parses a CSS file from disk, resolving relative `@import "..."` / `@import url(...)`
/// directives recursively with cycle protection and recording all loaded paths in
/// [`Stylesheet::sources`].
///
/// # Errors
///
/// Returns [`RsswindError::CssParse`] if a file cannot be read, stylesheet syntax is invalid,
/// or an `@import` cycle is detected.
pub fn parse_stylesheet_file(path: impl AsRef<Path>) -> Result<Stylesheet> {
    let entry = path.as_ref();
    let canonical = std::fs::canonicalize(entry).map_err(|source| io_css_err(entry, &source))?;
    let mut stack = HashSet::new();
    let mut loaded = HashSet::new();
    let mut out = Stylesheet::default();
    load_recursive(&canonical, &mut stack, &mut loaded, &mut out)?;
    Ok(out)
}

fn io_css_err(path: &Path, source: &std::io::Error) -> RsswindError {
    RsswindError::CssParse {
        message: format!("failed to read {}: {source}", path.display()),
        line: 1,
        column: 1,
    }
}

fn load_recursive(
    canonical: &Path,
    stack: &mut HashSet<PathBuf>,
    loaded: &mut HashSet<PathBuf>,
    out: &mut Stylesheet,
) -> Result<()> {
    if stack.contains(canonical) {
        return Err(RsswindError::CssParse {
            message: format!("cyclic @import detected: {}", canonical.display()),
            line: 1,
            column: 1,
        });
    }
    if !loaded.insert(canonical.to_path_buf()) {
        return Ok(());
    }
    let content =
        std::fs::read_to_string(canonical).map_err(|source| io_css_err(canonical, &source))?;
    out.sources.push(canonical.to_path_buf());
    stack.insert(canonical.to_path_buf());

    let parent = canonical.parent().unwrap_or_else(|| Path::new("."));
    let mut body = String::with_capacity(content.len());
    let mut in_comment = false;
    for line in content.lines() {
        let stripped = strip_block_comments(line, &mut in_comment);
        if let Some(target) = extract_local_import(&stripped) {
            let resolved = parent.join(target);
            let child = std::fs::canonicalize(&resolved)
                .map_err(|source| io_css_err(&resolved, &source))?;
            load_recursive(&child, stack, loaded, out)?;
        } else {
            body.push_str(line);
            body.push('\n');
        }
    }
    stack.remove(canonical);

    let parsed = parse_stylesheet(&body)?;
    merge_stylesheet(out, parsed);
    Ok(())
}

/// Strips `/* ... */` block comments across lines so commented `@import` lines are ignored.
fn strip_block_comments(line: &str, in_comment: &mut bool) -> String {
    let mut out = String::with_capacity(line.len());
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if *in_comment {
            if bytes[i] == b'*' && bytes.get(i + 1) == Some(&b'/') {
                *in_comment = false;
                i += 2;
            } else {
                i += 1;
            }
        } else if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') {
            *in_comment = true;
            i += 2;
        } else {
            let ch = line[i..].chars().next().unwrap_or('\0');
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

/// Extracts a relative local `@import` path, skipping Tailwind sentinel imports and URLs.
fn extract_local_import(line: &str) -> Option<&str> {
    let trimmed = line.trim();
    let rest = trimmed.strip_prefix("@import")?.trim();
    let rest = rest.strip_suffix(';')?.trim();
    let raw = if let Some(inner) = rest.strip_prefix("url(").and_then(|s| s.strip_suffix(')')) {
        inner.trim().trim_matches(|c| c == '"' || c == '\'')
    } else if let Some(s) = rest.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
        s
    } else {
        rest.strip_prefix('\'').and_then(|s| s.strip_suffix('\''))?
    };
    if raw.is_empty()
        || raw == "tailwindcss"
        || raw.starts_with("http://")
        || raw.starts_with("https://")
        || raw.starts_with("data:")
    {
        return None;
    }
    Some(raw)
}

fn merge_stylesheet(dst: &mut Stylesheet, src: Stylesheet) {
    for layer in src.layers {
        if !dst.layers.iter().any(|existing| existing == &layer) {
            dst.layers.push(layer);
        }
    }
    dst.themes.extend(src.themes);
    let base_order = dst.cascade_rules.len();
    for mut rule in src.cascade_rules {
        rule.source_order += base_order;
        dst.cascade_rules.push(CascadeRule {
            ..rule
        });
    }
    dst.rules.extend(src.rules);
    dst.custom_variants.extend(src.custom_variants);
    dst.properties.extend(src.properties);
    dst.keyframes.extend(src.keyframes);
}
