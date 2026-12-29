//! Text stays in UTF-8 in memory. Indices are byte offsets at grapheme
//! boundaries, so backspace, undo, and cursor motion agree about CRLF and
//! combined characters. Never normalize existing line breaks on disk.
use std::{collections::VecDeque, ops::Range};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Encoding {
    #[default]
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
    Windows1252,
}

// C1 bytes unused in Windows-1252 are mapped to their corresponding control
// points. This makes fallback decoding reversible even for old ANSI files.
const C1: [char; 32] = [
    '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}',
    '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
];

impl Encoding {
    pub fn decode(bytes: &[u8]) -> Result<(String, Self), String> {
        let result = match bytes {
            [0xef, 0xbb, 0xbf, body @ ..] => (
                std::str::from_utf8(body)
                    .map_err(|_| "This file contains invalid UTF-8 text.")?
                    .to_owned(),
                Self::Utf8Bom,
            ),
            [0xff, 0xfe, body @ ..] | [0xfe, 0xff, body @ ..] => {
                let little = bytes[0] == 0xff;
                let mut words = body.chunks_exact(2);
                if !words.remainder().is_empty() {
                    return Err("This UTF-16 file is incomplete.".into());
                }
                let units = words.by_ref().map(|p| {
                    if little {
                        u16::from_le_bytes([p[0], p[1]])
                    } else {
                        u16::from_be_bytes([p[0], p[1]])
                    }
                });
                let text: Result<String, _> = char::decode_utf16(units).collect();
                (
                    text.map_err(|_| "This file contains invalid UTF-16 text.")?,
                    if little { Self::Utf16Le } else { Self::Utf16Be },
                )
            }
            _ => match std::str::from_utf8(bytes) {
                Ok(s) => (s.to_owned(), Self::Utf8),
                Err(_) => (
                    bytes
                        .iter()
                        .map(|&b| match b {
                            0x80..=0x9f => C1[(b - 0x80) as usize],
                            _ => char::from(b),
                        })
                        .collect(),
                    Self::Windows1252,
                ),
            },
        };
        if result.0.contains('\0') {
            return Err("This looks like a binary file. Open a text file instead.".into());
        }
        Ok(result)
    }

    pub fn encode(self, text: &str) -> (Vec<u8>, Self) {
        let data = match self {
            Self::Utf8 => text.as_bytes().to_vec(),
            Self::Utf8Bom => [b"\xef\xbb\xbf".as_slice(), text.as_bytes()].concat(),
            Self::Utf16Le | Self::Utf16Be => {
                let little = self == Self::Utf16Le;
                let mut bytes = if little {
                    vec![0xff, 0xfe]
                } else {
                    vec![0xfe, 0xff]
                };
                for unit in text.encode_utf16() {
                    bytes.extend(if little {
                        unit.to_le_bytes()
                    } else {
                        unit.to_be_bytes()
                    });
                }
                bytes
            }
            Self::Windows1252 => {
                let mut bytes = Vec::with_capacity(text.len());
                for ch in text.chars() {
                    if matches!(ch,'\x00'..='\x7f' | '\u{a0}'..='\u{ff}') {
                        bytes.push(ch as u8);
                    } else if let Some(index) = C1.iter().position(|&v| v == ch) {
                        bytes.push(index as u8 + 0x80);
                    } else {
                        // Newly typed Unicode cannot be represented as ANSI.
                        // Save losslessly and mark the format for future opens.
                        return Self::Utf8Bom.encode(text);
                    }
                }
                // Some byte sequences are ambiguous when reopened as UTF-8.
                if !bytes.is_ascii() && std::str::from_utf8(&bytes).is_ok() {
                    return Self::Utf8Bom.encode(text);
                }
                bytes
            }
        };
        (data, self)
    }
}

pub(super) fn line_ending(text: &str) -> &'static str {
    match text.find(['\r', '\n']).map(|i| &text[i..]) {
        Some(s) if s.starts_with("\r\n") => "\r\n",
        Some(s) if s.starts_with('\r') => "\r",
        Some(_) => "\n",
        None => "\r\n",
    }
}

pub(super) fn normalize(text: &str, eol: &str) -> String {
    let clean = text
        .replace('\0', "")
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    if eol == "\n" {
        clean
    } else {
        clean.replace('\n', eol)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Selection {
    pub anchor: usize,
    pub cursor: usize,
}

impl Selection {
    pub fn at(offset: usize) -> Self {
        Self {
            anchor: offset,
            cursor: offset,
        }
    }
    pub fn range(self) -> Range<usize> {
        self.anchor.min(self.cursor)..self.anchor.max(self.cursor)
    }
    pub fn any(self) -> bool {
        self.anchor != self.cursor
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Change {
    Type,
    Backspace,
    Delete,
    Separate,
}

struct Edit {
    start: usize,
    old: String,
    new: String,
    before: Selection,
    after: Selection,
    previous: u64,
    revision: u64,
    kind: Change,
    when: u64,
}

impl Edit {
    fn size(&self) -> usize {
        self.old.len() + self.new.len()
    }
    fn merge(&mut self, next: &Self) -> bool {
        if self.kind != next.kind
            || self.after != next.before
            || next.when.saturating_sub(self.when) > 1000
            || next.before.any()
        {
            return false;
        }
        match self.kind {
            Change::Type if next.start == self.start + self.new.len() && next.old.is_empty() => {
                self.new.push_str(&next.new);
            }
            Change::Backspace if next.start + next.old.len() == self.start => {
                self.start = next.start;
                self.old.insert_str(0, &next.old);
            }
            Change::Delete if next.start == self.start => self.old.push_str(&next.old),
            _ => return false,
        }
        self.after = next.after;
        self.revision = next.revision;
        self.when = next.when;
        true
    }
}

#[derive(Default)]
pub(super) struct Editor {
    pub text: String,
    pub sel: Selection,
    pub revision: u64,
    pub saved: u64,
    counter: u64,
    history: VecDeque<Edit>,
    future: Vec<Edit>,
    bytes: usize,
}

impl Editor {
    pub fn from_text(text: String) -> Self {
        Self {
            text,
            ..Self::default()
        }
    }
    pub fn selected(&self) -> &str {
        &self.text[self.sel.range()]
    }
    pub fn dirty(&self) -> bool {
        self.revision != self.saved
    }
    pub fn can_undo(&self) -> bool {
        !self.history.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }
    pub fn select_all(&mut self) {
        self.sel = Selection {
            anchor: 0,
            cursor: self.text.len(),
        };
    }
    pub fn move_to(&mut self, pos: usize, extend: bool) {
        if !extend {
            self.sel.anchor = pos;
        }
        self.sel.cursor = pos;
    }

    pub fn replace(&mut self, content: &str, kind: Change, now: u64) {
        self.edit(self.sel.range(), content, kind, now);
    }

    fn edit(&mut self, range: Range<usize>, content: &str, kind: Change, now: u64) {
        let before = self.sel;
        let start = range.start;
        if &self.text[range.clone()] == content {
            self.sel = Selection::at(start + content.len());
            return;
        }
        let old = self.text[range.clone()].to_owned();
        self.text.replace_range(range, content);
        let end = start + content.len();
        // Splicing may join neighboring graphemes (for example a new CR
        // before an LF). Ensure subsequent edits start on a boundary.
        self.sel = Selection::at(boundary_after(&self.text, end));
        self.counter += 1;
        let edit = Edit {
            start,
            old,
            new: content.to_owned(),
            before,
            after: self.sel,
            previous: self.revision,
            revision: self.counter,
            kind,
            when: now,
        };
        let was_clean = !self.dirty();
        self.revision = self.counter;
        self.future.clear();
        self.bytes += edit.size();
        if was_clean
            || !self
                .history
                .back_mut()
                .is_some_and(|prev| prev.merge(&edit))
        {
            self.history.push_back(edit);
        }
        // Bound history without taking a full copy of the document per key.
        while self.history.len() > 1 && (self.history.len() > 1024 || self.bytes > 8 * 1024 * 1024)
        {
            self.bytes -= self.history.pop_front().unwrap().size();
        }
    }

    pub fn undo(&mut self) {
        if let Some(edit) = self.history.pop_back() {
            self.text
                .replace_range(edit.start..edit.start + edit.new.len(), &edit.old);
            self.sel = edit.before;
            self.revision = edit.previous;
            self.bytes -= edit.size();
            self.future.push(edit);
        }
    }

    pub fn redo(&mut self) {
        if let Some(edit) = self.future.pop() {
            self.text
                .replace_range(edit.start..edit.start + edit.old.len(), &edit.new);
            self.sel = edit.after;
            self.revision = edit.revision;
            self.bytes += edit.size();
            self.history.push_back(edit);
        }
    }

    // EDITSL.C and EDITML.C both implement Ctrl+Delete as clear to
    // the end of this displayed line, or clear the selection if present.
    pub fn clear_to_end(&mut self, end: usize, now: u64) {
        let mut range = self.sel.range();
        if range.is_empty() {
            range.end = end;
        }
        self.edit(range, "", Change::Separate, now);
    }

    pub fn delete(&mut self, backwards: bool, word: bool, now: u64) {
        if self.sel.any() {
            self.replace("", Change::Separate, now);
        } else {
            let cursor = self.sel.cursor;
            let other = self.step(backwards, word);
            self.edit(
                cursor.min(other)..cursor.max(other),
                "",
                if backwards {
                    Change::Backspace
                } else {
                    Change::Delete
                },
                now,
            );
        }
    }

    pub fn step(&self, left: bool, word: bool) -> usize {
        let p = self.sel.cursor;
        if left {
            let mut iter = self.text[..p].grapheme_indices(true).rev();
            if !word {
                return iter.next().map_or(0, |(i, _)| i);
            }
            let mut i = p;
            let mut started = false;
            for (j, g) in iter {
                if started && g.trim().is_empty() {
                    break;
                }
                started |= !g.trim().is_empty();
                i = j;
            }
            i
        } else {
            let mut iter = self.text[p..].grapheme_indices(true);
            if !word {
                return iter.next().map_or(p, |(_, g)| p + g.len());
            }
            let mut gap = false;
            for (i, g) in iter {
                if gap && !g.trim().is_empty() {
                    return p + i;
                }
                gap |= g.trim().is_empty();
            }
            self.text.len()
        }
    }
}

/// First extended grapheme boundary at or after a UTF-8 character boundary.
pub(super) fn boundary_after(text: &str, offset: usize) -> usize {
    if offset == 0 || offset == text.len() {
        return offset;
    }
    let mut cur = unicode_segmentation::GraphemeCursor::new(offset, text.len(), true);
    if cur.is_boundary(text, 0) == Ok(true) {
        offset
    } else {
        cur.next_boundary(text, 0)
            .ok()
            .flatten()
            .unwrap_or(text.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disk_formats_are_reversible() {
        for bytes in [
            b"a\r\nb\nc\rd".as_slice(),
            b"\xef\xbb\xbfHello \xc3\xa9",
            b"\x93quotes\x94\r\n\x80\x81",
            b"\xff\xfeh\0i\0=\xd8\x42\xde",
            b"\xfe\xff\0h\0i\xd8=\xde\x42",
        ] {
            let (s, enc) = Encoding::decode(bytes).unwrap();
            assert_eq!(enc.encode(&s).0, bytes);
        }
        assert!(Encoding::decode(b"\xff\xfeA").is_err());
        assert!(Encoding::decode(b"\0bad").is_err());
        let (bytes, enc) = Encoding::Windows1252.encode("Hello 🌎");
        assert_eq!(enc, Encoding::Utf8Bom);
        assert_eq!(Encoding::decode(&bytes).unwrap().0, "Hello 🌎");
        assert_eq!(normalize("a\r\nb\nc\rd", "\r\n"), "a\r\nb\r\nc\r\nd");
    }

    #[test]
    fn save_points_survive_coalescing_and_branching() {
        let mut e = Editor::default();
        for c in ["a", "b", "c"] {
            e.replace(c, Change::Type, 0);
        }
        e.saved = e.revision;
        e.replace("d", Change::Type, 5);
        e.replace("e", Change::Type, 6);
        e.undo();
        assert_eq!(e.text, "abc");
        assert!(!e.dirty());
        e.undo();
        assert_eq!(e.text, "");
        assert!(e.dirty());
        e.redo();
        e.redo();
        assert_eq!(e.text, "abcde");
        e.undo();
        e.undo();
        e.replace("x", Change::Type, 6);
        assert!(e.dirty());
        assert!(!e.can_redo());
    }

    #[test]
    fn delete_whole_crlf_and_graphemes() {
        let mut e = Editor::from_text("A\r\ne\u{301}👩🏽‍🚀".into());
        e.sel = Selection::at(e.text.len());
        e.delete(true, false, 0);
        assert_eq!(e.text, "A\r\ne\u{301}");
        e.delete(true, false, 0);
        assert_eq!(e.text, "A\r\n");
        e.delete(true, false, 0);
        assert_eq!(e.text, "A");
        e.undo();
        assert_eq!(e.text, "A\r\ne\u{301}👩🏽‍🚀");
        e.sel = Selection::at(1);
        e.delete(false, false, 0);
        e.delete(false, false, 0);
        assert_eq!(e.text, "A👩🏽‍🚀");
        e.undo();
        assert_eq!(e.text, "A\r\ne\u{301}👩🏽‍🚀");
    }
}
