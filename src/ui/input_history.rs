//! Text-input undo/redo burst coalescing and word/multiline caret boundary helpers.

use super::runtime_style::{clamp_boundary, next_char_boundary, prev_char_boundary};

const MAX_UNDO_DEPTH: usize = 64;
const COALESCE_WINDOW_MS: u64 = 750;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EditBurst {
    WordInsert,
    SpaceInsert,
    Delete,
    Other,
}

#[derive(Debug, Clone, Default)]
pub(super) struct InputHistory {
    undo: Vec<(String, usize)>,
    redo: Vec<(String, usize)>,
    last_burst: Option<(EditBurst, std::time::Instant)>,
}

impl InputHistory {
    pub(super) fn push_snapshot(&mut self, value: String, caret: usize) {
        self.push_edit(value, caret, EditBurst::Other);
    }

    pub(super) fn push_text_insert(&mut self, prev: String, prev_caret: usize, inserted: &str) {
        let kind = if !inserted.is_empty()
            && inserted.chars().count() <= 4
            && inserted.chars().all(|c| !c.is_whitespace())
        {
            EditBurst::WordInsert
        } else if inserted == " " {
            EditBurst::SpaceInsert
        } else {
            EditBurst::Other
        };
        self.push_edit(prev, prev_caret, kind);
    }

    pub(super) fn push_delete(&mut self, prev: String, prev_caret: usize) {
        self.push_edit(prev, prev_caret, EditBurst::Delete);
    }

    pub(super) fn break_burst(&mut self) {
        self.last_burst = None;
    }

    fn push_edit(&mut self, value: String, caret: usize, burst: EditBurst) {
        let now = std::time::Instant::now();
        let coalesce = matches!(burst, EditBurst::WordInsert | EditBurst::Delete)
            && self.last_burst.is_some_and(|(prev, when)| {
                prev == burst
                    && now.saturating_duration_since(when)
                        <= std::time::Duration::from_millis(COALESCE_WINDOW_MS)
            })
            && !self.undo.is_empty();
        self.redo.clear();
        if coalesce {
            self.last_burst = Some((burst, now));
            return;
        }
        if self.undo.last().is_some_and(|(v, _)| v == &value) {
            self.last_burst = Some((burst, now));
            return;
        }
        if self.undo.len() >= MAX_UNDO_DEPTH {
            self.undo.remove(0);
        }
        self.undo.push((value, caret));
        self.last_burst = if burst == EditBurst::Other {
            None
        } else {
            Some((burst, now))
        };
    }

    pub(super) fn undo(&mut self, cur_val: String, cur_caret: usize) -> Option<(String, usize)> {
        self.last_burst = None;
        let prev = self.undo.pop()?;
        if self.redo.len() >= MAX_UNDO_DEPTH {
            self.redo.remove(0);
        }
        self.redo.push((cur_val, cur_caret));
        Some(prev)
    }

    pub(super) fn redo(&mut self, cur_val: String, cur_caret: usize) -> Option<(String, usize)> {
        self.last_burst = None;
        let next = self.redo.pop()?;
        if self.undo.len() >= MAX_UNDO_DEPTH {
            self.undo.remove(0);
        }
        self.undo.push((cur_val, cur_caret));
        Some(next)
    }
}

pub(super) fn prev_word_boundary(s: &str, idx: usize) -> usize {
    let mut i = clamp_boundary(s, idx);
    while i > 0 {
        let p = prev_char_boundary(s, i);
        if s[p..i].chars().next().is_some_and(|c| !c.is_whitespace()) {
            break;
        }
        i = p;
    }
    while i > 0 {
        let p = prev_char_boundary(s, i);
        if s[p..i].chars().next().is_some_and(char::is_whitespace) {
            break;
        }
        i = p;
    }
    i
}

pub(super) fn next_word_boundary(s: &str, idx: usize) -> usize {
    let mut i = clamp_boundary(s, idx);
    while i < s.len() {
        let n = next_char_boundary(s, i);
        if s[i..n].chars().next().is_some_and(|c| !c.is_whitespace()) {
            break;
        }
        i = n;
    }
    while i < s.len() {
        let n = next_char_boundary(s, i);
        if s[i..n].chars().next().is_some_and(char::is_whitespace) {
            break;
        }
        i = n;
    }
    i
}

pub(super) fn line_start(s: &str, idx: usize, multiline: bool) -> usize {
    if !multiline {
        return 0;
    }
    let at = clamp_boundary(s, idx);
    s[..at].rfind('\n').map_or(0, |pos| pos + 1)
}

pub(super) fn line_end(s: &str, idx: usize, multiline: bool) -> usize {
    if !multiline {
        return s.len();
    }
    let at = clamp_boundary(s, idx);
    s[at..].find('\n').map_or(s.len(), |rel| at + rel)
}

pub(super) fn line_col_chars(s: &str, idx: usize) -> usize {
    let start = line_start(s, idx, true);
    let at = clamp_boundary(s, idx);
    s[start..at].chars().count()
}

pub(super) fn move_caret_line(
    s: &str,
    idx: usize,
    preferred_col: Option<usize>,
    dir: i8,
) -> (usize, bool) {
    let at = clamp_boundary(s, idx);
    let col = preferred_col.unwrap_or_else(|| line_col_chars(s, at));
    let cur_start = line_start(s, at, true);
    let (target_start, target_end) = if dir < 0 {
        if cur_start == 0 {
            return (0, true);
        }
        let prev_end = cur_start - 1;
        (line_start(s, prev_end, true), prev_end)
    } else {
        let cur_end = line_end(s, at, true);
        if cur_end >= s.len() {
            return (s.len(), true);
        }
        let next_start = cur_end + 1;
        (next_start, line_end(s, next_start, true))
    };
    let next_idx = s[target_start..target_end]
        .char_indices()
        .nth(col)
        .map_or(target_end, |(off, _)| target_start + off);
    (next_idx, true)
}
