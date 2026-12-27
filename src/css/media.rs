//! `@media`, `@container` (ancestor scope + height-aware size queries), and `@custom-variant`.

use crate::ir::ContainerType;

use super::media_eval::{condition_queries_block_size, eval_query_branch};
use super::units::UnitContext;

/// Pointer device precision reported by the environment.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum PointerKind {
    None,
    Coarse,
    #[default]
    Fine,
}

/// Environment features evaluated against `@media` and fallback `@container` queries.
#[derive(Debug, Clone, PartialEq)]
pub struct MediaEnv {
    pub viewport_width: f32,
    pub viewport_height: f32,
    pub container_width: f32,
    pub container_height: f32,
    pub container_name: Option<String>,
    pub hover: bool,
    pub pointer: PointerKind,
    pub any_pointer: Vec<PointerKind>,
    pub prefers_dark: bool,
    pub prefers_reduced_motion: bool,
}

impl Default for MediaEnv {
    fn default() -> Self {
        Self {
            viewport_width: 1280.0,
            viewport_height: 720.0,
            container_width: 1280.0,
            container_height: 720.0,
            container_name: None,
            hover: true,
            pointer: PointerKind::Fine,
            any_pointer: vec![PointerKind::Fine],
            prefers_dark: false,
            prefers_reduced_motion: false,
        }
    }
}

impl MediaEnv {
    #[must_use]
    pub fn unit_context(&self, root_font_size: f32, font_size: f32) -> UnitContext {
        UnitContext {
            root_font_size,
            font_size,
            viewport_width: self.viewport_width,
            viewport_height: self.viewport_height,
            container_width: self.container_width,
            container_height: self.container_height,
        }
    }
}

/// Active ancestor CSS query container tracked during tree style resolution.
#[derive(Debug, Clone, PartialEq)]
pub struct ContainerScope {
    pub names: Vec<String>,
    pub width: f32,
    pub height: f32,
    pub container_type: ContainerType,
}

/// Parsed `@container` prelude (`[name] <condition>`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContainerQuery {
    pub name: Option<String>,
    pub condition: String,
}

/// Parsed Tailwind v4 `@custom-variant <name> (<selector>);`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomVariant {
    pub name: String,
    pub selector_template: String,
}

/// Evaluates whether a `@media` query list matches `env`.
#[must_use]
pub fn matches_media(query: &str, env: &MediaEnv) -> bool {
    query.split(',').any(|branch| eval_query_branch(branch.trim(), env, None))
}

/// Evaluates whether a `@container` query matches `env`'s fallback container.
#[must_use]
pub fn matches_container(query: &ContainerQuery, env: &MediaEnv) -> bool {
    matches_container_in(query, env, &[])
}

/// Evaluates a `@container` query against nearest matching ancestor in `containers`.
/// Falls back to `env.container_*` only when `containers` is empty.
#[must_use]
pub fn matches_container_in(
    query: &ContainerQuery,
    env: &MediaEnv,
    containers: &[ContainerScope],
) -> bool {
    let needs_block_size = condition_queries_block_size(&query.condition);
    if !containers.is_empty() {
        let Some(scope) = containers.iter().rev().find(|c| {
            let type_ok = match c.container_type {
                ContainerType::Normal => false,
                ContainerType::InlineSize => !needs_block_size,
                ContainerType::Size => true,
            };
            let name_ok = query
                .name
                .as_deref()
                .is_none_or(|expected| c.names.iter().any(|n| n == expected));
            type_ok && name_ok
        }) else {
            return false;
        };
        return eval_query_branch(query.condition.trim(), env, Some((scope.width, scope.height)));
    }
    if query.name.as_deref().is_some_and(|e| env.container_name.as_deref() != Some(e)) {
        return false;
    }
    eval_query_branch(
        query.condition.trim(),
        env,
        Some((env.container_width, env.container_height)),
    )
}

/// Evaluates a CSS `@supports (...)` condition against declarations supported by `rsswind`.
#[must_use]
pub fn matches_supports(query: &str) -> bool {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return false;
    }
    if let Some(rest) = trimmed
        .get(..4)
        .filter(|p| p.eq_ignore_ascii_case("not "))
        .map(|_| &trimmed[4..])
    {
        return !matches_supports(rest);
    }
    if let Some(or_parts) = split_top_kw(trimmed, "or") {
        return or_parts.into_iter().any(matches_supports);
    }
    if let Some(and_parts) = split_top_kw(trimmed, "and") {
        return and_parts.into_iter().all(matches_supports);
    }
    let Some(inner) = trimmed.strip_prefix('(').and_then(|s| s.strip_suffix(')')) else {
        return false;
    };
    let inner = inner.trim();
    if inner.contains(" and ") || inner.contains(" or ") || inner.starts_with("not ") {
        return matches_supports(inner);
    }
    let Some((prop, val)) = inner.split_once(':') else {
        return false;
    };
    let mut style = crate::ir::ComputedStyle::default();
    let mut diag = Vec::new();
    let vars = std::collections::BTreeMap::new();
    super::tw_map::apply_declaration(
        &mut style,
        prop.trim(),
        val.trim(),
        &vars,
        UnitContext::default(),
        false,
        &mut diag,
    );
    diag.is_empty()
}

fn split_top_kw<'a>(input: &'a str, kw: &str) -> Option<Vec<&'a str>> {
    let (mut parts, mut depth, mut start, mut i) = (Vec::new(), 0_usize, 0_usize, 0_usize);
    let (bytes, kw_bytes) = (input.as_bytes(), kw.as_bytes());
    while i < bytes.len() {
        match bytes[i] {
            b'(' => depth += 1,
            b')' => depth = depth.saturating_sub(1),
            _ if depth == 0
                && i + kw_bytes.len() <= bytes.len()
                && bytes[i..i + kw_bytes.len()].eq_ignore_ascii_case(kw_bytes)
                && (i == 0 || bytes[i - 1].is_ascii_whitespace())
                && bytes.get(i + kw_bytes.len()).is_none_or(u8::is_ascii_whitespace) =>
            {
                parts.push(input[start..i].trim());
                i += kw_bytes.len();
                start = i;
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    if parts.is_empty() {
        return None;
    }
    parts.push(input[start..].trim());
    Some(parts)
}

/// Expands a `@custom-variant` template around `base` (replacing `&`).
#[must_use]
pub fn expand_custom_variant(variant: &CustomVariant, base: &str) -> String {
    variant.selector_template.replace('&', base)
}
