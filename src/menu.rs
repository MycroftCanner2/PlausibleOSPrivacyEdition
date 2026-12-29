//! USER/MNCOMPUT.C ItemSize, MenuComputeHelper and MNDRAW.C DrawMenuItem.
//! VGA's average System width is 8. Byte-aligned classes round each heading
//! separately. A tab reserves a shared column in drop-down menus.
use crate::{api::*, gdi::*};

pub fn plain(s: &str) -> String {
    s.replace("&&", "\0").replace('&', "").replace('\0', "&")
}
pub fn mnemonic(s: &str) -> Option<char> {
    s.split_once('&')?
        .1
        .chars()
        .next()
        .map(|x| x.to_ascii_lowercase())
}
use crate::control::system_color as sys;
fn label(c: &mut Canvas, x: i32, y: i32, s: &str, color: Color) {
    c.label(x, y, s, Font::System, color)
}
pub fn headings(bar: Rect, menus: &[Menu], align: bool) -> Vec<Rect> {
    let mut x = bar.x;
    menus
        .iter()
        .map(|(s, _)| {
            let raw = Font::System.width(&plain(s)) + 16;
            let w = if align { (raw + 4) & !7 } else { raw };
            let r = Rect::new(x, bar.y, w, bar.h - 1);
            x += w;
            r
        })
        .collect()
}
// A disabled heading and a popup whose commands are all grayed
// are different states (e.g. Effects with no open sound).
pub fn enabled(title: &str, items: &[Item]) -> bool {
    !items.is_empty()
        && (!matches!(plain(title).as_str(), "Pick" | "Display")
            || items.iter().any(|it| it.enabled && !it.label.is_empty()))
}

pub fn bar(c: &mut Canvas, r: Rect, menus: &[Menu], align: bool, current: Option<usize>) {
    if r.is_empty() {
        return;
    }
    c.push_clip(r);
    c.fill(r, sys(4));
    c.line(r.x, r.bottom() - 1, r.right() - 1, r.bottom() - 1, BLACK);
    for (i, ((s, items), area)) in menus.iter().zip(headings(r, menus, align)).enumerate() {
        let color = if !enabled(s, items) {
            sys(17)
        } else if Some(i) == current {
            c.fill(area, sys(13));
            sys(14)
        } else {
            sys(7)
        };
        label(c, area.x + 8, area.y, s, color);
    }
    c.pop_clip();
}

#[derive(Debug, Clone)]
pub struct Popup {
    pub menu: Option<usize>,
    pub selected: Option<usize>,
    pub items: Vec<Item>,
    pub r: Rect,
    tab: i32,
}
fn split(s: &str) -> (&str, &str) {
    s.split_once('\t').unwrap_or((s, ""))
}
fn height(it: &Item) -> i32 {
    if it.label.is_empty() { 7 } else { 18 }
}
impl Popup {
    pub fn new(
        menu: Option<usize>,
        anchor: Rect,
        items: Vec<Item>,
        w: i32,
        h: i32,
        key: bool,
    ) -> Self {
        let (mut left, mut right, mut cy) = (0, 0, 2);
        for it in &items {
            let (name, accel) = split(it.label);
            left = left.max(Font::System.width(&plain(name)));
            right = right.max(Font::System.width(accel));
            cy += height(it);
        }
        let tab = 16 + left + 8;
        let cx = (left + 31 + if right > 0 { right + 8 } else { 0 }).min(w);
        let x = anchor.x.min(w - cx).max(0);
        let y = (anchor.bottom() - 1).min(h - cy).max(0);
        let mut obj = Self {
            menu,
            selected: None,
            items,
            r: Rect::new(x, y, cx, cy),
            tab,
        };
        if key {
            obj.navigate(1)
        }
        obj
    }
    pub fn navigate(&mut self, delta: i32) {
        let n = self.items.len() as i32;
        let mut i = self
            .selected
            .map(|i| i as i32)
            .unwrap_or(if delta > 0 { -1 } else { 0 });
        for _ in 0..n {
            i = (i + delta).rem_euclid(n);
            if !self.items[i as usize].label.is_empty() {
                self.selected = Some(i as usize);
                return;
            }
        }
    }
    pub fn command(&self) -> Option<&'static str> {
        let it = self.items.get(self.selected?)?;
        (it.enabled && !it.label.is_empty()).then_some(it.command)
    }
    pub fn hover(&mut self, x: i32, y: i32) {
        self.selected = None;
        if !self.r.contains(x, y) {
            return;
        }
        let mut top = self.r.y + 1;
        for (i, it) in self.items.iter().enumerate() {
            let end = top + height(it);
            if y >= top && y < end && !it.label.is_empty() {
                self.selected = Some(i);
                return;
            }
            top = end;
        }
    }
    pub fn draw(&self, c: &mut Canvas) {
        c.fill(self.r.offset(1, 1), GRAY);
        c.fill(self.r, sys(4));
        c.frame(self.r, sys(6));
        let mut row = self.r.inset(1);
        c.push_clip(row);
        for (i, it) in self.items.iter().enumerate() {
            row.h = height(it);
            if it.label.is_empty() {
                c.line(
                    row.x,
                    row.y + row.h / 2,
                    row.right() - 1,
                    row.y + row.h / 2,
                    BLACK,
                );
            } else {
                let sel = self.selected == Some(i);
                if sel {
                    c.fill(row, sys(13))
                }
                let color = if !it.enabled {
                    sys(17)
                } else if sel {
                    sys(14)
                } else {
                    sys(7)
                };
                let (name, accel) = split(it.label);
                if sel && !it.enabled {
                    for (x, part) in [(row.x + 15, name), (self.r.x + self.tab, accel)] {
                        label(c, x, row.y, part, sys(14));
                        c.gray_label(x, row.y, part, Font::System, sys(13));
                    }
                } else {
                    label(c, row.x + 15, row.y, name, color);
                    c.text(self.r.x + self.tab, row.y, accel, Font::System, color);
                }
                if it.checked {
                    // VGA system checkmark, MSB on the left.
                    for (y, bits) in [1, 1, 3, 2, 6, 0xc4, 0x6c, 0x28, 0x38, 0x10]
                        .iter()
                        .enumerate()
                    {
                        for x in 0..8 {
                            if bits & (128 >> x) != 0 {
                                c.pixel(row.x + 4 + x, row.y + 3 + y as i32, color)
                            }
                        }
                    }
                }
            }
            row.y += row.h;
        }
        c.pop_clip();
    }
}
