//! Zero-dependency compile-time Tailwind CSS v4 class validation macros for `rsswind`.
//!
//! These macros validate Tailwind v4 token, variant, and bracket grammar at compile time
//! without pulling in `syn`, `quote`, or `proc-macro2`. Full CSS rule expansion happens
//! at runtime via `rsswind::css::expand_utility_class`.
//!
//! Variant prefixes match `rsswind`'s `tw_expand_variants` allowlist plus `starting`.

extern crate proc_macro;

mod validate;

use proc_macro::{Delimiter, Literal, Span, TokenStream, TokenTree};

/// Validates a Tailwind CSS v4 class string literal at compile time and returns it unchanged.
///
/// Checks balanced `[...]` / `(...)` delimiters, non-empty arbitrary values, `!important`
/// placement, disallowed control characters, and `rsswind`'s supported variant prefix list.
/// Full CSS rule generation is performed at runtime by `rsswind`.
#[proc_macro]
pub fn tw(input: TokenStream) -> TokenStream {
    let span = Span::call_site();
    let literal = match parse_single_string_literal(input, span) {
        Ok(lit) => lit,
        Err((err_span, msg)) => return compile_error(err_span, &msg),
    };
    if let Err(msg) = validate::validate_class_list(&literal.value) {
        return compile_error(literal.span, &msg);
    }
    TokenStream::from(TokenTree::Literal(Literal::string(&literal.value)))
}

/// Validates one or more comma-separated Tailwind CSS v4 class string literals at compile
/// time and joins their non-empty segments with single ASCII spaces into a `&'static str`.
///
/// Trailing commas are accepted. Full CSS rule generation is performed at runtime by `rsswind`.
#[proc_macro]
pub fn css_classes(input: TokenStream) -> TokenStream {
    let span = Span::call_site();
    let literals = match parse_string_literal_list(input, span) {
        Ok(list) => list,
        Err((err_span, msg)) => return compile_error(err_span, &msg),
    };

    let mut joined = Vec::new();
    for lit in literals {
        if let Err(msg) = validate::validate_class_list(&lit.value) {
            return compile_error(lit.span, &msg);
        }
        joined.extend(lit.value.split_whitespace().map(str::to_owned));
    }
    let out = joined.join(" ");
    TokenStream::from(TokenTree::Literal(Literal::string(&out)))
}

struct ParsedString {
    value: String,
    span: Span,
}

fn parse_single_string_literal(
    input: TokenStream,
    call_span: Span,
) -> Result<ParsedString, (Span, String)> {
    let mut iter = input.into_iter();
    let Some(first) = iter.next() else {
        return Err((call_span, "expected a string literal".to_owned()));
    };
    let parsed = parse_string_token(&first)?;
    if let Some(extra) = iter.next() {
        return Err((
            extra.span(),
            "expected a single string literal; use `css_classes!` for multiple literals".to_owned(),
        ));
    }
    Ok(parsed)
}

fn parse_string_literal_list(
    input: TokenStream,
    call_span: Span,
) -> Result<Vec<ParsedString>, (Span, String)> {
    let mut items = Vec::new();
    let mut expect_literal = true;

    for token in input {
        if expect_literal {
            items.push(parse_string_token(&token)?);
            expect_literal = false;
        } else if matches!(&token, TokenTree::Punct(p) if p.as_char() == ',') {
            expect_literal = true;
        } else {
            return Err((token.span(), "expected `,` between string literals".to_owned()));
        }
    }
    if items.is_empty() {
        return Err((call_span, "expected at least one string literal".to_owned()));
    }
    Ok(items)
}

fn parse_string_token(token: &TokenTree) -> Result<ParsedString, (Span, String)> {
    let span = token.span();
    let TokenTree::Literal(lit) = token else {
        return Err((span, "expected a string literal".to_owned()));
    };
    let raw = lit.to_string();
    let value = unescape_string_literal(&raw)
        .ok_or_else(|| (span, format!("expected a string literal, found `{raw}`")))?;
    Ok(ParsedString {
        value,
        span,
    })
}

fn unescape_string_literal(raw: &str) -> Option<String> {
    if let Some(inner) = raw.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
        return unescape_quoted(inner);
    }
    let rest = raw.strip_prefix('r')?;
    let hash_count = rest.bytes().take_while(|&b| b == b'#').count();
    let after_hashes = rest.get(hash_count..)?;
    let inner = after_hashes.strip_prefix('"')?;
    let suffix = format!("\"{}", "#".repeat(hash_count));
    inner.strip_suffix(&suffix).map(str::to_owned)
}

fn unescape_quoted(inner: &str) -> Option<String> {
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        let esc = chars.next()?;
        match esc {
            '\\' => out.push('\\'),
            '"' => out.push('"'),
            '\'' => out.push('\''),
            'n' => out.push('\n'),
            'r' => out.push('\r'),
            't' => out.push('\t'),
            '0' => out.push('\0'),
            'u' => out.push(parse_unicode_escape(&mut chars)?),
            'x' => out.push(parse_hex_escape(&mut chars)?),
            '\n' => skip_line_continuation(&mut chars),
            _ => return None,
        }
    }
    Some(out)
}

fn parse_unicode_escape(chars: &mut std::str::Chars<'_>) -> Option<char> {
    if chars.next()? != '{' {
        return None;
    }
    let mut code = 0_u32;
    let mut digits = 0_usize;
    for ch in chars.by_ref() {
        if ch == '}' {
            return (digits > 0).then(|| char::from_u32(code)).flatten();
        }
        let digit = ch.to_digit(16)?;
        digits += 1;
        if digits > 6 {
            return None;
        }
        code = (code << 4) | digit;
    }
    None
}

fn parse_hex_escape(chars: &mut std::str::Chars<'_>) -> Option<char> {
    let hi = chars.next()?.to_digit(16)?;
    let lo = chars.next()?.to_digit(16)?;
    let value = (hi << 4) | lo;
    (value <= 0x7f).then(|| char::from_u32(value)).flatten()
}

fn skip_line_continuation(chars: &mut std::str::Chars<'_>) {
    while let Some(ch) = chars.clone().next() {
        if ch.is_whitespace() {
            let _ = chars.next();
        } else {
            break;
        }
    }
}

fn compile_error(span: Span, message: &str) -> TokenStream {
    let mut ident = TokenTree::Ident(proc_macro::Ident::new("compile_error", span));
    ident.set_span(span);
    let mut bang = TokenTree::Punct(proc_macro::Punct::new('!', proc_macro::Spacing::Alone));
    bang.set_span(span);
    let mut lit = Literal::string(message);
    lit.set_span(span);
    let mut group = TokenTree::Group(proc_macro::Group::new(
        Delimiter::Parenthesis,
        TokenStream::from(TokenTree::Literal(lit)),
    ));
    group.set_span(span);
    TokenStream::from_iter([ident, bang, group])
}

#[cfg(test)]
mod tests {
    use super::validate::{validate_class_list, validate_token};

    #[test]
    fn accepts_valid_tailwind_v4_tokens() {
        let samples = [
            "flex items-center gap-3 p-4",
            "hover:bg-blue-500/80 focus-visible:ring-2",
            "dark:sm:max-lg:text-[13px] @md:grid-cols-2",
            "group-hover:opacity-100 peer-checked:bg-[#1a2b3c]",
            "data-[state=open]:block aria-expanded:flex aria-[busy=true]:opacity-50",
            "not-[.hidden]:block has-[>svg]:gap-1 supports-[display:grid]:grid",
            "starting:opacity-0 before:content-['hi'] after:block marker:text-red-500",
            "!mt-0 mb-2! -translate-x-1/2 w-[calc(100%-1rem)]",
            "*:px-2 **:text-sm rtl:text-right ltr:text-left",
        ];
        for sample in samples {
            assert_eq!(validate_class_list(sample), Ok(()), "sample: {sample}");
        }
    }

    #[test]
    fn rejects_invalid_tokens() {
        assert!(validate_token("flex:").is_err());
        assert!(validate_token(":flex").is_err());
        assert!(validate_token("hover::flex").is_err());
        assert!(validate_token("bogus-variant:flex").is_err());
        assert!(validate_token("w-[12px").is_err());
        assert!(validate_token("w-12px]").is_err());
        assert!(validate_token("w-[calc(100%]").is_err());
        assert!(validate_token("w-[]").is_err());
        assert!(validate_token("!").is_err());
        assert!(validate_token("mt!2").is_err());
        assert!(validate_class_list("flex\0gap-2").is_err());
        assert!(validate_token("flex;color:red").is_err());
    }
}
