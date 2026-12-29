//! The single-line edit control used by PMDLGS.C. Port of the selection,
//! movement and painting cases of CORE/USER/EDITSL.C. Indices are UTF-8
//! boundaries. Keyboard shortcuts accept both Mac Command and Control.
use super::*;
use std::ops::Range;

const FONT: Font = Font::NormalBold;

#[derive(Default)]
pub(super) struct Edit {
    pub text: String,
    anchor: usize,
    pos: usize,
    pub limit: usize,
}

impl Edit {
    pub fn set(&mut self, s: &str) {
        self.text = s.into();
        self.select_all()
    }
    pub fn select_all(&mut self) {
        self.anchor = 0;
        self.pos = self.text.len()
    }
    fn selection(&self) -> Range<usize> {
        self.anchor.min(self.pos)..self.anchor.max(self.pos)
    }

    // SLReplaceSelHandler and SLInsertText, respecting EM_LIMITTEXT.
    pub fn insert(&mut self, s: &str) {
        let range = self.selection();
        self.pos = range.start;
        self.text.replace_range(range, "");
        let max = if self.limit == 0 { 128 } else { self.limit };
        let clean: String = s
            .chars()
            .take_while(|&c| c != '\r' && c != '\n')
            .filter(|c| !c.is_control())
            .take(max.saturating_sub(self.text.chars().count()))
            .collect();
        self.text.insert_str(self.pos, &clean);
        self.pos += clean.len();
        self.anchor = self.pos;
    }

    fn word_start(&self) -> usize {
        let left = self.text[..self.pos].trim_end();
        left.char_indices()
            .rev()
            .find_map(|(p, c)| c.is_whitespace().then_some(p + c.len_utf8()))
            .unwrap_or(0)
    }

    fn word_end(&self) -> usize {
        let right = &self.text[self.pos..];
        let end = right.find(char::is_whitespace).unwrap_or(right.len());
        self.text.len() - right[end..].trim_start().len()
    }

    pub fn key(&mut self, k: Key, m: Mods) -> Action {
        let range = self.selection();
        let prev = self.text[..self.pos]
            .char_indices()
            .next_back()
            .map_or(0, |(p, _)| p);
        let next = self.pos
            + self.text[self.pos..]
                .chars()
                .next()
                .map_or(0, char::len_utf8);
        match k {
            Key::Char('a') if m.shortcut() => self.select_all(),
            Key::Char('v') if m.shortcut() => return Action::Paste,
            Key::Insert if m.shift => return Action::Paste,
            Key::Insert | Key::Char('c') if m.shortcut() && !range.is_empty() => {
                return Action::Copy(self.text[range].into());
            }
            Key::Char('x') | Key::Delete
                if !range.is_empty()
                    && (if k == Key::Delete {
                        m.shift
                    } else {
                        m.shortcut()
                    }) =>
            {
                let copy = Action::Copy(self.text[range].into());
                self.insert("");
                return copy;
            }
            Key::Home | Key::End | Key::Left | Key::Right => {
                self.pos = match k {
                    Key::Home => 0,
                    Key::End => self.text.len(),
                    Key::Left if m.shortcut() => self.word_start(),
                    Key::Right if m.shortcut() => self.word_end(),
                    Key::Left => prev,
                    _ => next,
                };
                if !m.shift {
                    self.anchor = self.pos
                }
            }
            Key::Delete | Key::Backspace => {
                if range.is_empty() {
                    self.anchor = if k == Key::Backspace || m.shift {
                        prev
                    } else if m.shortcut() {
                        self.text.len()
                    } else {
                        next
                    };
                }
                self.insert("")
            }
            _ => {}
        }
        Action::None
    }

    fn origin(&self, r: Rect) -> i32 {
        r.x + 3 - (FONT.width(&self.text[..self.pos]) - r.w + 5).max(0)
    }

    // SLMouseMotionHandler. Double-click selects a word, Shift extends.
    pub fn point(&mut self, r: Rect, x: i32, extend: bool, word: bool) {
        let mut dx = self.origin(r);
        self.pos = self.text.len();
        for (i, ch) in self.text.char_indices() {
            let width = FONT.advance(ch);
            if x < dx + width / 2 {
                self.pos = i;
                break;
            }
            dx += width;
        }
        if word {
            self.anchor = self.word_start();
            self.pos = self.anchor;
            self.pos = self.word_end()
        } else if !extend {
            self.anchor = self.pos
        }
    }

    // SLDrawText. Clip the highlighted text to its selection rectangle.
    pub fn paint(&self, c: &mut Canvas, r: Rect, active: bool, now: u64) {
        c.fill(r, sys(5));
        c.frame(r, BLACK);
        c.push_clip(r.inset(1));
        let x = self.origin(r);
        c.text(x, r.y + 3, &self.text, FONT, sys(8));
        let range = self.selection();
        if active && !range.is_empty() {
            let start = self.text[..range.start]
                .chars()
                .map(|ch| FONT.advance(ch))
                .sum::<i32>();
            let selected = Rect::new(
                x + start,
                r.y + 3,
                FONT.width(&self.text[range]),
                FONT.height() + 1,
            );
            c.fill(selected, sys(13));
            c.push_clip(selected);
            c.text(x, r.y + 3, &self.text, FONT, sys(14));
            c.pop_clip();
        }
        if active && (now / 500).is_multiple_of(2) {
            let cursor = x + FONT.width(&self.text[..self.pos]) - 1;
            for y in r.y + 3..=r.bottom() - 4 {
                if let Some(pixel) = c.get_pixel(cursor, y) {
                    c.pixel(cursor, y, Rop3::DSTINVERT.apply(BLACK, BLACK, pixel));
                }
            }
        }
        c.pop_clip()
    }
}
