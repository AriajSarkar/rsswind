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

/// Expands a `@custom-variant` template around `base` (replacing `&`).
#[must_use]
pub fn expand_custom_variant(variant: &CustomVariant, base: &str) -> String {
    variant.selector_template.replace('&', base)
}
