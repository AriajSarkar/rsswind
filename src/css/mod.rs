//! Pure-Rust Tailwind CSS v4.3.5 stylesheet, color, cascade, and declaration engine.
//!
//! Backed by `cssparser 0.38.0` for syntax validation and rule blocks while preserving
//! modern CSS Color 4 (`oklch()`, `oklab()`, `color(display-p3 ...)`, `color-mix()`),
//! `@theme`, `@layer`, `@media`, `@container`, `@custom-variant`, `@property`, `@keyframes`,
//! and `@starting-style` semantics.

mod cascade;
mod cascade_apply;
mod color;
mod color_parse;
mod effects_parse;
mod gradient_parse;
mod media;
mod media_eval;
mod palette;
mod palette_data;
mod parser;
mod parser_items;
mod rule_index;
mod selector;
mod selector_scan;
mod selector_spec;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_cow;
#[cfg(test)]
mod tests_parity;
#[cfg(test)]
mod tests_round3;
mod theme_sheet;
mod tw_expand;
mod tw_expand_color;
mod tw_expand_layout;
#[cfg(test)]
mod tw_expand_tests;
mod tw_expand_visual;
mod tw_map;
mod tw_map_box;
mod tw_map_layout;
mod tw_map_misc;
mod units;

use cssparser::{Parser, StyleSheetParser};

use crate::error::Result;
use parser::{TopLevelItem, TopLevelParser, map_parse_error};

pub use self::cascade::{
    CascadeRule, CascadeWinner, ResolvedStyle, ResolvedStyleCow, apply_inline_declarations,
    apply_inline_declarations_cow, resolve_node_style, resolve_node_style_cow,
    resolve_node_style_cow_with_containers, resolve_node_style_indexed,
    resolve_node_style_with_vars,
};
pub use self::color::{
    HueInterpolation, gamut_map_oklch, interpolate_hue_deg, mix_colors, parse_color,
    parse_color_with_vars,
};
pub use self::effects_parse::{
    parse_backdrop_blur, parse_box_shadows, parse_filter, parse_font_features, parse_text_shadows,
    parse_transform,
};
pub use self::gradient_parse::{parse_gradient, parse_mask};
pub use self::media::{
    ContainerQuery, ContainerScope, CustomVariant, MediaEnv, PointerKind, expand_custom_variant,
    matches_container, matches_container_in, matches_media,
};
pub use self::palette::{build_theme_map, default_theme_tokens, palette_color, resolve_vars};
pub use self::rule_index::RuleIndex;
pub use self::selector::{ElementState, Specificity, match_selector_list};
pub use self::theme_sheet::ThemeSheet;
pub use self::tw_expand::{
    ExpandedRule, escape_class_selector, expand_class_list, expand_for_selector,
    expand_tokens_to_rules, expand_utility_class,
};
pub use self::tw_map::{apply_declaration, apply_tw_ring};
pub use self::units::{
    UnitContext, parse_angle_deg, parse_length, parse_length_or_pct, parse_number, parse_time_ms,
};

/// A single CSS declaration (`property: value [!important]`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Declaration {
    pub property: String,
    pub value: String,
    pub important: bool,
}

/// A qualified CSS style rule (`selector { declarations... }`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StyleRule {
    pub selector: String,
    pub declarations: Vec<Declaration>,
}

/// A Tailwind CSS v4 `@theme { ... }` block of design tokens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeBlock {
    pub tokens: Vec<Declaration>,
}

/// A CSS `@property --name { ... }` custom property registration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PropertyRule {
    pub name: String,
    pub syntax: String,
    pub inherits: bool,
    pub initial_value: Option<String>,
}

/// A single stop inside `@keyframes`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyframeStop {
    pub offset: String,
    pub declarations: Vec<Declaration>,
}

/// A CSS `@keyframes <name> { ... }` definition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyframesRule {
    pub name: String,
    pub stops: Vec<KeyframeStop>,
}

/// Parsed representation of a CSS / Tailwind CSS v4.3.5 stylesheet.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Stylesheet {
    pub layers: Vec<String>,
    pub themes: Vec<ThemeBlock>,
    pub rules: Vec<StyleRule>,
    pub cascade_rules: Vec<CascadeRule>,
    pub custom_variants: Vec<CustomVariant>,
    pub properties: Vec<PropertyRule>,
    pub keyframes: Vec<KeyframesRule>,
}

impl Stylesheet {
    /// Returns the last declared value for a `@theme` custom property token.
    #[must_use]
    pub fn theme_token(&self, name: &str) -> Option<&str> {
        self.themes
            .iter()
            .rev()
            .flat_map(|theme| theme.tokens.iter().rev())
            .find(|decl| decl.property == name)
            .map(|decl| decl.value.as_str())
    }
}

/// Parses a CSS stylesheet string into typed `@layer`, `@theme`, `@media`, `@container`,
/// `@custom-variant`, `@property`, `@keyframes`, `@starting-style`, and rule structures.
///
/// # Errors
///
/// Returns [`crate::RsswindError::CssParse`] when syntax validation fails.
///
/// # Examples
///
/// ```
/// use rsswind::css::parse_stylesheet;
///
/// let css = "@theme { --color-accent: oklch(0.65 0.24 250); } .card { padding: 12px; }";
/// let sheet = parse_stylesheet(css)?;
/// assert_eq!(sheet.theme_token("--color-accent"), Some("oklch(0.65 0.24 250)"));
/// assert_eq!(sheet.rules.len(), 1);
/// # Ok::<(), rsswind::RsswindError>(())
/// ```
pub fn parse_stylesheet(input: &str) -> Result<Stylesheet> {
    let mut parser = Parser::new(input);
    let mut sheet = Stylesheet::default();
    let mut top_parser = TopLevelParser;
    let ctx = FlattenCtx::default();

    for item in StyleSheetParser::new(&mut parser, &mut top_parser) {
        match item {
            Ok(parsed) => apply_top_level_item(&mut sheet, parsed, &ctx),
            Err((err, _slice, location)) => return Err(map_parse_error(err, location)),
        }
    }

    Ok(sheet)
}

#[derive(Clone, Default)]
struct FlattenCtx {
    layer: Option<String>,
    media: Vec<String>,
    containers: Vec<ContainerQuery>,
    starting_style: bool,
}

fn apply_top_level_item(sheet: &mut Stylesheet, item: TopLevelItem, ctx: &FlattenCtx) {
    match item {
        TopLevelItem::Layer {
            names,
            body,
        } => {
            for name in &names {
                if !sheet.layers.iter().any(|existing| existing == name) {
                    sheet.layers.push(name.clone());
                }
            }
            let mut next = ctx.clone();
            next.layer = names.last().cloned();
            for nested in body {
                apply_top_level_item(sheet, nested, &next);
            }
        }
        TopLevelItem::Media {
            query,
            body,
        } => {
            let mut next = ctx.clone();
            next.media.push(query);
            for nested in body {
                apply_top_level_item(sheet, nested, &next);
            }
        }
        TopLevelItem::Container {
            query,
            body,
        } => {
            let mut next = ctx.clone();
            next.containers.push(query);
            for nested in body {
                apply_top_level_item(sheet, nested, &next);
            }
        }
        TopLevelItem::StartingStyle {
            body,
        } => {
            let mut next = ctx.clone();
            next.starting_style = true;
            for nested in body {
                apply_top_level_item(sheet, nested, &next);
            }
        }
        TopLevelItem::Theme(theme) => sheet.themes.push(theme),
        TopLevelItem::CustomVariant(v) => sheet.custom_variants.push(v),
        TopLevelItem::Property(p) => sheet.properties.push(p),
        TopLevelItem::Keyframes(k) => sheet.keyframes.push(k),
        TopLevelItem::Rule(rule) => {
            let order = sheet.cascade_rules.len();
            sheet.cascade_rules.push(CascadeRule {
                selector: rule.selector.clone(),
                declarations: rule.declarations.clone(),
                layer: ctx.layer.clone(),
                media: ctx.media.clone(),
                containers: ctx.containers.clone(),
                starting_style: ctx.starting_style,
                source_order: order,
            });
            sheet.rules.push(rule);
        }
        TopLevelItem::Ignored => {}
    }
}
