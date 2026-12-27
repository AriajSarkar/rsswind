//! Flattens parsed `cssparser` top-level items into a typed [`Stylesheet`].

use cssparser::{Parser, StyleSheetParser};

use crate::error::Result;

use super::media::ContainerQuery;
use super::parser::{TopLevelItem, TopLevelParser, map_parse_error};
use super::{CascadeRule, Stylesheet};

/// Parses a CSS stylesheet string into typed `@layer`, `@theme`, `@media`, `@container`,
/// `@custom-variant`, `@property`, `@keyframes`, `@starting-style`, and rule structures.
///
/// # Errors
///
/// Returns [`crate::RsswindError::CssParse`] when syntax validation fails.
///
/// # Examples
/// ```
/// use rsswind::css::parse_stylesheet;
/// let sheet = parse_stylesheet("@theme { --color-accent: oklch(0.65 0.24 250); } .card { padding: 12px; }")?;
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
    supports: Vec<String>,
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
        TopLevelItem::Supports {
            query,
            body,
        } => {
            let mut next = ctx.clone();
            next.supports.push(query);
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
                supports: ctx.supports.clone(),
                containers: ctx.containers.clone(),
                starting_style: ctx.starting_style,
                source_order: order,
            });
            sheet.rules.push(rule);
        }
        TopLevelItem::Ignored => {}
    }
}
