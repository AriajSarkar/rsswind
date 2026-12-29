//! Tailwind CSS v4.2 default theme map builder and `var()` cycle-guarded resolution.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::sync::{Arc, LazyLock};

use crate::ir::Color;

use super::Stylesheet;
use super::color::gamut_map_oklch;
use super::palette_data::{CORE_TOKENS, PALETTE, SHADES};
use super::palette_data_extra::EXTRA_PALETTE;

const MAX_VAR_DEPTH: usize = 16;

static SHARED_DEFAULTS: LazyLock<Arc<BTreeMap<String, String>>> =
    LazyLock::new(|| Arc::new(build_default_tokens_map()));

/// Returns the lazily initialized, shared Tailwind v4.2 default theme token map (`O(1)` clone).
#[must_use]
pub fn shared_default_theme_tokens() -> Arc<BTreeMap<String, String>> {
    Arc::clone(&SHARED_DEFAULTS)
}

/// Returns the Tailwind v4.2 default theme custom property map (clones from shared static cache).
#[must_use]
pub fn default_theme_tokens() -> BTreeMap<String, String> {
    SHARED_DEFAULTS.as_ref().clone()
}

fn build_default_tokens_map() -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for (k, v) in CORE_TOKENS {
        map.insert((*k).to_owned(), (*v).to_owned());
    }
    for (name, triples) in PALETTE.iter().chain(EXTRA_PALETTE.iter()) {
        for (shade, (l, c, h)) in SHADES.iter().zip(triples.iter()) {
            map.insert(format!("--color-{name}-{shade}"), format!("oklch({l} {c} {h})"));
        }
    }
    map
}

/// Looks up a Tailwind v4.2 palette color by family name and shade.
#[must_use]
pub fn palette_color(name: &str, shade: u16) -> Option<Color> {
    if name.eq_ignore_ascii_case("white") {
        return Some(Color::WHITE);
    }
    if name.eq_ignore_ascii_case("black") {
        return Some(Color::BLACK);
    }
    let idx = SHADES.iter().position(|s| *s == shade)?;
    let (_, triples) = PALETTE
        .iter()
        .chain(EXTRA_PALETTE.iter())
        .find(|(n, _)| n.eq_ignore_ascii_case(name))?;
    let (l, c, h) = triples[idx];
    Some(gamut_map_oklch(l, c, h, 1.0))
}

/// Resolves a `--color-<family>-<shade>` token directly to a linear-light [`Color`] without
/// formatting or re-parsing an `oklch(...)` string.
#[must_use]
pub fn palette_color_by_var(var_name: &str) -> Option<Color> {
    let rest = var_name.strip_prefix("--color-")?;
    if rest.eq_ignore_ascii_case("white") {
        return Some(Color::WHITE);
    }
    if rest.eq_ignore_ascii_case("black") {
        return Some(Color::BLACK);
    }
    let (fam, shade_s) = rest.rsplit_once('-')?;
    let shade = shade_s.parse::<u16>().ok()?;
    palette_color(fam, shade)
}

/// Builds a shared theme token map, reusing `SHARED_DEFAULTS` via `Arc` when `sheet` has no
/// `@property` initial values or `@theme` overrides.
#[must_use]
pub fn build_theme_map_arc(sheet: &Stylesheet) -> Arc<BTreeMap<String, String>> {
    let has_props = sheet.properties.iter().any(|p| p.initial_value.is_some());
    let has_themes = sheet.themes.iter().any(|t| !t.tokens.is_empty());
    if !has_props && !has_themes {
        return Arc::clone(&SHARED_DEFAULTS);
    }
    let mut map = Arc::clone(&SHARED_DEFAULTS);
    let inner = Arc::make_mut(&mut map);
    for prop in &sheet.properties {
        if let Some(init) = &prop.initial_value {
            inner.insert(prop.name.clone(), init.clone());
        }
    }
    for theme in &sheet.themes {
        for decl in &theme.tokens {
            inner.insert(decl.property.clone(), decl.value.clone());
        }
    }
    map
}

/// Looks up a default token value directly without cloning or allocating the full token map.
#[must_use]
pub fn default_theme_value(name: &str) -> Option<&'static str> {
    SHARED_DEFAULTS.get(name).map(String::as_str)
}

/// Builds a combined token map from defaults, `@property` initial values, and `@theme` blocks.
#[must_use]
pub fn build_theme_map(sheet: &Stylesheet) -> BTreeMap<String, String> {
    let arc = build_theme_map_arc(sheet);
    match Arc::try_unwrap(arc) {
        Ok(map) => map,
        Err(shared) => shared.as_ref().clone(),
    }
}

/// Expands all `var(--name, fallback)` references with cycle and recursion guards.
#[must_use]
pub fn resolve_vars(input: &str, vars: &BTreeMap<String, String>) -> String {
    resolve_vars_cow(input, vars).into_owned()
}

/// Zero-allocation variant of [`resolve_vars`] borrowing `input` when it contains no `var(`.
pub(crate) fn resolve_vars_cow<'a>(
    input: &'a str,
    vars: &BTreeMap<String, String>,
) -> Cow<'a, str> {
    if !input.contains("var(") {
        return Cow::Borrowed(input);
    }
    let mut stack = Vec::new();
    Cow::Owned(resolve_vars_inner(input, vars, 0, &mut stack))
}

fn resolve_vars_inner<'a>(
    input: &'a str,
    vars: &'a BTreeMap<String, String>,
    depth: usize,
    stack: &mut Vec<&'a str>,
) -> String {
    if depth >= MAX_VAR_DEPTH {
        if let Some(pos) = input.find("var(")
            && let Some(end) = find_matching_paren(&input[pos + 4..])
            && let (_, Some(fb)) = split_var_args(&input[pos + 4..pos + 4 + end])
        {
            return fb.trim().to_owned();
        }
        return input.to_owned();
    }
    if !input.contains("var(") {
        return input.to_owned();
    }
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(pos) = rest.find("var(") {
        out.push_str(&rest[..pos]);
        let after = &rest[pos + 4..];
        let Some(end) = find_matching_paren(after) else {
            out.push_str(&rest[pos..]);
            return out;
        };
        let (name, fallback) = split_var_args(&after[..end]);
        let key = name.trim();
        if let Some(val) = vars.get(key)
            && !stack.contains(&key)
        {
            stack.push(key);
            out.push_str(&resolve_vars_inner(val, vars, depth + 1, stack));
            stack.pop();
        } else if let Some(fb) = fallback {
            out.push_str(&resolve_vars_inner(fb.trim(), vars, depth + 1, stack));
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

fn find_matching_paren(s: &str) -> Option<usize> {
    let mut depth = 1_usize;
    for (idx, ch) in s.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(idx);
                }
            }
            _ => {}
        }
    }
    None
}

fn split_var_args(inner: &str) -> (&str, Option<&str>) {
    let mut depth = 0_usize;
    for (idx, ch) in inner.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => return (&inner[..idx], Some(&inner[idx + 1..])),
            _ => {}
        }
    }
    (inner, None)
}
