//! CALINIT.C creates vhwnd2C as a single ES_MULTILINE control. Visual wraps
//! never become part of the document. Explicit line breaks become CRLF in
//! CALTQR.C's notes field, so identical edits survive reopening a .CAL file.
use super::{Calendar, Page, Selection};
use crate::{api::Key, gdi::*};
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

const FONT: Font = Font::System;
const ROWS: usize = 3;

struct Lines(Vec<Range<usize>>);

impl Lines {
    fn wrap(s: &str, width: i32) -> Self {
        let mut rows = vec![];
        let mut start = 0;
        for paragraph in s.split('\n') {
            let end = start + paragraph.len();
            loop {
                let mut advance = 0;
                let mut last_space = start;
                let mut split = end;
                for (i, cluster) in s[start..end].grapheme_indices(true) {
                    advance += FONT.width(cluster);
                    if advance > width && i > 0 {
                        split = if last_space > start {
                            last_space
                        } else {
                            start + i
                        };
                        break;
                    }
                    if cluster == " " {
                        last_space = start + i + 1;
                    }
                }
                rows.push(start..split);
                if split == end {
                    break;
                }
                start = split;
            }
            start = end + 1;
        }
        Self(rows)
    }

    fn row(&self, pos: usize) -> usize {
        self.0
            .partition_point(|range| range.start <= pos)
            .saturating_sub(1)
    }

    fn at_x(&self, s: &str, row: usize, x: i32) -> usize {
        let range = &self.0[row];
        let mut advance = 0;
        for (i, cluster) in s[range.clone()].grapheme_indices(true) {
            let width = FONT.width(cluster);
            if x < advance + (width + 1) / 2 {
                return range.start + i;
            }
            advance += width;
        }
        range.end
    }
}

impl Calendar {
    pub(super) fn notes(&self) -> &str {
        self.book
            .days
            .get(&self.date)
            .map_or("", |day| day.notes.as_str())
    }

    fn notes_layout(&self, p: &Page) -> (Lines, usize) {
        let lines = Lines::wrap(self.notes(), p.notes.w - 4);
        let current = if self.editing_notes {
            lines.row(self.cursor.caret())
        } else {
            0
        };
        (lines, current)
    }

    pub(super) fn draw_notes(&self, c: &mut Canvas, p: &Page, active: bool, now: u64) {
        let (rows, current) = self.notes_layout(p);
        let top = (current + 1).saturating_sub(ROWS);
        for (i, range) in rows.0.iter().skip(top).take(ROWS).enumerate() {
            let local = if self.editing_notes {
                self.cursor.within(range.clone())
            } else {
                Selection::default()
            };
            let focused = active
                && self.editing_notes
                && (if self.cursor.range().is_empty() {
                    top + i == current
                } else {
                    !local.range().is_empty()
                });
            local.draw(
                c,
                p.note(i),
                &self.notes()[range.clone()],
                FONT,
                focused,
                now,
            );
        }
    }

    pub(super) fn place_note(&mut self, p: &Page, x: i32, y: i32, extend: bool) {
        let (rows, current) = self.notes_layout(p);
        let top = (current + 1).saturating_sub(ROWS);
        let line = ((y - p.notes.y) / FONT.height()).clamp(0, ROWS as i32 - 1) as usize;
        let target = (top + line).min(rows.0.len() - 1);
        let position = rows.at_x(self.notes(), target, x - p.notes.x - 2);
        self.cursor.set(position, self.editing_notes && extend);
        self.editing_notes = true;
    }

    pub(super) fn note_key(&mut self, p: &Page, key: Key, extend: bool) {
        let (rows, current) = self.notes_layout(p);
        let range = &rows.0[current];
        let next = match key {
            Key::Home => range.start,
            Key::End => range.end,
            Key::Up | Key::PageUp | Key::Down | Key::PageDown => {
                let step = if matches!(key, Key::PageUp | Key::PageDown) {
                    ROWS
                } else {
                    1
                };
                let target = if matches!(key, Key::Up | Key::PageUp) {
                    current.saturating_sub(step)
                } else {
                    (current + step).min(rows.0.len() - 1)
                };
                let x = FONT.width(&self.notes()[range.start..self.cursor.caret()]);
                rows.at_x(self.notes(), target, x)
            }
            _ => return,
        };
        self.cursor.set(next, extend);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn soft_wrap_keeps_character_boundaries_and_explicit_blank_rows() {
        let note = "Café noir\n\nß";
        let rows = Lines::wrap(note, FONT.width("Café "));
        assert_eq!(
            rows.0.iter().map(|r| &note[r.clone()]).collect::<Vec<_>>(),
            ["Café ", "noir", "", "ß"]
        );
        assert_eq!(rows.row("Café ".len()), 1);
        assert_eq!(rows.row(note.len()), 3);
        assert_eq!(Lines::wrap("éα", 0).0, [0..2, 2..4]);
    }
}
