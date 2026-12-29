//! NPPRINT.C::PageSetupDlgProc and the no-printer path of M_PRINTSETUP.
//! Dialog units are converted to VGA pixel positions using the USA resources.
use super::document::{Change, Editor};
use crate::{api::*, gdi::*};
use std::cell::Cell;
use unicode_segmentation::UnicodeSegmentation;

pub(crate) const LABEL: Font = Font::NormalBold;
const HIGHLIGHT: Color = NAVY;

/// Remember the last client-relative location after clamping the overlay to
/// the desktop. Dialogs may extend into the parent title or a neighboring window.
#[derive(Default)]
pub(crate) struct Position {
    at: Cell<Rect>,
    dragging: Option<(i32, i32)>,
}

impl Position {
    pub fn open(&mut self, initial: Rect) {
        self.at.set(initial);
        self.dragging = None;
    }
    pub fn place(&self, c: &Canvas, client: Rect) -> Rect {
        let mut r = self.at.get().offset(client.x, client.y);
        r.x = r.x.clamp(0, (c.w - r.w).max(0));
        r.y = r.y.clamp(0, (c.h - r.h).max(0));
        self.at.set(r.offset(-client.x, -client.y));
        r
    }
    pub fn rect(&self) -> Rect {
        self.at.get()
    }
    pub fn drag(&mut self, event: &Event) -> bool {
        let mut r = self.at.get();
        match *event {
            Event::Down(x, y, Mouse::Left, _, _)
                if Rect::new(r.x + 25, r.y + 5, r.w - 31, 19).contains(x, y) =>
            {
                self.dragging = Some((x - r.x, y - r.y));
                true
            }
            Event::Move(x, y, _) if self.dragging.is_some() => {
                let (ox, oy) = self.dragging.unwrap();
                r.x = x - ox;
                r.y = y - oy;
                self.at.set(r);
                true
            }
            Event::Up(..) | Event::Blur => self.dragging.take().is_some(),
            _ => false,
        }
    }
}

pub(super) fn dismiss(e: &Event) -> bool {
    matches!(
        e,
        Event::Key(Key::Escape, _)
            | Event::Key(Key::F(4), Mods { alt: true, .. })
            | Event::Key(Key::Char('w'), Mods { cmd: true, .. })
    )
}

pub(crate) fn frame(c: &mut Canvas, r: Rect, title: &str, active: bool) {
    let blue = if active { NAVY } else { WHITE };
    c.fill(r, BLACK);
    c.fill(r.inset(1), blue);
    c.fill(Rect::new(r.x + 5, r.y + 4, r.w - 10, r.h - 9), WHITE);
    let bar = Rect::new(r.x + 6, r.y + 5, r.w - 12, 19);
    c.fill(bar, BLACK);
    let icon = Rect::new(bar.x, bar.y, 18, 18);
    c.fill(icon, GRAY);
    c.fill(Rect::new(icon.x + 3, icon.y + 8, 13, 3), DARK);
    c.fill(Rect::new(icon.x + 2, icon.y + 7, 13, 3), BLACK);
    c.fill(Rect::new(icon.x + 3, icon.y + 8, 11, 1), WHITE);
    let caption = Rect::new(bar.x + 19, bar.y, bar.w - 19, 18);
    c.fill(caption, blue);
    c.center(
        caption,
        title,
        Font::System,
        if active { WHITE } else { BLACK },
    );
}

pub(crate) fn label(c: &mut Canvas, x: i32, y: i32, words: &str) {
    c.label(x, y, words, LABEL, BLACK);
}

pub(crate) fn button(
    c: &mut Canvas,
    r: Rect,
    text: &str,
    default: bool,
    enabled: bool,
    focus: bool,
) {
    c.button_with(
        r,
        text,
        ButtonStyle {
            default,
            focused: focus,
            disabled: !enabled,
            ..ButtonStyle::default()
        },
    );
}

#[derive(Default)]
pub(crate) struct Field {
    pub(super) ed: Editor,
    selecting: bool,
    password: bool,
}

impl Field {
    /// ES_PASSWORD. The caret and mouse hit testing must use the width of
    /// the mask glyph, never the underlying text or its character widths.
    pub(crate) fn password() -> Self {
        Self {
            password: true,
            ..Self::default()
        }
    }
    fn glyph<'a>(&self, g: &'a str) -> &'a str {
        if self.password { "*" } else { g }
    }
    fn prefix_width(&self) -> i32 {
        let prefix = &self.ed.text[..self.ed.sel.cursor];
        if self.password {
            LABEL.width(&"*".repeat(prefix.graphemes(true).count()))
        } else {
            LABEL.width(prefix)
        }
    }
    pub(crate) fn select_all(&mut self) {
        self.ed.select_all();
    }
    pub(crate) fn set_text(&mut self, s: &str) {
        self.ed = Editor::from_text(s.to_owned());
        self.ed.select_all();
        self.selecting = false;
    }
    pub fn text(&self) -> &str {
        &self.ed.text
    }
    fn scroll(&self, r: Rect) -> i32 {
        (self.prefix_width() + 8 - r.w).max(0)
    }
    fn char_at(&self, x: i32, r: Rect) -> usize {
        let mut at = r.x + 3 - self.scroll(r);
        for (i, g) in self.ed.text.grapheme_indices(true) {
            let width = LABEL.width(self.glyph(g)) - LABEL.overhang();
            if x < at + width / 2 {
                return i;
            }
            at += width;
        }
        self.ed.text.len()
    }
    pub fn draw(&self, c: &mut Canvas, r: Rect, focus: bool, now: u64) {
        c.fill(r, WHITE);
        c.frame(r, BLACK);
        c.push_clip(r.inset(1));
        let mut x = r.x + 3 - self.scroll(r);
        let y = r.y + 3;
        let selection = self.ed.sel.range();
        for (i, g) in self.ed.text.grapheme_indices(true) {
            let g = self.glyph(g);
            let w = LABEL.width(g) - LABEL.overhang();
            let marked = focus && selection.contains(&i);
            if marked {
                c.fill(
                    Rect::new(x, y, w + LABEL.overhang(), LABEL.height() + 1),
                    HIGHLIGHT,
                );
            }
            c.text(x, y, g, LABEL, if marked { WHITE } else { BLACK });
            x += w;
        }
        // EDITSL.C creates a one-pixel caret in single-line controls.
        // Invert the cell so it also shows over a selected field.
        if focus && crate::control::caret_visible(now) {
            // EDITSL.C::SLIchToLeftXPos subtracts charOverhang even
            // when GetTextExtent returned zero for an empty prefix.
            let pos = r.x + 3 - self.scroll(r) + self.prefix_width() - LABEL.overhang();
            c.invert(Rect::new(pos, y, 1, LABEL.height() + 1));
        }
        c.pop_clip();
    }
    pub fn event(&mut self, e: &Event, r: Rect, limit: usize, now: u64) -> Action {
        match e {
            Event::Text(text) | Event::Paste(text) => {
                let length = self.ed.text.graphemes(true).count()
                    - self.ed.selected().graphemes(true).count();
                let input: String = text
                    .graphemes(true)
                    .take_while(|g| !g.chars().any(char::is_control))
                    .take(limit.saturating_sub(length))
                    .collect();
                if !input.is_empty() {
                    self.ed.replace(&input, Change::Type, now);
                }
            }
            Event::Down(x, y, Mouse::Left, m, n) if r.contains(*x, *y) => {
                if *n > 1 {
                    self.ed.select_all();
                } else {
                    self.ed.move_to(self.char_at(*x, r), m.shift);
                    self.selecting = true;
                }
            }
            Event::Up(..) | Event::Blur => self.selecting = false,
            Event::Move(x, _, _) if self.selecting => self.ed.move_to(self.char_at(*x, r), true),
            Event::Key(k, m) => match k {
                Key::Home => self.ed.move_to(0, m.shift),
                Key::End => self.ed.move_to(self.ed.text.len(), m.shift),
                Key::Left | Key::Right => {
                    let left = *k == Key::Left;
                    let pos = if m.cmd {
                        if left { 0 } else { self.ed.text.len() }
                    } else if self.ed.sel.any() && !m.shift {
                        if left {
                            self.ed.sel.range().start
                        } else {
                            self.ed.sel.range().end
                        }
                    } else {
                        self.ed.step(left, m.ctrl || m.alt)
                    };
                    self.ed.move_to(pos, m.shift);
                }
                // EDITSL.C::SLKeyDownHandler and SLCharHandler share
                // the original Insert/Delete bindings and Ctrl+C/X/V.
                Key::Char('c') | Key::Insert
                    if !self.password && m.shortcut() && self.ed.sel.any() =>
                {
                    return Action::Copy(self.ed.selected().to_owned());
                }
                Key::Char('x') | Key::Delete
                    if !self.password
                        && self.ed.sel.any()
                        && (if *k == Key::Delete {
                            m.shift
                        } else {
                            m.shortcut()
                        }) =>
                {
                    let text = self.ed.selected().to_owned();
                    self.ed.replace("", Change::Separate, now);
                    return Action::Copy(text);
                }
                Key::Insert if m.shift => return Action::Paste,
                Key::Char('v') if m.shortcut() => return Action::Paste,
                Key::Backspace if m.alt => self.ed.undo(),
                Key::Delete if m.ctrl => self.ed.clear_to_end(self.ed.text.len(), now),
                Key::Backspace | Key::Delete => {
                    self.ed
                        .delete(*k == Key::Backspace || m.shift, m.shortcut(), now)
                }
                Key::Char('a') if m.shortcut() => self.ed.select_all(),
                Key::Char('z') if m.shortcut() => {
                    if m.shift {
                        self.ed.redo()
                    } else {
                        self.ed.undo()
                    }
                }
                _ => {}
            },
            _ => {}
        }
        Action::None
    }
}

const PAGE_FIELDS: [Rect; 6] = [
    Rect::new(84, 34, 105, 20),
    Rect::new(84, 65, 105, 20),
    Rect::new(68, 112, 61, 20),
    Rect::new(198, 113, 61, 20),
    Rect::new(66, 143, 61, 20),
    Rect::new(198, 143, 61, 20),
];
const OK: Rect = Rect::new(206, 29, 70, 26);
const CANCEL: Rect = Rect::new(206, 60, 70, 26);

#[derive(Default)]
pub(crate) struct Setup {
    page: Option<bool>,
    pos: Position,
    saved: Option<[String; 6]>,
    fields: [Field; 6],
    focus: usize,
}
impl Setup {
    /// NPPRINT.C::PageSetupDlgProc, the last committed chPageText values.
    /// Inches are stored in left, right, top, bottom order after the formats.
    pub(crate) fn page_settings(&self) -> [String; 6] {
        self.saved
            .clone()
            .unwrap_or_else(|| ["&f", "Page &p", ".75", ".75", "1", "1"].map(str::to_owned))
    }

    pub fn show(&mut self, page: bool) {
        self.page = Some(page);
        if page {
            self.pos.open(Rect::new(16, -8, 294, 183));
            let saved = self.page_settings();
            for (field, value) in self.fields.iter_mut().zip(&saved) {
                field.set_text(value);
            }
            self.focus(0);
        } else {
            self.pos.open(Rect::new(88, 92, 406, 169));
            self.focus = 6;
        }
    }
    pub fn visible(&self) -> bool {
        self.page.is_some()
    }
    pub fn cursor(&self, x: i32, y: i32) -> Cursor {
        let r = self.pos.rect();
        if self.page == Some(true) && PAGE_FIELDS.iter().any(|a| a.contains(x - r.x, y - r.y)) {
            Cursor::Text
        } else {
            Cursor::Arrow
        }
    }
    fn focus(&mut self, i: usize) {
        self.focus = i;
        if let Some(field) = self.fields.get_mut(i) {
            field.ed.select_all();
        }
    }
    fn accept(&mut self) -> Action {
        if self.page == Some(true) {
            let settings = std::array::from_fn(|i| self.fields[i].text().to_owned());
            if let Err(index) = super::print::check_margins(&settings) {
                if let Some(i) = index {
                    self.focus(i);
                }
                // MESSAGES/USA/NOTEPAD.RC::IDS_BADMARG
                return Action::Message("Notepad".into(), concat!(
                    "The Margin values are not correct. Either they are not numeric characters ",
                    "or they don't fit the dimensions of the page. Try either entering a number ",
                    "or decreasing the margins."
                ).into());
            }
            self.saved = Some(settings);
        }
        self.page = None;
        Action::None
    }
    pub fn event(&mut self, e: &Event, _client: Rect, now: u64) -> Action {
        if self.pos.drag(e) {
            return Action::None;
        }
        let r = self.pos.rect();
        let page = self.page == Some(true);
        match *e {
            _ if dismiss(e) => self.page = None,
            Event::Key(Key::Enter, _) => {
                if self.focus == 7 {
                    self.page = None
                } else {
                    return self.accept();
                }
            }
            Event::Key(Key::Tab, m) if page => {
                self.focus((self.focus + if m.shift { 7 } else { 1 }) % 8)
            }
            Event::Key(Key::Space, _) if self.focus >= 6 => {
                if self.focus == 7 {
                    self.page = None
                } else {
                    return self.accept();
                }
            }
            Event::Down(x, y, Mouse::Left, _, n) => {
                let x = x - r.x;
                let y = y - r.y;
                if n >= 2 && Rect::new(6, 5, 19, 18).contains(x, y) {
                    self.page = None;
                } else if !page {
                    if Rect::new(175, 126, 58, 28).contains(x, y) {
                        self.page = None;
                    }
                } else if OK.contains(x, y) {
                    return self.accept();
                } else if CANCEL.contains(x, y) {
                    self.page = None;
                } else if let Some(i) = PAGE_FIELDS.iter().position(|a| a.contains(x, y)) {
                    self.focus = i;
                    return self.fields[i].event(e, PAGE_FIELDS[i].offset(r.x, r.y), 63, now);
                }
            }
            Event::Key(Key::Char(ch), m) if m.alt && page => {
                if let Some(i) = "hflrtb".find(ch) {
                    self.focus(i);
                }
            }
            _ if page && self.focus < 6 => {
                return self.fields[self.focus].event(
                    e,
                    PAGE_FIELDS[self.focus].offset(r.x, r.y),
                    63,
                    now,
                );
            }
            _ => {}
        }
        Action::None
    }
    pub fn draw(&self, c: &mut Canvas, client: Rect, now: u64) {
        let Some(page) = self.page else { return };
        let r = self.pos.place(c, client);
        let (x, y) = (r.x, r.y);
        if page {
            frame(c, r, "Page Setup", true);
            c.frame(Rect::new(x + 14, y + 98, 263, 74), BLACK);
            c.fill(Rect::new(x + 21, y + 96, 49, 8), WHITE);
            label(c, x + 23, y + 95, "Margins");
            let labels = [
                (17, 34, "&Header:"),
                (17, 65, "&Footer:"),
                (26, 115, "&Left:"),
                (145, 115, "&Right:"),
                (26, 143, "&Top:"),
                (145, 144, "&Bottom:"),
            ];
            for (i, (dx, dy, text)) in labels.into_iter().enumerate() {
                label(c, x + dx, y + dy, text);
                self.fields[i].draw(c, PAGE_FIELDS[i].offset(x, y), self.focus == i, now);
            }
            button(
                c,
                OK.offset(x, y),
                "OK",
                self.focus != 7,
                true,
                self.focus == 6,
            );
            button(
                c,
                CANCEL.offset(x, y),
                "Cancel",
                self.focus == 7,
                true,
                self.focus == 7,
            );
        } else {
            frame(c, r, "Print Setup", true);
            for dy in -16i32..16 {
                for dx in -16i32..16 {
                    let dist = (dx * 2 + 1).pow(2) + (dy * 2 + 1).pow(2);
                    if dist <= 1024 {
                        c.pixel(
                            x + 39 + dx,
                            y + 72 + dy,
                            if dist < 916 { 0xffff00 } else { BLACK },
                        );
                    }
                }
            }
            c.fill(Rect::new(x + 35, y + 59, 8, 18), BLACK);
            for (i, width) in [2, 6, 6, 8, 8, 6, 6, 2].into_iter().enumerate() {
                c.fill(
                    Rect::new(x + 39 - width / 2, y + 78 + i as i32, width, 1),
                    BLACK,
                );
            }
            c.text(x + 73, y + 40, "No default printer", Font::System, BLACK);
            c.text(
                x + 73,
                y + 72,
                "Use Control Panel to install and select a default",
                Font::System,
                BLACK,
            );
            c.text(x + 73, y + 88, "printer", Font::System, BLACK);
            c.button_with(
                Rect::new(x + 175, y + 126, 58, 28),
                "OK",
                ButtonStyle {
                    default: true,
                    focused: true,
                    font: Font::System,
                    ..ButtonStyle::default()
                },
            );
        }
    }
}
