//! Pure-Rust Tailwind CSS v4.3.5 stylesheet, color, cascade, and declaration engine.
//! Backed by `cssparser 0.38.0` for syntax validation and CSS Color 4 / `@theme` / `@layer` /
//! `@media` / `@container` / `@custom-variant` / `@property` / `@keyframes` / `@starting-style`.

mod build;
mod cascade;
mod cascade_apply;
mod cascade_pseudo;
mod color;
mod color_mix_extra;
mod color_names;
mod color_parse;
mod color_relative;
mod effects_parse;
mod gradient_parse;
mod import_loader;
mod intern;
mod media;
mod media_eval;
mod palette;
mod palette_data;
mod palette_data_extra;
mod parser;
mod parser_items;
mod rule_index;
mod selector;
mod selector_pseudo;
mod selector_scan;
mod selector_spec;
#[cfg(test)]
#[path = "test/core.rs"]
mod tests;
#[cfg(test)]
#[path = "test/cow.rs"]
mod tests_cow;
#[cfg(test)]
#[path = "test/parity.rs"]
mod tests_parity;
#[cfg(test)]
#[path = "test/phase2.rs"]
mod tests_phase2;
#[cfg(test)]
#[path = "test/phase5.rs"]
mod tests_phase5;
#[cfg(test)]
#[path = "test/phase6.rs"]
mod tests_phase6;
#[cfg(test)]
#[path = "test/phase7.rs"]
mod tests_phase7;
#[cfg(test)]
#[path = "test/phase8.rs"]
mod tests_phase8;
#[cfg(test)]
#[path = "test/phase9.rs"]
mod tests_phase9;
#[cfg(test)]
#[path = "test/round3.rs"]
mod tests_round3;
mod theme_sheet;
mod theme_sheet_dx;
mod tw_expand;
mod tw_expand_anim;
mod tw_expand_box;
mod tw_expand_color;
mod tw_expand_fx;
mod tw_expand_layout;
mod tw_expand_phase8;
mod tw_expand_space;
#[cfg(test)]
#[path = "test/tw_expand.rs"]
mod tw_expand_tests;
mod tw_expand_variants;
mod tw_expand_visual;
mod tw_map;
mod tw_map_anim;
mod tw_map_box;
mod tw_map_edge;
mod tw_map_ext;
mod tw_map_flex;
mod tw_map_layout;
mod tw_map_misc;
mod tw_map_phase8;
mod tw_map_scroll;
mod tw_map_text;
mod units;

pub use self::build::parse_stylesheet;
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
pub use self::import_loader::parse_stylesheet_file;
pub use self::intern::{CssAtom, CssInterner, MAX_INTERNED_ATOMS, MAX_INTERNED_BYTES, hash_token};
pub use self::media::{
    ContainerQuery, ContainerScope, CustomVariant, MediaEnv, PointerKind, expand_custom_variant,
    matches_container, matches_container_in, matches_media, matches_supports,
};
pub use self::palette::{
    build_theme_map, build_theme_map_arc, default_theme_tokens, default_theme_value, palette_color,
    resolve_vars, shared_default_theme_tokens,
};
pub use self::rule_index::RuleIndex;
pub use self::selector::{ElementState, Specificity, match_selector_list};
pub use self::theme_sheet::ThemeSheet;
pub use self::theme_sheet_dx::{
    ClassDelta, MAX_SOURCE_FILE_BYTES, MAX_SOURCE_SCAN_FILES, MAX_THEME_OVERRIDE_BYTES,
    MAX_THEME_OVERRIDES, expand_class_delta,
};
pub use self::tw_expand::{
    ExpandedRule, escape_class_selector, expand_class_list, expand_for_selector,
    expand_tokens_to_rules, expand_utility_class,
};
pub use self::tw_map::{apply_declaration, apply_tw_ring};
pub use self::units::{
    UnitContext, parse_angle_deg, parse_length, parse_length_or_pct, parse_number, parse_time_ms,
};
use crate::error::Result;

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
    /// Canonical file paths loaded via [`parse_stylesheet_file`] / [`Stylesheet::from_file`].
    pub sources: Vec<std::path::PathBuf>,
}

impl Stylesheet {
    /// Parses a `.css` file from disk, resolving relative `@import` directives recursively.
    ///
    /// # Errors
    ///
    /// Returns [`crate::RsswindError::CssParse`] if reading, `@import` resolution, or parsing fails.
    pub fn from_file(path: impl AsRef<std::path::Path>) -> Result<Self> {
        parse_stylesheet_file(path)
    }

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
