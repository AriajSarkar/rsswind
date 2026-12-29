//! Bounded, scoped CSS atom interner (`CssAtom`) preventing global leaks and `DoS` growth.

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

/// Maximum number of interned atoms permitted in a single [`CssInterner`].
pub const MAX_INTERNED_ATOMS: usize = 16_384;

/// Maximum total string byte payload retained in a single [`CssInterner`] (`512 KiB`).
pub const MAX_INTERNED_BYTES: usize = 512 * 1024;

/// Compact copyable identifier for an interned CSS class, custom property, or selector atom.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CssAtom(u32);

impl CssAtom {
    /// Returns the raw zero-based index of this atom.
    #[must_use]
    pub const fn index(self) -> usize {
        self.0 as usize
    }
}

/// Deterministic FNV-1a 64-bit hasher for fast, reproducible CSS token hashing.
#[derive(Default)]
pub struct FnvHasher(u64);

impl Hasher for FnvHasher {
    fn write(&mut self, bytes: &[u8]) {
        let mut state = if self.0 == 0 {
            0xcbf2_9ce4_8422_2325_u64
        } else {
            self.0
        };
        for &byte in bytes {
            state ^= u64::from(byte);
            state = state.wrapping_mul(0x0100_0000_01b3_u64);
        }
        self.0 = state;
    }

    fn finish(&self) -> u64 {
        if self.0 == 0 {
            0xcbf2_9ce4_8422_2325_u64
        } else {
            self.0
        }
    }
}

/// Computes a deterministic 64-bit FNV-1a hash for `s`.
#[must_use]
pub fn hash_token(s: &str) -> u64 {
    let mut h = FnvHasher::default();
    h.write(s.as_bytes());
    h.finish()
}

/// Scoped, byte-budgeted string interner for CSS classes and property names.
///
/// Once [`MAX_INTERNED_ATOMS`] or [`MAX_INTERNED_BYTES`] is reached, new unknown tokens return
/// `None` so callers fall back cleanly to un-interned `&str` handling without unbounded growth.
#[derive(Debug, Clone, Default)]
pub struct CssInterner {
    atoms: Vec<Box<str>>,
    by_hash: HashMap<u64, Vec<CssAtom>, BuildHasherDefault<FnvHasher>>,
    byte_count: usize,
}

impl CssInterner {
    /// Creates an empty interner.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Interns `text` or returns an existing [`CssAtom`]; returns `None` if budget is full.
    pub fn intern(&mut self, text: &str) -> Option<CssAtom> {
        let digest = hash_token(text);
        if let Some(bucket) = self.by_hash.get(&digest) {
            for &atom in bucket {
                if self.atoms.get(atom.index()).is_some_and(|s| s.as_ref() == text) {
                    return Some(atom);
                }
            }
        }
        let next_bytes = self.byte_count.checked_add(text.len())?;
        if self.atoms.len() >= MAX_INTERNED_ATOMS || next_bytes > MAX_INTERNED_BYTES {
            return None;
        }
        let id = u32::try_from(self.atoms.len()).ok()?;
        let atom = CssAtom(id);
        self.atoms.push(text.into());
        self.byte_count = next_bytes;
        self.by_hash.entry(digest).or_default().push(atom);
        Some(atom)
    }

    /// Looks up `text` without inserting.
    #[must_use]
    pub fn get(&self, text: &str) -> Option<CssAtom> {
        let digest = hash_token(text);
        let bucket = self.by_hash.get(&digest)?;
        bucket
            .iter()
            .copied()
            .find(|&atom| self.atoms.get(atom.index()).is_some_and(|s| s.as_ref() == text))
    }

    /// Resolves `atom` back to its interned string slice.
    #[must_use]
    pub fn resolve(&self, atom: CssAtom) -> Option<&str> {
        self.atoms.get(atom.index()).map(Box::as_ref)
    }

    /// Returns the number of interned atoms.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.atoms.len()
    }

    /// Returns `true` if no atoms have been interned.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.atoms.is_empty()
    }

    /// Returns total string bytes retained by this interner.
    #[must_use]
    pub const fn byte_count(&self) -> usize {
        self.byte_count
    }

    /// Clears all interned entries and resets byte usage to zero.
    pub fn clear(&mut self) {
        self.atoms.clear();
        self.by_hash.clear();
        self.byte_count = 0;
    }
}

pub(super) fn selector_bucket_key(
    selector_list: &str,
    variants: &[super::media::CustomVariant],
) -> super::rule_index::Bucket {
    use super::selector_scan::{for_each_top_level_comma, read_ident, tokenize_combinators};
    let mut single: Option<&str> = None;
    let mut count = 0_usize;
    for_each_top_level_comma(selector_list, |sel| {
        if count == 0 {
            single = Some(sel);
        }
        count += 1;
    });
    let Some(selector) = single.filter(|_| count == 1) else {
        return super::rule_index::Bucket::Universal;
    };
    let tokens = tokenize_combinators(selector);
    let Some((_, last)) = tokens.last().copied() else {
        return super::rule_index::Bucket::Universal;
    };
    let bytes = last.as_bytes();
    let (mut best_class, mut found_id, mut found_tag) = (None::<String>, None, None);
    let (mut i, mut paren, mut bracket) = (0_usize, 0_usize, 0_usize);
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b'(' => {
                paren += 1;
                i += 1;
            }
            b')' => {
                paren = paren.saturating_sub(1);
                i += 1;
            }
            b'[' => {
                bracket += 1;
                i += 1;
            }
            b']' => {
                bracket = bracket.saturating_sub(1);
                i += 1;
            }
            b'.' if paren == 0 && bracket == 0 => {
                let (cls, next) = read_ident(last, i + 1);
                if next == i + 1
                    || cls.is_empty()
                    || variants.iter().any(|v| {
                        cls.strip_prefix(v.name.as_str()).is_some_and(|r| r.starts_with(':'))
                    })
                {
                    return super::rule_index::Bucket::Universal;
                }
                if best_class.as_ref().is_none_or(|b| cls.len() > b.len()) {
                    best_class = Some(cls.into_owned());
                }
                i = next;
            }
            b'#' if paren == 0 && bracket == 0 => {
                let (id, next) = read_ident(last, i + 1);
                if next == i + 1 || id.is_empty() {
                    return super::rule_index::Bucket::Universal;
                }
                found_id = Some(id.into_owned());
                i = next;
            }
            b':' if paren == 0 && bracket == 0 => {
                let start = if bytes.get(i + 1) == Some(&b':') {
                    i + 2
                } else {
                    i + 1
                };
                let (_, next) = read_ident(last, start);
                i = next.max(i + 1);
            }
            b if paren == 0 && bracket == 0 && i == 0 && b.is_ascii_alphabetic() => {
                let (tag, next) = read_ident(last, i);
                if !tag.is_empty() {
                    found_tag = Some(tag.to_ascii_lowercase());
                }
                i = next.max(i + 1);
            }
            _ => i += 1,
        }
    }
    if let Some(cls) = best_class {
        super::rule_index::Bucket::Class(cls)
    } else if let Some(id) = found_id {
        super::rule_index::Bucket::Id(id)
    } else if let Some(tag) = found_tag {
        super::rule_index::Bucket::Tag(tag)
    } else {
        super::rule_index::Bucket::Universal
    }
}
