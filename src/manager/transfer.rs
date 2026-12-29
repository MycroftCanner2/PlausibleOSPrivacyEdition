//! PMDLGS.C MoveDlgProc, CopyDlgProc and PROGMAN.DLG MOVECOPYDLG.
//! Both templates are a CBS_SORT dropdown. The source group is eligible
//! only for copies. Item data is a group index instead of a far pointer.
use super::*;

pub(super) struct Destinations {
    ids: Vec<usize>,
    before: Option<usize>,
    first: usize,
}

impl Destinations {
    pub(super) fn new(m: &Manager, copy: bool) -> Self {
        let mut ids: Vec<_> = (0..m.groups.len())
            .filter(|&n| copy || n != m.active())
            .collect();
        ids.sort_by_cached_key(|&n| m.groups[n].name.to_ascii_lowercase());
        Self {
            ids,
            before: None,
            first: 0,
        }
    }

    pub(super) fn id(&self, selected: usize) -> usize {
        self.ids[selected]
    }
    pub(super) fn len(&self) -> usize {
        self.ids.len()
    }

    fn control(r: Rect) -> Rect {
        Rect::new(r.x + 14, r.y + 84, 228.min(r.w - 118), 20)
    }
    fn dropdown(&self, r: Rect) -> Rect {
        let b = Self::control(r);
        Rect::new(
            b.x,
            b.bottom() - 1,
            b.w,
            2 + 13 * (self.ids.len().min(3) as i32),
        )
    }

    pub(super) fn navigate(&mut self, selected: usize) {
        self.first = self.first.min(selected).max(selected.saturating_sub(2));
    }

    pub(super) fn toggle(&mut self, selected: usize) {
        if !self.close() {
            self.before = Some(selected);
        }
    }
    pub(super) fn close(&mut self) -> bool {
        self.before.take().is_some()
    }
    pub(super) fn cancel(&mut self, selected: &mut usize) -> bool {
        if let Some(n) = self.before.take() {
            *selected = n;
            self.navigate(n);
            true
        } else {
            false
        }
    }
    pub(super) fn click(&mut self, r: Rect, x: i32, y: i32, selected: &mut usize) -> bool {
        let list = self.dropdown(r);
        if Self::control(r).contains(x, y) {
            self.toggle(*selected);
            return true;
        }
        if self.before.is_some() && list.contains(x, y) {
            if self.len() > 3 && x >= list.right() - 16 {
                if y < list.y + list.h / 2 {
                    self.first = self.first.saturating_sub(1)
                } else {
                    self.first = (self.first + 1).min(self.len() - 3)
                }
            } else {
                *selected = (self.first + ((y - list.y - 1) / 13) as usize).min(self.len() - 1);
                self.close();
            }
            return true;
        }
        self.close()
    }

    pub(super) fn paint(&self, c: &mut Canvas, r: Rect, m: &Manager, copy: bool, selected: usize) {
        let g = &m.groups[m.active()];
        let font = Font::NormalBold;
        let label = if copy {
            "Copy Program Item:"
        } else {
            "Move Program Item:"
        };
        for (dy, s, desc) in [
            (29, label, &g.items[0].name),
            (45, "From Program Group:", &g.name),
        ] {
            c.text(r.x + 14, r.y + dy, s, font, BLACK);
            c.push_clip(Rect::new(r.x + 145, r.y + dy, r.w - 234, 15));
            c.text(r.x + 145, r.y + dy, desc, font, BLACK);
            c.pop_clip();
        }
        c.label(r.x + 14, r.y + 65, "&To Group:", font, BLACK);
        let control = Self::control(r);
        c.frame(control, BLACK);
        let arrow = Rect::new(control.right() - 17, control.y + 1, 16, control.h - 2);
        let label = Rect::new(control.x + 2, control.y + 2, control.w - 20, control.h - 4);
        let item = |c: &mut Canvas, n: usize, row: Rect, selected: bool, closed: bool| {
            c.push_clip(row);
            if selected {
                c.fill(row, sys(13))
            }
            let (dx, dy) = if closed { (1, 1) } else { (2, 0) };
            c.text(
                row.x + dx,
                row.y + dy,
                &m.groups[self.id(n)].name,
                font,
                sys(if selected { 14 } else { 8 }),
            );
            if selected && closed {
                // Combo focus uses an alternating black and inverted border.
                for y in row.y..row.bottom() {
                    for x in row.x..row.right() {
                        if (x == row.x || x == row.right() - 1)
                            ^ (y == row.y || y == row.bottom() - 1)
                        {
                            let dark = (x - row.x + y - row.y) % 2 == 1;
                            c.pixel(
                                x,
                                y,
                                if dark {
                                    BLACK
                                } else {
                                    Rop3::DSTINVERT.apply(BLACK, BLACK, sys(13))
                                },
                            );
                        }
                    }
                }
            }
            c.pop_clip();
        };
        item(c, selected, label, self.before.is_none(), true);
        c.fill(arrow, GRAY);
        c.line(arrow.x, arrow.y, arrow.x, arrow.bottom() - 1, BLACK);
        c.line(arrow.x + 1, arrow.y, arrow.x + 1, arrow.bottom() - 2, WHITE);
        c.line(arrow.x + 1, arrow.y, arrow.right() - 2, arrow.y, WHITE);
        for i in 0..2 {
            c.line(
                arrow.right() - 1 - i,
                arrow.y + i,
                arrow.right() - 1 - i,
                arrow.bottom() - 1,
                DARK,
            );
            c.line(
                arrow.x + 1 + i,
                arrow.bottom() - 1 - i,
                arrow.right() - 1,
                arrow.bottom() - 1 - i,
                DARK,
            );
        }
        c.fill(Rect::new(arrow.x + 7, arrow.y + 4, 3, 3), BLACK);
        for i in 0..4 {
            c.fill(
                Rect::new(arrow.x + 5 + i, arrow.y + 7 + i, 7 - 2 * i, 1),
                BLACK,
            )
        }
        c.fill(Rect::new(arrow.x + 5, arrow.y + 12, 7, 1), BLACK);
        if self.before.is_some() {
            let list = self.dropdown(r);
            c.fill(list, WHITE);
            c.frame(list, BLACK);
            let scrollbar = if self.len() > 3 { 16 } else { 0 };
            for row in 0..self.len().min(3) {
                let rect = Rect::new(
                    list.x + 1,
                    list.y + 1 + row as i32 * 13,
                    list.w - 2 - scrollbar,
                    13,
                );
                item(
                    c,
                    self.first + row,
                    rect,
                    selected == self.first + row,
                    false,
                );
            }
            if scrollbar > 0 {
                Bar {
                    axis: 1,
                    rect: Rect::new(list.right() - 17, list.y + 1, 16, list.h - 2),
                    pos: self.first as i32,
                    max: (self.len() - 3) as i32,
                }
                .paint(c);
            }
        }
    }
}
