//! Geometry translated from APPS/NOTEPAD/NOTEPAD.C::NPSize and
//! CORE/USER/EDITML.C. The edit buffer and its soft line breaks stay separate.
use super::document::Editor;
use crate::gdi::Rect;
use unicode_segmentation::UnicodeSegmentation;

pub(super) const COL: i32 = 8;
pub(super) const ROW: i32 = 15;
const MARGIN_X: i32 = 8; // NOTEPAD.H: CXMARGIN
const MARGIN_Y: i32 = 2; // NOTEPAD.H: CYMARGIN
pub(super) const BAR: i32 = 16;

#[derive(Copy, Clone, Debug)]
pub(super) struct View {
    pub edit: Rect,
    pub vertical: Rect,
    pub horizontal: Option<Rect>,
    pub cols: usize,
    pub rows: usize,
}

impl View {
    pub fn new(r: Rect, wrap: bool) -> Self {
        let page_w = r.w - BAR;
        let page_h = r.h - if wrap { 0 } else { BAR };
        // NPSize adds a pixel on the right so the caret fits at a full line.
        let edit = Rect::new(
            r.x + MARGIN_X,
            r.y + MARGIN_Y,
            (page_w - 2 * MARGIN_X + 1).max(1),
            (page_h - 2 * MARGIN_Y).max(1),
        );
        Self {
            edit,
            vertical: Rect::new(r.x + page_w, r.y - 1, BAR + 1, page_h + 2),
            horizontal: (!wrap).then_some(Rect::new(r.x - 1, r.y + page_h, page_w + 2, BAR + 1)),
            cols: (edit.w / COL).max(1) as usize,
            rows: (edit.h / ROW).max(1) as usize,
        }
    }
}

/// EDITEC.C default tab stops are eight fixed-width cells apart.
pub(super) fn advance(column: usize, g: &str) -> usize {
    if g == "\t" {
        column + (8 - column % 8)
    } else {
        column + 1
    }
}

pub(super) fn columns(s: &str) -> usize {
    if s.is_ascii() && !s.as_bytes().contains(&b'\t') {
        s.len()
    } else {
        s.graphemes(true).fold(0, advance)
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Row {
    pub start: usize,
    pub end: usize,
    pub width: usize,
}

impl Row {
    pub fn column(self, text: &str, p: usize) -> usize {
        if p >= self.end {
            return self.width;
        }
        columns(&text[self.start..p.max(self.start)])
    }
    pub fn position(self, text: &str, column: usize) -> usize {
        if column >= self.width {
            return self.end;
        }
        let s = &text[self.start..self.end];
        if self.width == s.len() && s.is_ascii() && !s.as_bytes().contains(&b'\t') {
            return self.start + column;
        }
        let mut col = 0;
        for (offset, g) in s.grapheme_indices(true) {
            let next = advance(col, g);
            if column < (col + next).div_ceil(2) {
                return self.start + offset;
            }
            col = next;
        }
        self.end
    }
}

pub(super) struct Layout {
    pub lines: Vec<Row>,
    pub width: usize,
    pub revision: u64,
    pub limit: Option<usize>,
}

impl Layout {
    pub fn build(ed: &Editor, limit: Option<usize>) -> Self {
        let text = &ed.text;
        let mut rows = Vec::new();
        let mut p = 0;
        loop {
            let end = text[p..].find(['\r', '\n']).map_or(text.len(), |n| p + n);
            if let Some(limit) = limit {
                // NpReCreate switches the multiline edit control from
                // ES_AUTOHSCROLL to wrapping. Break on blanks where possible.
                while p < end {
                    let mut width = 0;
                    let mut cut = end;
                    let mut last_break = None;
                    for (offset, g) in text[p..end].grapheme_indices(true) {
                        let next = advance(width, g);
                        if next > limit && offset > 0 {
                            (cut, width) = last_break.unwrap_or((p + offset, width));
                            break;
                        }
                        width = next;
                        if matches!(g, " " | "\t") {
                            last_break = Some((p + offset + g.len(), width));
                        }
                    }
                    rows.push(Row {
                        start: p,
                        end: cut,
                        width,
                    });
                    p = cut;
                }
                if rows.last().is_none_or(|row| row.end != end) {
                    rows.push(Row {
                        start: p,
                        end,
                        width: 0,
                    });
                }
            } else {
                rows.push(Row {
                    start: p,
                    end,
                    width: columns(&text[p..end]),
                });
            }
            if end == text.len() {
                break;
            }
            p = end
                + if text[end..].starts_with("\r\n") {
                    2
                } else {
                    1
                };
        }
        let width = rows.iter().map(|r| r.width).max().unwrap_or(0);
        Self {
            lines: rows,
            width,
            revision: ed.revision,
            limit,
        }
    }

    pub fn locate(&self, text: &str, offset: usize, upstream: bool) -> (usize, usize) {
        let mut row = self
            .lines
            .partition_point(|line| line.start <= offset)
            .saturating_sub(1);
        if upstream && row != 0 && self.lines[row - 1].end == offset {
            row -= 1;
        }
        (self.lines[row].column(text, offset), row)
    }

    pub fn at(&self, text: &str, col: usize, row: usize) -> (usize, bool) {
        let Some(line) = self.lines.get(row) else {
            return (text.len(), false);
        };
        let offset = line.position(text, col);
        (
            offset,
            offset == line.end && self.lines.get(row + 1).is_some_and(|r| r.start == offset),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixed_endings_tabs_and_empty_rows() {
        let ed = Editor::from_text("a\tb\r\n\r\n🤝🏾e\u{301}\r".into());
        for limit in [None, Some(12)] {
            let l = Layout::build(&ed, limit);
            assert_eq!(
                l.lines.iter().map(|line| line.width).collect::<Vec<_>>(),
                [9, 0, 2, 0]
            );
            assert_eq!(l.at(&ed.text, 3, 0).0, 1);
            assert_eq!(l.at(&ed.text, 7, 0).0, 2);
            assert_eq!(l.locate(&ed.text, ed.text.len(), false), (0, 3));
        }
    }

    #[test]
    fn wrap_and_affinity() {
        let ed = Editor::from_text("one two threeee".into());
        let l = Layout::build(&ed, Some(5));
        assert_eq!(
            l.lines
                .iter()
                .map(|line| &ed.text[line.start..line.end])
                .collect::<Vec<_>>(),
            ["one ", "two ", "three", "ee"]
        );
        assert_eq!(l.at(&ed.text, 4, 0), (4, true));
        assert_eq!(l.locate(&ed.text, 4, true), (4, 0));
        assert_eq!(l.locate(&ed.text, 4, false), (0, 1));
        assert_eq!(Layout::build(&Editor::default(), Some(1)).lines.len(), 1);
    }
}
