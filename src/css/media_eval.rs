//! Low-level media/container query branch, range, and keyword parsing helpers.

use super::media::{MediaEnv, PointerKind};
use super::units::parse_length;

pub(super) fn condition_queries_block_size(cond: &str) -> bool {
    let lower = cond.to_ascii_lowercase();
    lower.contains("height") || lower.contains("block-size")
}

pub(super) fn eval_query_branch(
    branch: &str,
    env: &MediaEnv,
    container_dims: Option<(f32, f32)>,
) -> bool {
    if branch.is_empty() || branch.eq_ignore_ascii_case("all") {
        return true;
    }
    if let Some(rest) =
        branch.get(..4).filter(|p| p.eq_ignore_ascii_case("not ")).map(|_| &branch[4..])
    {
        return !eval_query_branch(rest.trim(), env, container_dims);
    }
    let mut parts = split_logic_keyword(branch, "or");
    if parts.len() > 1 {
        return parts.drain(..).any(|p| eval_query_branch(&p, env, container_dims));
    }
    let and_parts = split_logic_keyword(branch, "and");
    and_parts.iter().all(|p| eval_feature_atom(p.trim(), env, container_dims))
}

fn eval_feature_atom(atom: &str, env: &MediaEnv, container_dims: Option<(f32, f32)>) -> bool {
    let lower = atom.to_ascii_lowercase();
    if matches!(lower.as_str(), "all" | "screen" | "only screen") {
        return true;
    }
    if lower == "print" {
        return false;
    }
    let Some(inner) = strip_outer_parens(atom) else {
        return false;
    };
    let inner_trimmed = inner.trim();
    if inner_trimmed.contains(" and ") || inner_trimmed.contains(" or ") {
        return eval_query_branch(inner_trimmed, env, container_dims);
    }
    if let Some((feature, value)) = inner_trimmed.split_once(':') {
        return eval_colon_feature(
            &feature.trim().to_ascii_lowercase(),
            &value.trim().to_ascii_lowercase(),
            env,
            container_dims,
        );
    }
    eval_range_feature(inner_trimmed, env, container_dims)
}

fn eval_colon_feature(
    feature: &str,
    value: &str,
    env: &MediaEnv,
    container_dims: Option<(f32, f32)>,
) -> bool {
    let ctx = env.unit_context(16.0, 16.0);
    let (w, h) = container_dims.unwrap_or((env.viewport_width, env.viewport_height));
    match feature {
        "hover" | "any-hover" => match value {
            "hover" => env.hover,
            "none" => !env.hover,
            _ => false,
        },
        "pointer" => pointer_matches(value, env.pointer),
        "any-pointer" => env.any_pointer.iter().any(|p| pointer_matches(value, *p)),
        "prefers-color-scheme" => {
            (value == "dark" && env.prefers_dark) || (value == "light" && !env.prefers_dark)
        }
        "prefers-reduced-motion" => {
            (value == "reduce" && env.prefers_reduced_motion)
                || (value == "no-preference" && !env.prefers_reduced_motion)
        }
        "min-width" | "min-inline-size" => parse_length(value, ctx).is_some_and(|v| w >= v),
        "max-width" | "max-inline-size" => parse_length(value, ctx).is_some_and(|v| w <= v),
        "min-height" | "min-block-size" => parse_length(value, ctx).is_some_and(|v| h >= v),
        "max-height" | "max-block-size" => parse_length(value, ctx).is_some_and(|v| h <= v),
        "width" | "inline-size" => parse_length(value, ctx).is_some_and(|v| (w - v).abs() <= 0.5),
        "height" | "block-size" => parse_length(value, ctx).is_some_and(|v| (h - v).abs() <= 0.5),
        "orientation" => match value {
            "portrait" => h >= w,
            "landscape" => w > h,
            _ => false,
        },
        _ => false,
    }
}

fn eval_range_feature(expr: &str, env: &MediaEnv, container_dims: Option<(f32, f32)>) -> bool {
    let ctx = env.unit_context(16.0, 16.0);
    let (w, h) = container_dims.unwrap_or((env.viewport_width, env.viewport_height));
    let resolve_axis = |name: &str| -> Option<f32> {
        match name.to_ascii_lowercase().as_str() {
            "width" | "inline-size" => Some(w),
            "height" | "block-size" => Some(h),
            _ => None,
        }
    };
    let tokens: Vec<&str> = expr.split_whitespace().collect();
    if tokens.len() == 3 {
        let (lhs, op, rhs) = (tokens[0], tokens[1], tokens[2]);
        if let (Some(a), Some(b)) = (resolve_axis(lhs), parse_length(rhs, ctx)) {
            return cmp_op(a, op, b);
        }
        if let (Some(a), Some(b)) = (parse_length(lhs, ctx), resolve_axis(rhs)) {
            return cmp_op(a, op, b);
        }
    } else if tokens.len() == 5
        && let (Some(lo), Some(axis), Some(hi)) =
            (parse_length(tokens[0], ctx), resolve_axis(tokens[2]), parse_length(tokens[4], ctx))
    {
        return cmp_op(lo, tokens[1], axis) && cmp_op(axis, tokens[3], hi);
    }
    false
}

fn cmp_op(a: f32, op: &str, b: f32) -> bool {
    match op {
        "<" => a < b,
        "<=" => a <= b,
        ">" => a > b,
        ">=" => a >= b,
        "=" => (a - b).abs() <= 0.5,
        _ => false,
    }
}

fn pointer_matches(value: &str, actual: PointerKind) -> bool {
    matches!(
        (value, actual),
        ("fine", PointerKind::Fine) | ("coarse", PointerKind::Coarse) | ("none", PointerKind::None)
    )
}

fn strip_outer_parens(s: &str) -> Option<&str> {
    let trimmed = s.trim();
    if !trimmed.starts_with('(') || !trimmed.ends_with(')') {
        return None;
    }
    let mut depth = 0_usize;
    for (idx, ch) in trimmed.char_indices() {
        depth = match ch {
            '(' => depth + 1,
            ')' if depth == 1 && idx != trimmed.len() - 1 => return None,
            ')' => depth - 1,
            _ => depth,
        };
    }
    (depth == 0).then(|| &trimmed[1..trimmed.len() - 1])
}

fn split_logic_keyword(input: &str, kw: &str) -> Vec<String> {
    let (mut out, mut depth, mut start, mut i) = (Vec::new(), 0_usize, 0_usize, 0_usize);
    let (bytes, kw_bytes) = (input.as_bytes(), kw.as_bytes());
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'(' {
            depth += 1;
        } else if b == b')' {
            depth = depth.saturating_sub(1);
        } else if depth == 0
            && i + kw_bytes.len() <= bytes.len()
            && bytes[i..i + kw_bytes.len()].eq_ignore_ascii_case(kw_bytes)
            && (i == 0 || bytes[i - 1].is_ascii_whitespace())
            && bytes.get(i + kw_bytes.len()).is_none_or(u8::is_ascii_whitespace)
        {
            out.push(input[start..i].trim().to_owned());
            i += kw_bytes.len();
            start = i;
            continue;
        }
        i += 1;
    }
    out.push(input[start..].trim().to_owned());
    out
}
