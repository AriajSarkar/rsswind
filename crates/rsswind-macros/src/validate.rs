//! Pure Tailwind CSS v4 token, variant, and bracket syntax validation.
//!
//! Shared directly between the proc-macro crate entrypoints and unit tests.
//! This validates syntactic token structure and `rsswind`'s variant prefix
//! allowlist (`src/css/tw_expand_variants.rs` + `starting`); full CSS rule
//! expansion happens at runtime via `rsswind::css::expand_utility_class`.

/// Exact static variants accepted by `rsswind`'s Tailwind v4 variant parser.
const STATIC_VARIANTS: &[&str] = &[
    "hover",
    "focus",
    "focus-within",
    "focus-visible",
    "active",
    "disabled",
    "enabled",
    "checked",
    "indeterminate",
    "required",
    "invalid",
    "valid",
    "read-only",
    "open",
    "first",
    "last",
    "only",
    "odd",
    "even",
    "first-of-type",
    "last-of-type",
    "only-of-type",
    "placeholder-shown",
    "empty",
    "selection",
    "placeholder",
    "*",
    "**",
    "rtl",
    "ltr",
    "before",
    "after",
    "marker",
    "starting",
    "dark",
    "motion-reduce",
    "motion-safe",
    "any-hover",
    "pointer-fine",
    "pointer-coarse",
    "any-pointer-fine",
    "any-pointer-coarse",
    "sm",
    "md",
    "lg",
    "xl",
    "2xl",
    "max-sm",
    "max-md",
    "max-lg",
    "max-xl",
    "max-2xl",
    "@sm",
    "@md",
    "@lg",
    "@xl",
    "@2xl",
    "@3xl",
    "@4xl",
    "@max-sm",
    "@max-md",
    "@max-lg",
    "@max-xl",
    "@max-2xl",
    "@max-3xl",
    "@max-4xl",
    "group-hover",
    "group-focus",
    "group-focus-visible",
    "group-focus-within",
    "group-active",
    "group-disabled",
    "peer-hover",
    "peer-checked",
    "peer-focus",
    "peer-disabled",
    "peer-invalid",
];

/// Validates a whitespace-separated Tailwind v4 class string.
///
/// # Errors
///
/// Returns a concise diagnostic message describing the first invalid token.
pub(crate) fn validate_class_list(input: &str) -> Result<(), String> {
    if let Some(ch) = input.chars().find(|ch| is_disallowed_control(*ch)) {
        return Err(format!("disallowed control character U+{:04X} in class list", u32::from(ch)));
    }
    for token in input.split_whitespace() {
        validate_token(token)?;
    }
    Ok(())
}

/// Validates a single non-empty Tailwind v4 utility token.
pub(crate) fn validate_token(token: &str) -> Result<(), String> {
    if token.is_empty() {
        return Err("empty class token".to_owned());
    }
    if token.ends_with(':') {
        return Err(format!("trailing `:` in class token `{token}`"));
    }

    let (variants, core_raw) = split_variants(token)?;
    for variant in variants {
        if variant.is_empty() {
            return Err(format!("empty variant segment in class token `{token}`"));
        }
        if !is_known_variant(variant) {
            return Err(format!("unknown Tailwind variant `{variant}:` in class token `{token}`"));
        }
    }

    let core = strip_important(core_raw);
    if core.is_empty() {
        return Err(format!("missing utility name in class token `{token}`"));
    }
    if core.contains('!') {
        return Err(format!(
            "unexpected `!` inside utility name `{core}` in class token `{token}`"
        ));
    }
    validate_core_syntax(token, core)
}

fn split_variants(token: &str) -> Result<(Vec<&str>, &str), String> {
    let mut parts = Vec::new();
    let mut start = 0_usize;
    let mut stack = Vec::new();

    for (idx, ch) in token.char_indices() {
        match ch {
            '[' | '(' => stack.push(ch),
            ']' => {
                if stack.pop() != Some('[') {
                    return Err(format!("unbalanced `]` in class token `{token}`"));
                }
            }
            ')' => {
                if stack.pop() != Some('(') {
                    return Err(format!("unbalanced `)` in class token `{token}`"));
                }
            }
            ':' if stack.is_empty() => {
                parts.push(&token[start..idx]);
                start = idx + 1;
            }
            _ => {}
        }
    }
    if let Some(open) = stack.pop() {
        return Err(format!("unclosed `{open}` in class token `{token}`"));
    }
    Ok((parts, &token[start..]))
}

fn is_known_variant(variant: &str) -> bool {
    if STATIC_VARIANTS.contains(&variant) {
        return true;
    }
    for prefix in ["data-[", "aria-[", "not-[", "has-[", "supports-["] {
        if let Some(inner) = variant.strip_prefix(prefix).and_then(|s| s.strip_suffix(']')) {
            return !inner.is_empty() && has_balanced_delims(inner);
        }
    }
    if let Some(aria) = variant.strip_prefix("aria-") {
        return !aria.is_empty() && aria.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    }
    false
}

fn validate_core_syntax(token: &str, core: &str) -> Result<(), String> {
    let mut in_bracket = 0_usize;
    let mut in_paren = 0_usize;
    let mut bracket_start: Option<usize> = None;

    for (idx, ch) in core.char_indices() {
        if is_disallowed_control(ch) {
            return Err(format!("control character in class token `{token}`"));
        }
        match ch {
            '[' => {
                if in_bracket == 0 {
                    bracket_start = Some(idx);
                }
                in_bracket += 1;
            }
            ']' => {
                in_bracket -= 1;
                if in_bracket == 0
                    && let Some(start) = bracket_start.take()
                    && core[start + 1..idx].is_empty()
                {
                    return Err(format!("empty `[]` value in class token `{token}`"));
                }
            }
            '(' => in_paren += 1,
            ')' => in_paren -= 1,
            _ if in_bracket == 0 && in_paren == 0 && !is_valid_bare_char(ch) => {
                return Err(format!("invalid character `{ch}` in class token `{token}`"));
            }
            _ => {}
        }
    }
    Ok(())
}

fn has_balanced_delims(text: &str) -> bool {
    let mut stack = Vec::new();
    for ch in text.chars() {
        match ch {
            '[' | '(' => stack.push(ch),
            ']' if stack.pop() != Some('[') => return false,
            ')' if stack.pop() != Some('(') => return false,
            _ => {}
        }
    }
    stack.is_empty()
}

fn strip_important(core: &str) -> &str {
    if let Some(rest) = core.strip_prefix('!') {
        rest
    } else if let Some(rest) = core.strip_suffix('!') {
        rest
    } else {
        core
    }
}

#[inline]
fn is_valid_bare_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric()
        || matches!(ch, '-' | '_' | '/' | '.' | '%' | '@' | '#' | ',' | '*' | '+')
}

#[inline]
fn is_disallowed_control(ch: char) -> bool {
    ch.is_control() && !matches!(ch, '\t' | '\n' | '\r')
}
