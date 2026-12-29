//! CLOCK.C IDM_SETFONT, CLOCK/MESSAGES/USA/FONT.DLG and SDK/COMMDLG/FONT.C.
//! CLOCK's template hides the style, size, color and effect fields. Only ANSI
//! screen faces are listed. SizeFont computes the actual clock size on paint.
use crate::{
    accessories::charmap::draw_family,
    api::{Action, Cursor, Event, Key, Mouse},
    gdi::*,
    notepad::{
        dialogs::{self, Field, Position},
        scroll::{Bar, Part},
    },
};

// CBS_SORT, CF_ANSIONLY, CF_NOVECTORFONTS and CF_NOSIMULATIONS.
pub(super) const FACES: &[(Font, &str)] = &[
    (Font::Arial, "Arial"),
    (Font::Courier, "Courier"),
    (Font::CourierNew, "Courier New"),
    (Font::Fixed, "Fixedsys"),
    (Font::Normal, "MS Sans Serif"),
    (Font::Serif, "MS Serif"),
    (Font::System, "System"),
    (Font::Times, "Times New Roman"),
];
const VISIBLE: usize = 5;
const SAMPLE: &str = "AaBbYyZz";

#[derive(Clone, Copy, PartialEq)]
enum Focus {
    Edit,
    Ok,
    Cancel,
}

pub(super) enum Reply {
    Continue(Action),
    Accept(Font),
    Cancel,
}

pub(super) struct FontDialog {
    position: Position,
    focus: Focus,
    pressed: Option<Focus>,
    scrolling: Option<Part>,
    entry: Field,
    choice: Option<usize>,
    top: usize,
    ticks: u64,
}

fn field(r: Rect) -> Rect {
    Rect::new(r.x + 16, r.y + 44, 165, 20)
}
fn list(r: Rect) -> Rect {
    Rect::new(r.x + 24, r.y + 63, 157, 67)
}
fn button(r: Rect, id: Focus) -> Rect {
    Rect::new(
        r.x + 229,
        r.y + if id == Focus::Ok { 40 } else { 68 },
        70,
        23,
    )
}

impl FontDialog {
    pub(super) fn new(face: Font) -> Self {
        let mut position = Position::default();
        // IDD_FONT at 17,71,171,129 units relative to the owner. The same
        // 7x13 dialog base and eight-pixel window alignment apply throughout.
        position.open(Rect::new(22, 91, 309, 239));
        let i = FACES
            .iter()
            .position(|(font, _)| *font == face)
            .unwrap_or(0);
        let mut entry = Field::default();
        entry.set_text(FACES[i].1);
        Self {
            position,
            focus: Focus::Edit,
            pressed: None,
            scrolling: None,
            entry,
            choice: Some(i),
            top: (i + 1).saturating_sub(VISIBLE),
            ticks: 0,
        }
    }

    fn bar(&self, r: Rect) -> Bar {
        let names = list(r);
        Bar {
            rect: Rect::new(names.right() - 17, names.y, 17, names.h),
            vertical: true,
            position: self.top,
            max: FACES.len() - VISIBLE,
        }
    }

    fn row(&self, r: Rect, x: i32, y: i32) -> Option<usize> {
        let names = list(r);
        if !names.inset(1).contains(x, y) || x >= self.bar(r).rect.x {
            return None;
        }
        let i = self.top + ((y - names.y - 1) / 13) as usize;
        (i < FACES.len()).then_some(i)
    }

    fn choose(&mut self, i: usize) {
        self.choice = Some(i);
        self.entry.set_text(FACES[i].1);
        self.top = self
            .top
            .clamp((i + 1).saturating_sub(VISIBLE), i)
            .min(FACES.len() - VISIBLE);
        self.focus = Focus::Edit;
    }

    fn accept(&mut self) -> Reply {
        if let Some(i) = self.choice {
            Reply::Accept(FACES[i].0)
        } else {
            self.entry.select_all();
            self.focus = Focus::Edit;
            Reply::Continue(Action::Message(
                "Font".into(),
                "Select an installed font from the list.".into(),
            ))
        }
    }

    pub(super) fn cursor(&self, x: i32, y: i32) -> Cursor {
        if field(self.position.rect()).contains(x, y) {
            Cursor::Text
        } else {
            Cursor::Arrow
        }
    }

    pub(super) fn event(&mut self, e: Event) -> Reply {
        let pending = Reply::Continue(Action::None);
        if self.position.drag(&e) {
            return pending;
        }
        let r = self.position.rect();
        match e {
            Event::Tick(ticks) => self.ticks = ticks,
            Event::Key(Key::Escape, _) => return Reply::Cancel,
            Event::Key(Key::Enter, _) => {
                return if self.focus == Focus::Cancel {
                    Reply::Cancel
                } else {
                    self.accept()
                };
            }
            Event::Key(Key::Space, _) if self.focus != Focus::Edit => {
                return if self.focus == Focus::Cancel {
                    Reply::Cancel
                } else {
                    self.accept()
                };
            }
            Event::Key(Key::Tab, m) => {
                let order = [Focus::Edit, Focus::Ok, Focus::Cancel];
                let n = order.iter().position(|&f| f == self.focus).unwrap();
                self.focus = order[(n + if m.shift { 2 } else { 1 }) % 3];
                if self.focus == Focus::Edit {
                    self.entry.select_all();
                }
                return pending;
            }
            Event::Key(Key::Char('f'), m) if m.alt => {
                self.focus = Focus::Edit;
                self.entry.select_all();
                return pending;
            }
            Event::Key(k @ (Key::Down | Key::Up | Key::PageUp | Key::PageDown), _) => {
                let i = self.choice.unwrap_or(self.top);
                let delta = if matches!(k, Key::PageUp | Key::PageDown) {
                    VISIBLE
                } else {
                    1
                };
                self.choose(if matches!(k, Key::Up | Key::PageUp) {
                    i.saturating_sub(delta)
                } else {
                    (i + delta).min(FACES.len() - 1)
                });
                return pending;
            }
            Event::Down(x, y, Mouse::Left, _, n) => {
                if n >= 2 && Rect::new(r.x + 5, r.y + 5, 19, 18).contains(x, y) {
                    return Reply::Cancel;
                }
                if let Some(id) = [Focus::Ok, Focus::Cancel]
                    .into_iter()
                    .find(|&id| button(r, id).contains(x, y))
                {
                    self.focus = id;
                    self.pressed = Some(id);
                    return pending;
                }
                let bar = self.bar(r);
                if bar.rect.contains(x, y) {
                    let part = bar.hit(bar.along(x, y));
                    self.scrolling = Some(part);
                    let delta = match part {
                        Part::Next => 1,
                        Part::Previous => -1,
                        Part::PageBack => -(VISIBLE as i32),
                        Part::PageForward => VISIBLE as i32,
                        Part::Thumb(_) => 0,
                    };
                    self.top = (self.top as i32 + delta).clamp(0, bar.max as i32) as usize;
                    return pending;
                }
                if let Some(i) = self.row(r, x, y) {
                    self.choose(i);
                    return if n > 1 { self.accept() } else { pending };
                }
                if field(r).contains(x, y) {
                    self.focus = Focus::Edit;
                }
            }
            Event::Move(x, y, _) if self.scrolling.is_some() => {
                if let Some(Part::Thumb(grab)) = self.scrolling {
                    let b = self.bar(r);
                    self.top = b.drag(b.along(x, y), grab);
                }
                return pending;
            }
            Event::Scroll(_, _, _, dy, _) => {
                self.top = (self.top as i32 - dy.clamp(-8, 8))
                    .clamp(0, (FACES.len() - VISIBLE) as i32) as usize;
                return pending;
            }
            Event::Up(x, y, Mouse::Left, _) => {
                self.scrolling = None;
                if let Some(id) = self.pressed.take()
                    && button(r, id).contains(x, y)
                {
                    return if id == Focus::Ok {
                        self.accept()
                    } else {
                        Reply::Cancel
                    };
                }
            }
            Event::Blur => {
                self.pressed = None;
                self.scrolling = None;
            }
            _ => {}
        }
        if self.focus == Focus::Edit {
            let previous = self.entry.text().to_owned();
            let action = self.entry.event(&e, field(r), 32, self.ticks);
            if previous != self.entry.text() {
                let prefix = self.entry.text().to_ascii_lowercase();
                self.choice = FACES
                    .iter()
                    .position(|(_, name)| name.eq_ignore_ascii_case(&prefix));
                if let Some(i) = FACES
                    .iter()
                    .position(|(_, name)| name.to_ascii_lowercase().starts_with(&prefix))
                {
                    self.top = i.min(FACES.len() - VISIBLE);
                }
            }
            return Reply::Continue(action);
        }
        pending
    }

    pub(super) fn draw(&self, c: &mut Canvas, client: Rect, now: u64) {
        let r = self.position.place(c, client);
        dialogs::frame(c, r, "Font", true);
        dialogs::label(c, r.x + 16, r.y + 29, "&Font:");
        self.entry.draw(c, field(r), self.focus == Focus::Edit, now);
        let names = list(r);
        c.frame(names, BLACK);
        for (i, &(font, name)) in FACES.iter().enumerate().skip(self.top).take(VISIBLE) {
            let row = Rect::new(
                names.x + 1,
                names.y + 1 + 13 * (i - self.top) as i32,
                139,
                13,
            );
            draw_family(c, row, name, font, self.choice == Some(i));
        }
        self.bar(r).draw(c, self.scrolling);
        for (id, label) in [(Focus::Ok, "OK"), (Focus::Cancel, "Cancel")] {
            c.button_with(
                button(r, id),
                label,
                ButtonStyle {
                    default: (id == Focus::Ok) == (self.focus != Focus::Cancel),
                    focused: self.focus == id,
                    pressed: self.pressed == Some(id),
                    ..Default::default()
                },
            );
        }
        let group = Rect::new(r.x + 19, r.y + 144, 280, 74);
        c.frame(group, BLACK);
        c.fill(Rect::new(group.x + 7, group.y - 6, 46, 13), WHITE);
        dialogs::label(c, group.x + 9, group.y - 3, "Sample");
        if let Some(i) = self.choice {
            let font = match FACES[i].0 {
                Font::Arial => Font::Arial21,
                Font::Times => Font::Times21,
                Font::CourierNew => Font::CourierNew18,
                Font::Courier => Font::Courier12,
                f => f,
            };
            let sample = Rect::new(r.x + 30, r.y + 153, 261, 60);
            c.center(sample, SAMPLE, font, BLACK);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vga_font_dialog() {
        let dialog = FontDialog::new(Font::Arial);
        let mut c = Canvas::new(640, 480);
        dialog.draw(&mut c, Rect::new(26, 64, 200, 180), 0);
        let r = dialog.position.rect().offset(26, 64);
        assert_eq!(r, Rect::new(48, 155, 309, 239));
        crate::accessories::compare_reference(&c, r, "clockfont_clean");
    }

    #[test]
    fn selecting_from_the_list_or_typing_a_name_returns_the_face() {
        let mut f = FontDialog::new(Font::Arial);
        let press = |key| Event::Key(key, Default::default());
        f.event(press(Key::Down));
        assert!(matches!(
            f.event(press(Key::Enter)),
            Reply::Accept(Font::Courier)
        ));
        f.event(Event::Text("Times New Roman".into()));
        assert!(matches!(
            f.event(press(Key::Enter)),
            Reply::Accept(Font::Times)
        ));
        let r = list(f.position.rect());
        let i = FACES.len() - VISIBLE;
        assert_eq!(f.top, i);
        assert!(
            matches!(f.event(Event::Down(r.x+3,r.y+3,Mouse::Left,Default::default(),2)),Reply::Accept(font) if font==FACES[i].0)
        );
        assert!(matches!(f.event(press(Key::Escape)), Reply::Cancel));
    }
}
