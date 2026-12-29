//! NPMISC.C::Search and SDK/COMMDLG/FINDTEXT.DLG (USA, VGA, Helv 8).
use super::{
    dialogs::{Field, LABEL, Position, button, frame, label},
    document::{Editor, Selection, boundary_after},
};
use crate::{api::*, gdi::*};
use unicode_segmentation::UnicodeSegmentation;

pub(super) enum Result {
    Action(Action),
    Search(bool),
}

#[derive(Default)]
pub(super) struct Find {
    visible: bool,
    active: bool,
    focus: usize,
    case_sensitive: bool,
    reverse: bool,
    field: Field,
    pos: Position,
}

const QUERY: Rect = Rect::new(87, 35, 224, 20);
const NEXT: Rect = Rect::new(324, 32, 88, 23);
const CANCEL: Rect = Rect::new(324, 61, 88, 23);
const CHECK: Rect = Rect::new(12, 94, 93, 18);
const UP: Rect = Rect::new(199, 88, 41, 16);
const DOWN: Rect = Rect::new(247, 88, 57, 16);
const LIMIT: usize = 31; // NOTEPAD.H::CCHKEYMAX less the null terminator

impl Find {
    pub fn query(&self) -> &str {
        self.field.text()
    }
    pub fn focused(&self) -> bool {
        self.visible && self.active
    }
    pub fn cursor(&self, x: i32, y: i32) -> Option<Cursor> {
        let r = self.pos.rect();
        if !self.visible || !r.contains(x, y) {
            return None;
        }
        Some(if QUERY.contains(x - r.x, y - r.y) {
            Cursor::Text
        } else {
            Cursor::Arrow
        })
    }
    pub fn show(&mut self) {
        if !self.visible {
            self.pos.open(Rect::new(48, 95, 423, 130));
        }
        self.visible = true;
        self.active = true;
        self.focus = 0;
        self.field.ed.select_all();
    }

    pub fn search(&self, ed: &Editor, opposite: bool) -> Option<Selection> {
        let query = self.query();
        if query.is_empty() {
            return None;
        }
        let reverse = self.reverse != opposite;
        let range = ed.sel.range();
        // Search after the selection or before its beginning. As in
        // StrStr[I]/StrRStr[I] we stop at the boundary instead of wrapping.
        let (offset, text) = if reverse {
            (0, &ed.text[..range.start])
        } else {
            (range.end, &ed.text[range.end..])
        };
        let (start, end) = if self.case_sensitive {
            let i = if reverse {
                text.rfind(query)
            } else {
                text.find(query)
            }?;
            (i, i + query.len())
        } else if text.is_ascii() && query.is_ascii() {
            let mut windows = text.as_bytes().windows(query.len());
            let matches = |s: &[u8]| s.eq_ignore_ascii_case(query.as_bytes());
            let i = if reverse {
                windows.rposition(matches)
            } else {
                windows.position(matches)
            }?;
            (i, i + query.len())
        } else {
            // Lowercasing can change the number of bytes. Keep the offsets
            // in the original text, never in a transformed copy.
            let folded = query.to_lowercase();
            let candidate = |(i, _): (usize, &str)| {
                let mut target = folded.chars();
                for (offset, ch) in text[i..].char_indices() {
                    for lc in ch.to_lowercase() {
                        if Some(lc) != target.next() {
                            return None;
                        }
                    }
                    if target.as_str().is_empty() {
                        return Some((i, i + offset + ch.len_utf8()));
                    }
                }
                None
            };
            let mut it = text.grapheme_indices(true);
            if reverse {
                it.rev().find_map(candidate)
            } else {
                it.find_map(candidate)
            }?
        };
        // A literal case-sensitive search may begin inside a composed
        // character. Keep a replacement from splitting that grapheme.
        let mut anchor = offset + start;
        if boundary_after(&ed.text, anchor) != anchor {
            anchor = ed.text[..anchor].grapheme_indices(true).next_back()?.0;
        }
        Some(Selection {
            anchor,
            cursor: boundary_after(&ed.text, offset + end),
        })
    }

    pub fn event(&mut self, e: &Event, _r: Rect, now: u64) -> Option<Result> {
        if !self.visible {
            return None;
        }
        let bounds = self.pos.rect();
        if let Event::Down(x, y, ..) = *e {
            self.active = bounds.contains(x, y);
        }
        if !self.active {
            return None;
        }
        let handled = Some(Result::Action(Action::None));
        if self.pos.drag(e) {
            return handled;
        }
        let field = QUERY.offset(bounds.x, bounds.y);
        match *e {
            Event::Down(x, y, Mouse::Left, _, n) => {
                let x = x - bounds.x;
                let y = y - bounds.y;
                if QUERY.contains(x, y) {
                    self.focus = 0;
                    self.field.event(e, field, LIMIT, now);
                } else if NEXT.contains(x, y) && !self.query().is_empty() {
                    return Some(Result::Search(false));
                } else if CANCEL.contains(x, y) || n >= 2 && Rect::new(6, 5, 19, 18).contains(x, y)
                {
                    self.visible = false;
                } else if CHECK.contains(x, y) {
                    self.focus = 1;
                    self.case_sensitive = !self.case_sensitive;
                } else if UP.contains(x, y) || DOWN.contains(x, y) {
                    self.focus = 2;
                    self.reverse = UP.contains(x, y);
                }
            }
            _ if super::dialogs::dismiss(e) => self.visible = false,
            Event::Key(Key::Tab, m) => {
                self.focus = (self.focus + if m.shift { 4 } else { 1 }) % 5;
                if self.focus == 3 && self.query().is_empty() {
                    self.focus = if m.shift { 2 } else { 4 };
                }
                if self.focus == 0 {
                    self.field.ed.select_all();
                }
            }
            Event::Key(Key::Space, _) if self.focus == 1 => {
                self.case_sensitive = !self.case_sensitive
            }
            Event::Key(Key::Up | Key::Left, _) if self.focus == 2 => self.reverse = true,
            Event::Key(Key::Down | Key::Right, _) if self.focus == 2 => self.reverse = false,
            Event::Key(Key::Enter | Key::Space, _) if self.focus == 4 => self.visible = false,
            Event::Key(Key::Enter | Key::F(3), _) | Event::Key(Key::Space, _)
                if !matches!(e, Event::Key(Key::Space, _)) || self.focus == 3 =>
            {
                if !self.query().is_empty() {
                    return Some(Result::Search(matches!(
                        e,
                        Event::Key(Key::F(3), Mods { shift: true, .. })
                    )));
                }
            }
            Event::Key(Key::Char(ch), m) if m.alt => match ch {
                'n' => {
                    self.focus = 0;
                    self.field.ed.select_all();
                }
                'c' => {
                    self.focus = 1;
                    self.case_sensitive = !self.case_sensitive;
                }
                'u' | 'd' => {
                    self.focus = 2;
                    self.reverse = ch == 'u';
                }
                'f' if !self.query().is_empty() => return Some(Result::Search(false)),
                _ => {}
            },
            Event::Command(_) => {
                self.active = false;
                return None;
            }
            _ if self.focus == 0 => {
                return Some(Result::Action(self.field.event(e, field, LIMIT, now)));
            }
            _ => {}
        }
        handled
    }
    pub fn draw(&self, c: &mut Canvas, client: Rect, now: u64, active: bool) {
        if !self.visible {
            return;
        }
        let r = self.pos.place(c, client);
        let (x, y) = (r.x, r.y);
        let focused = active && self.active;
        frame(c, r, "Find", focused);
        label(c, x + 12, y + 37, "Fi&nd What:");
        self.field
            .draw(c, QUERY.offset(x, y), focused && self.focus == 0, now);
        let enabled = !self.query().is_empty();
        button(
            c,
            NEXT.offset(x, y),
            "&Find Next",
            enabled && self.focus != 4,
            enabled,
            focused && self.focus == 3,
        );
        button(
            c,
            CANCEL.offset(x, y),
            "Cancel",
            self.focus == 4,
            true,
            focused && self.focus == 4,
        );
        c.frame(Rect::new(x + 12, y + 95, 13, 13), BLACK);
        if self.case_sensitive {
            c.line(x + 14, y + 97, x + 22, y + 105, BLACK);
            c.line(x + 14, y + 105, x + 22, y + 97, BLACK);
        }
        label(c, x + 30, y + 96, "Match &Case");
        if focused && self.focus == 1 {
            c.dotted(Rect::new(x + 28, y + 95, 71, 15), BLACK);
        }
        c.frame(Rect::new(x + 192, y + 72, 119, 40), BLACK);
        c.fill(Rect::new(x + 199, y + 69, 56, 10), WHITE);
        label(c, x + 201, y + 69, "Direction");
        for (dx, text, checked) in [(199, "&Up", self.reverse), (247, "&Down", !self.reverse)] {
            let left = x + dx;
            for (i, inset) in [5, 3, 2, 1, 1, 0, 0, 0, 1, 1, 2, 3, 5]
                .into_iter()
                .enumerate()
            {
                let row = y + 89 + i as i32;
                let len = if inset >= 3 { 2 } else { 1 };
                c.fill(Rect::new(left + inset, row, len, 1), BLACK);
                c.fill(Rect::new(left + 13 - inset - len, row, len, 1), BLACK);
                if checked && (3..=9).contains(&i) {
                    let edge = [2, 1, 0, 0, 0, 1, 2][i - 3];
                    c.fill(Rect::new(left + 3 + edge, row, 7 - edge * 2, 1), BLACK);
                }
            }
            label(c, left + 18, y + 90, text);
            if focused && checked && self.focus == 2 {
                c.dotted(
                    Rect::new(left + 16, y + 89, LABEL.width(&text[1..]) + 4, 15),
                    BLACK,
                );
            }
        }
    }
}
