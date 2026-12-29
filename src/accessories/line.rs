//! A single-line insertion point used by Character Map and appointment fields.
//! The owning application stores the actual text, including after focus changes.
use crate::api::{Key, Mods};
use crate::gdi::*;
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

#[derive(Default, Clone)]
pub(super) struct Selection {
    anchor: usize,
    caret: usize,
    encode: Option<fn(char) -> Option<u8>>,
}

impl Selection {
    pub fn with_encoding(encode: fn(char) -> Option<u8>) -> Self {
        Self {
            encode: Some(encode),
            ..Self::default()
        }
    }

    // CHARMAP preserves byte codes when switching between text and symbol
    // faces. Calendar and dialog fields use the standard GDI text path.
    fn run(&self, font: Font, text: &str, draw: Option<(&mut Canvas, i32, i32, Color)>) -> i32 {
        let Some(encode) = self.encode else {
            if let Some((canvas, x, y, color)) = draw {
                canvas.text(x, y, text, font, color);
            }
            return font.width(text);
        };
        let mut width = 0;
        let mut draw = draw;
        for cluster in text.graphemes(true) {
            if let Some(code) = cluster
                .chars()
                .next()
                .filter(|c| c.len_utf8() == cluster.len())
                .and_then(encode)
            {
                if let Some((c, x, y, color)) = draw.as_mut() {
                    c.ansi(*x + width, *y, &[code], font, *color);
                }
                width += font.ansi_width(&[code]);
            } else {
                if let Some((c, x, y, color)) = draw.as_mut() {
                    c.text(*x + width, *y, cluster, font, *color);
                }
                width += font.width(cluster);
            }
        }
        width
    }

    fn width(&self, font: Font, text: &str) -> i32 {
        self.run(font, text, None)
    }

    pub fn caret(&self) -> usize {
        self.caret
    }

    pub fn within(&self, range: Range<usize>) -> Self {
        let local = |offset: usize| offset.clamp(range.start, range.end) - range.start;
        Self {
            anchor: local(self.anchor),
            caret: local(self.caret),
            encode: self.encode,
        }
    }

    pub fn range(&self) -> Range<usize> {
        self.caret.min(self.anchor)..self.caret.max(self.anchor)
    }

    pub fn set(&mut self, offset: usize, extend: bool) {
        self.caret = offset;
        if !extend {
            self.anchor = offset;
        }
    }

    pub fn select_all(&mut self, s: &str) {
        self.anchor = 0;
        self.caret = s.len();
    }

    pub fn key(&mut self, key: Key, mods: Mods, s: &mut String) -> bool {
        let range = self.range();
        let caret = self.caret;
        let prev = || {
            s[..caret]
                .grapheme_indices(true)
                .next_back()
                .map_or(0, |(i, _)| i)
        };
        let next = || caret + s[caret..].graphemes(true).next().map_or(0, str::len);
        match key {
            Key::Left if !mods.shift && !range.is_empty() => self.set(range.start, false),
            Key::Right if !mods.shift && !range.is_empty() => self.set(range.end, false),
            Key::Left => self.set(prev(), mods.shift),
            Key::Right => self.set(next(), mods.shift),
            Key::Home => self.set(0, mods.shift),
            Key::End => self.set(s.len(), mods.shift),
            Key::Char('a') if mods.shortcut() => self.select_all(s),
            Key::Delete | Key::Backspace => {
                if range.is_empty() {
                    self.set(if key == Key::Delete { next() } else { prev() }, true);
                }
                self.insert(s, "");
            }
            _ => return false,
        }
        true
    }

    pub fn insert(&mut self, s: &mut String, text: &str) {
        let text: String = text.chars().filter(|c| !c.is_control()).collect();
        self.replace(s, &text);
    }

    pub fn replace(&mut self, s: &mut String, text: &str) {
        let range = self.range();
        let pos = range.start;
        s.replace_range(range, text);
        self.set(pos + text.len(), false);
    }

    fn origin(&self, s: &str, font: Font, r: Rect) -> i32 {
        (r.right() - 2 - self.width(font, &s[..self.caret])).min(r.x + 2)
    }

    pub fn place(&mut self, s: &str, font: Font, r: Rect, x: i32, extend: bool) {
        let mut at = self.origin(s, font, r);
        for (i, g) in s.grapheme_indices(true) {
            let advance = self.width(font, g);
            if x < at + (advance + 1) / 2 {
                self.set(i, extend);
                return;
            }
            at += advance;
        }
        self.set(s.len(), extend);
    }

    pub fn draw(&self, c: &mut Canvas, r: Rect, text: &str, font: Font, active: bool, now: u64) {
        let x = self.origin(text, font, r);
        let y = r.y + (r.h - font.height()) / 2;
        let selected = self.range();
        c.push_clip(r);
        self.run(font, text, Some((c, x, y, BLACK)));
        if active && !selected.is_empty() {
            let left = x + self.width(font, &text[..selected.start]);
            let highlight = &text[selected];
            c.fill(
                Rect::new(left, y, self.width(font, highlight), font.height()),
                NAVY,
            );
            self.run(font, highlight, Some((c, left, y, WHITE)));
        } else if active && crate::control::caret_visible(now) {
            let cursor = x + self.width(font, &text[..self.caret]);
            c.fill(Rect::new(cursor, y, 2, font.height()), BLACK);
        }
        c.pop_clip();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn backspace_removes_one_combined_character() {
        let mut s = String::from("Æe\u{301}👩‍🚀");
        let mut cursor = Selection::default();
        cursor.set(s.len(), false);
        cursor.key(Key::Backspace, Mods::default(), &mut s);
        assert_eq!(s, "Æe\u{301}");
        cursor.key(Key::Backspace, Mods::default(), &mut s);
        assert_eq!(s, "Æ");
        cursor.select_all(&s);
        cursor.insert(&mut s, "ß");
        assert_eq!(s, "ß");
    }
}
