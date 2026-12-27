//! Selector specificity helper for the pure `DevTools` CSS cascade inspector.

use crate::css::Specificity;

pub(super) fn selector_list_specificity(selector_list: &str) -> Specificity {
    let mut best = Specificity::default();
    for sel in selector_list.split(',') {
        let mut spec = Specificity::default();
        let bytes = sel.as_bytes();
        let mut i = 0_usize;
        while i < bytes.len() {
            match bytes[i] {
                b'#' => {
                    spec.ids = spec.ids.saturating_add(1);
                    i += 1;
                    while i < bytes.len() && is_ident_byte(bytes[i]) {
                        i += 1;
                    }
                }
                b'.' | b':' => {
                    i += if bytes[i] == b':' && bytes.get(i + 1) == Some(&b':') {
                        2
                    } else {
                        1
                    };
                    let start = i;
                    while i < bytes.len() && is_ident_byte(bytes[i]) {
                        i += 1;
                    }
                    if sel[start..i].eq_ignore_ascii_case("where") {
                        while i < bytes.len() && bytes[i] != b')' {
                            i += 1;
                        }
                    } else {
                        spec.classes = spec.classes.saturating_add(1);
                    }
                }
                b'[' => {
                    spec.classes = spec.classes.saturating_add(1);
                    while i < bytes.len() && bytes[i] != b']' {
                        i += 1;
                    }
                    i += 1;
                }
                b if b.is_ascii_alphabetic() => {
                    spec.elements = spec.elements.saturating_add(1);
                    while i < bytes.len() && is_ident_byte(bytes[i]) {
                        i += 1;
                    }
                }
                _ => i += 1,
            }
        }
        best = best.max(spec);
    }
    best
}

const fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'-' || b == b'_'
}
