//! `cssparser 0.38.0` rule parser for `@layer`, `@theme`, `@media`, `@container`,
//! `@custom-variant`, `@property`, `@keyframes`, `@starting-style`, and style rules.

use cssparser::{
    AtRuleParser, CowRcStr, ParseError, ParseErrorKind, Parser, ParserState, QualifiedRuleParser,
    SourceLocation, StyleSheetParser,
};

use crate::error::RsswindError;

use super::media::ContainerQuery;
use super::parser_items::{
    parse_container_prelude, parse_custom_variant_prelude, parse_declarations, parse_keyframes,
    parse_layer_names, parse_property_rule, take_remaining,
};
use super::{KeyframesRule, PropertyRule, StyleRule, ThemeBlock};

pub(super) enum TopLevelItem {
    Layer {
        names: Vec<String>,
        body: Vec<TopLevelItem>,
    },
    Theme(ThemeBlock),
    Media {
        query: String,
        body: Vec<TopLevelItem>,
    },
    Supports {
        query: String,
        body: Vec<TopLevelItem>,
    },
    Container {
        query: ContainerQuery,
        body: Vec<TopLevelItem>,
    },
    StartingStyle {
        body: Vec<TopLevelItem>,
    },
    CustomVariant(super::media::CustomVariant),
    Property(PropertyRule),
    Keyframes(KeyframesRule),
    Rule(StyleRule),
    Ignored,
}

pub(super) enum AtRulePrelude {
    Layer(Vec<String>),
    Theme,
    Media(String),
    Supports(String),
    Container(ContainerQuery),
    StartingStyle,
    CustomVariant(super::media::CustomVariant),
    Property(String),
    Keyframes(String),
    Ignore,
}

pub(super) struct TopLevelParser;

impl<'i> AtRuleParser<'i> for TopLevelParser {
    type Prelude = AtRulePrelude;
    type AtRule = TopLevelItem;
    type Error = &'static str;

    fn parse_prelude(
        &mut self,
        name: CowRcStr<'i>,
        input: &mut Parser<'i>,
    ) -> Result<Self::Prelude, ParseError<Self::Error>> {
        match name.to_ascii_lowercase().as_str() {
            "theme" => {
                let raw = take_remaining(input);
                if raw.is_empty() || matches!(raw, "inline" | "static" | "reference") {
                    Ok(AtRulePrelude::Theme)
                } else {
                    Err(ParseError::custom("unexpected prelude tokens in @theme"))
                }
            }
            "layer" => parse_layer_names(input).map(AtRulePrelude::Layer),
            "media" => Ok(AtRulePrelude::Media(take_remaining(input).to_owned())),
            "supports" => Ok(AtRulePrelude::Supports(take_remaining(input).to_owned())),
            "container" => {
                Ok(AtRulePrelude::Container(parse_container_prelude(take_remaining(input))))
            }
            "starting-style" => Ok(AtRulePrelude::StartingStyle),
            "custom-variant" => parse_custom_variant_prelude(take_remaining(input))
                .map(AtRulePrelude::CustomVariant)
                .ok_or_else(|| ParseError::custom("invalid @custom-variant prelude")),
            "property" => {
                let prop = take_remaining(input);
                if prop.starts_with("--") {
                    Ok(AtRulePrelude::Property(prop.to_owned()))
                } else {
                    Err(ParseError::custom("@property name must start with --"))
                }
            }
            "keyframes" => {
                let kf = take_remaining(input);
                if kf.is_empty() {
                    Err(ParseError::custom("empty @keyframes name"))
                } else {
                    Ok(AtRulePrelude::Keyframes(kf.to_owned()))
                }
            }
            "import" | "charset" | "namespace" | "font-face" | "scope" | "view-transition"
            | "position-try" => {
                let _ = take_remaining(input);
                Ok(AtRulePrelude::Ignore)
            }
            _ => Err(ParseError::custom("unsupported at-rule")),
        }
    }

    fn rule_without_block(
        &mut self,
        prelude: Self::Prelude,
        _start: &ParserState,
    ) -> Result<Self::AtRule, ()> {
        match prelude {
            AtRulePrelude::Layer(names) if !names.is_empty() => Ok(TopLevelItem::Layer {
                names,
                body: Vec::new(),
            }),
            AtRulePrelude::CustomVariant(v) => Ok(TopLevelItem::CustomVariant(v)),
            AtRulePrelude::Ignore => Ok(TopLevelItem::Ignored),
            _ => Err(()),
        }
    }

    fn parse_block(
        &mut self,
        prelude: Self::Prelude,
        _start: &ParserState,
        input: &mut Parser<'i>,
    ) -> Result<Self::AtRule, ParseError<Self::Error>> {
        match prelude {
            AtRulePrelude::Theme => Ok(TopLevelItem::Theme(ThemeBlock {
                tokens: parse_declarations(input)?,
            })),
            AtRulePrelude::Layer(names) => Ok(TopLevelItem::Layer {
                names,
                body: parse_nested_items(input)?,
            }),
            AtRulePrelude::Media(query) => Ok(TopLevelItem::Media {
                query,
                body: parse_nested_items(input)?,
            }),
            AtRulePrelude::Supports(query) => Ok(TopLevelItem::Supports {
                query,
                body: parse_nested_items(input)?,
            }),
            AtRulePrelude::Container(query) => Ok(TopLevelItem::Container {
                query,
                body: parse_nested_items(input)?,
            }),
            AtRulePrelude::StartingStyle => Ok(TopLevelItem::StartingStyle {
                body: parse_nested_items(input)?,
            }),
            AtRulePrelude::CustomVariant(v) => {
                let _ = take_remaining(input);
                Ok(TopLevelItem::CustomVariant(v))
            }
            AtRulePrelude::Property(name) => {
                Ok(TopLevelItem::Property(parse_property_rule(name, parse_declarations(input)?)))
            }
            AtRulePrelude::Keyframes(name) => Ok(TopLevelItem::Keyframes(KeyframesRule {
                name,
                stops: parse_keyframes(input)?,
            })),
            AtRulePrelude::Ignore => {
                let _ = take_remaining(input);
                Ok(TopLevelItem::Ignored)
            }
        }
    }
}

impl<'i> QualifiedRuleParser<'i> for TopLevelParser {
    type Prelude = String;
    type QualifiedRule = TopLevelItem;
    type Error = &'static str;

    fn parse_prelude(
        &mut self,
        input: &mut Parser<'i>,
    ) -> Result<Self::Prelude, ParseError<Self::Error>> {
        let selector = take_remaining(input);
        if selector.is_empty() {
            return Err(ParseError::custom("empty selector"));
        }
        Ok(selector.to_owned())
    }

    fn parse_block(
        &mut self,
        selector: Self::Prelude,
        _start: &ParserState,
        input: &mut Parser<'i>,
    ) -> Result<Self::QualifiedRule, ParseError<Self::Error>> {
        Ok(TopLevelItem::Rule(StyleRule {
            selector,
            declarations: parse_declarations(input)?,
        }))
    }
}

fn parse_nested_items(
    input: &mut Parser<'_>,
) -> Result<Vec<TopLevelItem>, ParseError<&'static str>> {
    let mut nested = TopLevelParser;
    let mut items = Vec::new();
    for item in StyleSheetParser::new(input, &mut nested) {
        match item {
            Ok(parsed) => items.push(parsed),
            Err((err, _slice, _location)) => return Err(err),
        }
    }
    Ok(items)
}

pub(super) fn map_parse_error(
    err: ParseError<&'static str>,
    location: SourceLocation,
) -> RsswindError {
    let message = match err.kind {
        ParseErrorKind::Custom(msg) => msg.to_owned(),
        ParseErrorKind::Basic(basic) => format!("{basic:?}"),
    };
    RsswindError::CssParse {
        message,
        line: location.line.saturating_add(1),
        column: location.column,
    }
}
