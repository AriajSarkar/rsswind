//! Selector combinator tokenizer, attribute matching, identifier and byte-scanning helpers.

use std::borrow::Cow;

use super::media::{CustomVariant, expand_custom_variant};
use super::selector::ElementState;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Combinator {
    None,
    Descendant,
    Child,
    AdjacentSibling,
    GeneralSibling,
}

/// Iterates top-level comma-separated selector slices without allocating.
pub(super) fn for_each_top_level_comma<'a>(input: &'a str, mut f: impl FnMut(&'a str)) {
    if !input.contains(',') {
        f(input.trim());
        return;
    }
    let bytes = input.as_bytes();
    let (mut depth, mut start) = (0_usize, 0_usize);
    for (idx, &b) in bytes.iter().enumerate() {
        match b {
            b'(' | b'[' => depth += 1,
            b')' | b']' => depth = depth.saturating_sub(1),
            b',' if depth == 0 => {
                let seg = input[start..idx].trim();
                if !seg.is_empty() {
                    f(seg);
                }
                start = idx + 1;
            }
            _ => {}
        }
    }
    let tail = input[start..].trim();
    if !tail.is_empty() {
        f(tail);
    }
}

pub(super) fn has_combinator_byte(sel: &str) -> bool {
    sel.bytes().any(|b| b.is_ascii_whitespace() || matches!(b, b'>' | b'+' | b'~'))
}

pub(super) fn match_attr(elem: &ElementState, expr: &str) -> bool {
    let trimmed = expr.trim();
    for (op, mode) in [("~=", 1), ("^=", 2), ("$=", 3), ("*=", 4), ("=", 0)] {
        if let Some((k, v)) = trimmed.split_once(op) {
            let expected = v.trim().trim_matches(|c| c == '"' || c == '\'');
            let Some(actual) = elem.attrs.get(k.trim()) else {
                return false;
            };
            return match mode {
                0 => actual == expected,
                1 => actual.split_whitespace().any(|t| t == expected),
                2 => actual.starts_with(expected),
                3 => actual.ends_with(expected),
                _ => actual.contains(expected),
            };
        }
    }
    elem.attrs.contains_key(trimmed)
}

/// Splits a selector containing combinators into `(combinator_after, compound_slice)` pairs.
pub(super) fn tokenize_combinators(sel: &str) -> Vec<(Combinator, &str)> {
    let mut out = Vec::new();
    let bytes = sel.as_bytes();
    let (mut depth, mut pending_ws) = (0_usize, false);
    let (mut start, mut end, mut i) = (0_usize, 0_usize, 0_usize);
    while i < bytes.len() {
        match bytes[i] {
            b'\\' if i + 1 < bytes.len() => {
                if pending_ws && end > start {
                    out.push((Combinator::Descendant, &sel[start..end]));
                    start = i;
                } else if end == start {
                    start = i;
                }
                pending_ws = false;
                i += 2;
                end = i;
                continue;
            }
            b'(' | b'[' => {
                if end == start {
                    start = i;
                }
                depth += 1;
                pending_ws = false;
                end = i + 1;
            }
            b')' | b']' => {
                depth = depth.saturating_sub(1);
                end = i + 1;
            }
            b if depth == 0 && matches!(b, b'>' | b'+' | b'~') => {
                if end > start {
                    let comb = match b {
                        b'>' => Combinator::Child,
                        b'+' => Combinator::AdjacentSibling,
                        _ => Combinator::GeneralSibling,
                    };
                    out.push((comb, &sel[start..end]));
                }
                pending_ws = false;
                start = i + 1;
                end = start;
            }
            b if depth == 0 && b.is_ascii_whitespace() => {
                pending_ws = true;
                if end == start {
                    start = i + 1;
                    end = start;
                }
            }
            _ => {
                if pending_ws && end > start {
                    out.push((Combinator::Descendant, &sel[start..end]));
                    start = i;
                } else if end == start {
                    start = i;
                }
                pending_ws = false;
                end = i + 1;
            }
        }
        i += 1;
    }
    if end > start {
        out.push((Combinator::None, &sel[start..end]));
    }
    out
}

/// Reads a CSS identifier starting at byte offset `start`, borrowing when unescaped.
pub(super) fn read_ident(s: &str, start: usize) -> (Cow<'_, str>, usize) {
    let bytes = s.as_bytes();
    let mut i = start;
    let mut escaped: Option<String> = None;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\\' && i + 1 < bytes.len() {
            let buf = escaped.get_or_insert_with(|| s[start..i].to_owned());
            let mut ch_iter = s[i + 1..].chars();
            if let Some(ch) = ch_iter.next() {
                buf.push(ch);
                i += 1 + ch.len_utf8();
            } else {
                break;
            }
        } else if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_') {
            if let Some(buf) = &mut escaped {
                buf.push(b as char);
            }
            i += 1;
        } else {
            break;
        }
    }
    match escaped {
        Some(buf) => (Cow::Owned(buf), i),
        None => (Cow::Borrowed(&s[start..i]), i),
    }
}

/// Reads balanced ASCII `open`/`close` delimited contents starting at byte offset `start`.
pub(super) fn read_balanced(s: &str, start: usize, open: u8, close: u8) -> Option<(&str, usize)> {
    let bytes = s.as_bytes();
    let mut depth = 0_usize;
    let mut i = start;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\\' && i + 1 < bytes.len() {
            i += 2;
            continue;
        }
        if b == open {
            depth += 1;
        } else if b == close {
            depth -= 1;
            if depth == 0 {
                return Some((&s[start + 1..i], i + 1));
            }
        }
        i += 1;
    }
    None
}

pub(super) fn unescape_css(s: &str) -> Cow<'_, str> {
    if !s.contains('\\') {
        return Cow::Borrowed(s);
    }
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\'
            && let Some(next) = chars.next()
        {
            out.push(next);
        } else {
            out.push(ch);
        }
    }
    Cow::Owned(out)
}

pub(super) fn maybe_expand_variant(selector: &str, variants: &[CustomVariant]) -> Option<String> {
    if variants.is_empty() || !selector.starts_with('.') {
        return None;
    }
    let unescaped = unescape_css(&selector[1..]);
    for v in variants {
        if unescaped
            .strip_prefix(v.name.as_str())
            .is_some_and(|rest| rest.starts_with(':'))
        {
            return Some(expand_custom_variant(v, selector));
        }
    }
    None
}
