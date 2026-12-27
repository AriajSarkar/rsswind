//! CSS Color 4 named color lookup reusing `color::parse_color` plus `grey` spelling aliases.

use crate::ir::Color;

/// Resolves all 148 standard CSS Color 4 named colors (plus `transparent`).
///
/// Reuses `color::parse_color`'s built-in 142-entry table (all unique CSS Color 4 keywords
/// including `aqua`/`cyan`, `fuchsia`/`magenta`, `rebeccapurple`, and `transparent`) and maps
/// the 7 `grey` spelling aliases to their `gray` counterparts.
pub(super) fn named_color(name: &str) -> Option<Color> {
    if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    let canonical = match name {
        "grey" => "gray",
        "darkgrey" => "darkgray",
        "dimgrey" => "dimgray",
        "lightgrey" => "lightgray",
        "lightslategrey" => "lightslategray",
        "slategrey" => "slategray",
        "darkslategrey" => "darkslategray",
        other => other,
    };
    let srgb = color::parse_color(canonical).ok()?.to_alpha_color::<color::Srgb>();
    let [r, g, b, a] = srgb.components;
    Some(Color::from_srgb(r, g, b, a))
}
