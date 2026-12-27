//! Tailwind CSS v4.2 default theme map builder and `var()` cycle-guarded resolution.

use std::borrow::Cow;
use std::collections::BTreeMap;

use crate::ir::Color;

use super::Stylesheet;
use super::color::gamut_map_oklch;
use super::palette_data::{CORE_TOKENS, PALETTE, SHADES};
use super::palette_data_extra::EXTRA_PALETTE;

const MAX_VAR_DEPTH: usize = 16;

/// Returns the Tailwind v4.2 default theme custom property map.
#[must_use]
pub fn default_theme_tokens() -> BTreeMap<String, String> {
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

/// Builds a combined token map from defaults, `@property` initial values, and `@theme` blocks.
#[must_use]
pub fn build_theme_map(sheet: &Stylesheet) -> BTreeMap<String, String> {
    let mut map = default_theme_tokens();
    for prop in &sheet.properties {
        if let Some(init) = &prop.initial_value {
            map.insert(prop.name.clone(), init.clone());
        }
    }
    for theme in &sheet.themes {
        for decl in &theme.tokens {
            map.insert(decl.property.clone(), decl.value.clone());
        }
    }
    map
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
