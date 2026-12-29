//! WIN31/APPS/CALC/SCISTAT.C StatBoxProc, SetStat and CALC.DLG SB.
//! RET returns focus to the calculator. LOAD or a double click recalls a
//! row. CD removes it and CAD clears the data set. The modeless dialog
//! is a USER overlay so it can extend outside Calculator's client area.
use super::engine::{Engine, decimal};
use crate::{
    api::*,
    chrome::Frame,
    gdi::*,
    notepad::scroll::{Bar, Part},
};

const ROWS: usize = 6;
const PANEL: Rect = Rect::new(-19, -39, 258, 161);
const LIST: Rect = Rect::new(5, 24, 247, 80);
const BUTTONS: [(&str, i32); 4] = [("&RET", 8), ("&LOAD", 71), ("&CD", 134), ("C&AD", 197)];
const OWNER: Rect = Rect::new(-1, -39, 482, 337);

pub(super) struct StatsBox {
    pub focused: bool,
    index: usize,
    top: usize,
    rect: Rect,
    drag: Option<(i32, i32)>,
    scroll: Option<Part>,
}
impl Default for StatsBox {
    fn default() -> Self {
        Self {
            focused: false,
            index: 0,
            top: 0,
            rect: PANEL,
            drag: None,
            scroll: None,
        }
    }
}
impl StatsBox {
    pub fn show(&mut self, len: usize) {
        self.focused = true;
        self.clamp(len)
    }
    pub fn select_last(&mut self, len: usize) {
        self.index = len.saturating_sub(1);
        self.clamp(len)
    }
    pub fn hit(&self, x: i32, y: i32, e: &Engine) -> bool {
        e.stats_open && self.rect.contains(x, y) && (self.focused || !OWNER.contains(x, y))
    }
    fn clamp(&mut self, len: usize) {
        self.index = self.index.min(len.saturating_sub(1));
        self.top = self
            .top
            .clamp(self.index.saturating_sub(ROWS - 1), self.index)
            .min(len.saturating_sub(ROWS));
    }
    fn scrollbar(&self, len: usize) -> Bar {
        Bar {
            rect: Rect::new(LIST.right() - 17, LIST.y, 17, LIST.h),
            vertical: true,
            position: self.top,
            max: len.saturating_sub(ROWS),
        }
    }
    fn close(&mut self, e: &mut Engine) {
        e.stats.clear();
        e.stats_open = false;
        *self = Self::default();
    }
    fn command(&mut self, i: usize, e: &mut Engine) {
        match i {
            0 => self.focused = false,
            1 => {
                e.load_stat(self.index);
                self.focused = false;
            }
            2 if self.index < e.stats.len() => {
                e.stats.remove(self.index);
            }
            3 => e.stats.clear(),
            _ => {}
        }
        self.clamp(e.stats.len());
    }
    pub fn event(&mut self, event: &Event, e: &mut Engine) -> bool {
        if !e.stats_open {
            return false;
        }
        if !self.focused {
            match *event {
                Event::Down(x, y, Mouse::Left, ..) if self.hit(x, y, e) => self.focused = true,
                _ => return false,
            }
        }
        match *event {
            Event::Down(x, y, Mouse::Left, _, count) => {
                if !self.rect.contains(x, y) {
                    self.focused = false;
                    return false;
                }
                let (x, y) = (x - self.rect.x, y - self.rect.y);
                if y < 20 {
                    if x < 20 && count >= 2 {
                        self.close(e);
                    } else {
                        self.drag = Some((x, y));
                    }
                } else if e.stats.len() > ROWS && self.scrollbar(e.stats.len()).rect.contains(x, y)
                {
                    let bar = self.scrollbar(e.stats.len());
                    let hit = bar.hit(y - LIST.y);
                    self.top = match hit {
                        Part::Previous => self.top.saturating_sub(1),
                        Part::Next => (self.top + 1).min(bar.max),
                        Part::PageBack => self.top.saturating_sub(ROWS - 1),
                        Part::PageForward => (self.top + ROWS - 1).min(bar.max),
                        Part::Thumb(_) => self.top,
                    };
                    self.scroll = Some(hit);
                } else if LIST.inset(1).contains(x, y) {
                    let n = self.top + ((y - LIST.y - 1) / 13) as usize;
                    if n < e.stats.len() {
                        self.index = n;
                        if count > 1 {
                            self.command(1, e)
                        }
                    }
                }
                for (i, (_, left)) in BUTTONS.iter().enumerate() {
                    if Rect::new(*left, 114, 49, 23).contains(x, y) {
                        self.command(i, e)
                    }
                }
            }
            Event::Move(x, y, _) if self.drag.is_some() => {
                let (dx, dy) = self.drag.unwrap();
                self.rect.x = (x - dx).clamp(-19, OWNER.right() - self.rect.w);
                self.rect.y = (y - dy).clamp(-39, OWNER.bottom() - self.rect.h);
            }
            Event::Move(_, y, _) if self.scroll.is_some() => {
                if let Some(Part::Thumb(grab)) = self.scroll {
                    let bar = self.scrollbar(e.stats.len());
                    self.top = bar.drag(y - self.rect.y - LIST.y, grab);
                }
            }
            Event::Up(..) => {
                self.drag = None;
                self.scroll = None;
                return false;
            }
            Event::Blur => {
                self.focused = false;
                self.drag = None;
                self.scroll = None;
                return false;
            }
            Event::Scroll(_, _, _, dy, _) => {
                self.index = self.index.saturating_add_signed(-(dy as isize));
                self.clamp(e.stats.len())
            }
            Event::Key(Key::F(4), m) if m.alt => self.close(e),
            Event::Key(Key::Char('w'), m) if m.cmd => self.close(e),
            Event::Key(Key::Escape | Key::Enter, _) => self.command(0, e),
            Event::Key(Key::Up, _) => {
                self.index = self.index.saturating_sub(1);
                self.clamp(e.stats.len())
            }
            Event::Key(Key::Down, _) => {
                self.index += 1;
                self.clamp(e.stats.len())
            }
            Event::Key(k @ (Key::Home | Key::End | Key::PageUp | Key::PageDown), _) => {
                self.index = match k {
                    Key::Home => 0,
                    Key::End => e.stats.len().saturating_sub(1),
                    Key::PageUp => self.index.saturating_sub(ROWS - 1),
                    _ => self.index + ROWS - 1,
                };
                self.clamp(e.stats.len());
            }
            Event::Key(Key::Delete, _) => self.command(2, e),
            Event::Text(ref s) => match s.to_ascii_lowercase().as_str() {
                "r" => self.command(0, e),
                "l" => self.command(1, e),
                "c" => self.command(2, e),
                "a" => self.command(3, e),
                _ => {
                    self.focused = false;
                    return false;
                }
            },
            _ => return false,
        }
        true
    }

    pub fn draw(&self, c: &mut Canvas, r: Rect, e: &Engine) {
        if !e.stats_open {
            return;
        }
        let rect = self.rect.offset(r.x, r.y);
        // A modeless box obscured by the owner remains visible along its
        // exposed left edge. Click that edge or press Sta to bring it back.
        if !self.focused {
            let visible = Rect::new(rect.x, rect.y, r.x - 1 - rect.x, rect.h);
            if visible.is_empty() {
                return;
            }
            c.push_clip(visible);
        }
        c.fill(rect, WHITE);
        Frame {
            thick: false,
            menu: false,
            show_min: false,
            show_max: false,
            ..Frame::standard(rect)
        }
        .draw(c, "Statistics Box", self.focused, None);
        let list = LIST.offset(rect.x, rect.y);
        c.frame(list, BLACK);
        for (i, &v) in e.stats.iter().enumerate().skip(self.top).take(ROWS) {
            let row = Rect::new(
                list.x + 1,
                list.y + 1 + 13 * (i - self.top) as i32,
                list.w - 2,
                13,
            );
            if self.index == i {
                c.fill(row, NAVY)
            }
            let mut number = decimal(v, false);
            if !number.contains(['.', 'e']) {
                number.push('.')
            }
            c.text(
                row.x + if v < 0. { 2 } else { 6 },
                row.y,
                &number,
                Font::NormalBold,
                if self.index == i { WHITE } else { BLACK },
            );
        }
        if e.stats.len() > ROWS {
            let mut bar = self.scrollbar(e.stats.len());
            bar.rect = bar.rect.offset(rect.x, rect.y);
            bar.draw(c, self.scroll);
        }
        for (label, x) in BUTTONS {
            c.button(
                Rect::new(rect.x + x, rect.y + 114, 49, 23),
                label,
                false,
                x == 8,
            );
        }
        c.text(rect.x + 116, rect.y + 144, "n=", Font::NormalBold, BLACK);
        c.text(
            rect.x + 131,
            rect.y + 144,
            &e.stats.len().to_string(),
            Font::NormalBold,
            BLACK,
        );
        if !self.focused {
            c.pop_clip()
        }
    }
}
