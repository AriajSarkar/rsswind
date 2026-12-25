//! Declaration, keyframe, layer, container, `@custom-variant`, and `@property` parser helpers.

use cssparser::{
    AtRuleParser, CowRcStr, DeclarationParser, Delimiter, ParseError, Parser, ParserState,
    QualifiedRuleParser, RuleBodyItemParser, RuleBodyParser, StyleSheetParser, parse_important,
};

use super::media::{ContainerQuery, CustomVariant};
use super::{Declaration, KeyframeStop, PropertyRule};

struct DeclarationListParser;

impl<'i> DeclarationParser<'i> for DeclarationListParser {
    type Declaration = Declaration;
    type Error = &'static str;

    fn parse_value(
        &mut self,
        name: CowRcStr<'i>,
        input: &mut Parser<'i>,
        _declaration_start: &ParserState,
    ) -> Result<Self::Declaration, ParseError<Self::Error>> {
        let start = input.position();
        input.parse_until_before(Delimiter::Bang, |nested| {
            while nested.next().is_ok() {}
            Ok::<_, ParseError<Self::Error>>(())
        })?;
        let value = input.slice_from(start).trim().to_owned();
        if value.is_empty() {
            return Err(ParseError::custom("empty declaration value"));
        }
        let important = if input.is_exhausted() {
            false
        } else {
            parse_important(input)?;
            input.expect_exhausted()?;
            true
        };
        Ok(Declaration {
            property: name.as_ref().to_owned(),
            value,
            important,
        })
    }
}

impl AtRuleParser<'_> for DeclarationListParser {
    type Prelude = ();
    type AtRule = Declaration;
    type Error = &'static str;
}

impl QualifiedRuleParser<'_> for DeclarationListParser {
    type Prelude = ();
    type QualifiedRule = Declaration;
    type Error = &'static str;
}

impl RuleBodyItemParser<'_, Declaration, &'static str> for DeclarationListParser {
    fn parse_declarations(&self) -> bool {
        true
    }

    fn parse_qualified(&self) -> bool {
        false
    }
}

struct KeyframesParser;

impl AtRuleParser<'_> for KeyframesParser {
    type Prelude = ();
    type AtRule = KeyframeStop;
    type Error = &'static str;
}

impl<'i> QualifiedRuleParser<'i> for KeyframesParser {
    type Prelude = String;
    type QualifiedRule = KeyframeStop;
    type Error = &'static str;

    fn parse_prelude(
        &mut self,
        input: &mut Parser<'i>,
    ) -> Result<Self::Prelude, ParseError<Self::Error>> {
        Ok(take_remaining(input).to_owned())
    }

    fn parse_block(
        &mut self,
        offset: Self::Prelude,
        _start: &ParserState,
        input: &mut Parser<'i>,
    ) -> Result<Self::QualifiedRule, ParseError<Self::Error>> {
        Ok(KeyframeStop {
            offset,
            declarations: parse_declarations(input)?,
        })
    }
}

pub(super) fn take_remaining<'i>(input: &mut Parser<'i>) -> &'i str {
    let start = input.position();
    while input.next().is_ok() {}
    input.slice_from(start).trim()
}

pub(super) fn parse_keyframes(
    input: &mut Parser<'_>,
) -> Result<Vec<KeyframeStop>, ParseError<&'static str>> {
    let mut kf = KeyframesParser;
    let mut stops = Vec::new();
    for item in StyleSheetParser::new(input, &mut kf) {
        match item {
            Ok(stop) => stops.push(stop),
            Err((err, _slice, _location)) => return Err(err),
        }
    }
    Ok(stops)
}

pub(super) fn parse_layer_names(
    input: &mut Parser<'_>,
) -> Result<Vec<String>, ParseError<&'static str>> {
    let mut names = Vec::new();
    while !input.is_exhausted() {
        let start = input.position();
        input.parse_until_before(Delimiter::Comma, |nested| {
            while nested.next().is_ok() {}
            Ok::<_, ParseError<&'static str>>(())
        })?;
        let name = input.slice_from(start).trim();
        if !name.is_empty() {
            names.push(name.to_owned());
        }
        if !input.is_exhausted() {
            input.expect_comma()?;
        }
    }
    Ok(names)
}

pub(super) fn parse_container_prelude(raw: &str) -> ContainerQuery {
    if let Some(pos) = raw.find('(') {
        let name = raw[..pos].trim();
        ContainerQuery {
            name: (!name.is_empty()).then(|| name.to_owned()),
            condition: raw[pos..].trim().to_owned(),
        }
    } else {
        ContainerQuery {
            name: None,
            condition: raw.trim().to_owned(),
        }
    }
}

pub(super) fn parse_custom_variant_prelude(raw: &str) -> Option<CustomVariant> {
    let (name, rest) = raw.split_once(char::is_whitespace)?;
    let trimmed = rest.trim();
    let template = trimmed
        .strip_prefix('(')
        .and_then(|s| s.strip_suffix(')'))
        .unwrap_or(trimmed)
        .trim();
    if name.is_empty() || template.is_empty() {
        return None;
    }
    Some(CustomVariant {
        name: name.to_owned(),
        selector_template: template.to_owned(),
    })
}

pub(super) fn parse_property_rule(name: String, decls: Vec<Declaration>) -> PropertyRule {
    let mut syntax = "*".to_owned();
    let mut inherits = false;
    let mut initial_value = None;
    for d in decls {
        match d.property.to_ascii_lowercase().as_str() {
            "syntax" => d.value.trim_matches(|c| c == '"' || c == '\'').clone_into(&mut syntax),
            "inherits" => inherits = d.value.eq_ignore_ascii_case("true"),
            "initial-value" => initial_value = Some(d.value),
            _ => {}
        }
    }
    PropertyRule {
        name,
        syntax,
        inherits,
        initial_value,
    }
}

pub(super) fn parse_declarations(
    input: &mut Parser<'_>,
) -> Result<Vec<Declaration>, ParseError<&'static str>> {
    let mut decl_parser = DeclarationListParser;
    let mut declarations = Vec::new();
    for item in RuleBodyParser::new(input, &mut decl_parser) {
        match item {
            Ok(decl) => declarations.push(decl),
            Err((err, _slice, _location)) => return Err(err),
        }
    }
    Ok(declarations)
}
