//! Windows Help. Typed Rust counterparts of WINHELP/HELP3.1/SRC/WINAPP.
//! Project data is an inert, pre-resolved table of topics and hyperlinks.
//! No help file can run a macro, launch a program, or read an arbitrary path.
mod dialog;
mod layout;
#[cfg(test)]
mod tests;
pub mod topics;

use crate::{
    api::*,
    gdi::*,
    notepad::{
        dialogs::Setup,
        scroll::{Bar, Part},
    },
};
use dialog::{Dialog, Result as Reply};
use layout::Page;
use std::{
    cell::{Cell, Ref, RefCell},
    collections::{HashMap, VecDeque},
};
use topics::{Book, Target, Topic};

const LIMIT: usize = 40; // BACK.C and HISTORY.C use a 41-slot circular stack.
const BUTTONS: [(&str, &str); 5] = [
    ("&Contents", "contents"),
    ("&Search", "search"),
    ("&Back", "back"),
    ("His&tory", "history"),
    ("&Glossary", "glossary"),
];

#[derive(Clone, Copy)]
struct Place {
    book: &'static Book,
    topic: usize,
    scroll: usize,
}
impl Place {
    fn contents(book: &'static Book) -> Self {
        Self {
            book,
            topic: book.contents,
            scroll: 0,
        }
    }
    fn current(self) -> &'static Topic {
        &self.book.topics[self.topic]
    }
    fn key(self) -> (&'static str, usize) {
        (&self.book.id, self.topic)
    }
}
fn target(t: &Target) -> Option<Place> {
    let book = topics::book(&t.book)?;
    book.topics.get(t.topic)?;
    Some(Place {
        book,
        topic: t.topic,
        scroll: 0,
    })
}

// CONFIG.C::YArrangeButtons and HMESSAGE.C::CreateCoreButtons. The
// original HPJ adds Glossary to the standard four. Wrap as a group.
#[derive(Clone, Copy)]
struct View {
    width: i32,
    per_row: i32,
    body: Rect,
}
impl View {
    fn new(w: i32, h: i32) -> Self {
        let width = w.clamp(1, 59);
        let per_row = (w / width).max(1);
        let top = (1 + (BUTTONS.len() as i32 - 1) / per_row) * 21;
        Self {
            width,
            per_row,
            body: Rect::new(0, top, w.max(1), (h - top).max(1)),
        }
    }
    fn button(self, index: usize) -> Rect {
        let i = index as i32;
        Rect::new(
            (i % self.per_row) * self.width,
            (i / self.per_row) * 21,
            self.width,
            21,
        )
    }
    fn bar(self, page: &Page, scroll: usize) -> Option<Bar> {
        let max = (page.height - self.body.h).max(0) as usize;
        (max > 0).then_some(Bar {
            rect: Rect::new(self.body.right() - 17, self.body.y, 17, self.body.h),
            vertical: true,
            position: scroll.min(max),
            max,
        })
    }
}

#[derive(Clone, Copy)]
enum Capture {
    Button(usize, bool),
    Link(usize, bool),
    Bar(Part, i32, u64),
}

pub struct Help {
    original: &'static Book,
    drawn: Cell<bool>,
    search_first: bool,
    current: Place,
    back: VecDeque<Place>,
    history: VecDeque<Place>,
    bookmarks: Vec<(String, Place)>,
    notes: HashMap<(&'static str, usize), String>,
    page: RefCell<Option<(Rect, Page)>>,
    focused: Option<usize>,
    capture: Option<Capture>,
    dialog: Option<Dialog>,
    print: Setup,
    client: Cell<Rect>,
    topmost: bool,
    now: u64,
    skip_char: Option<char>,
}
impl Help {
    pub fn new(kind: Kind) -> Self {
        let current = Place::contents(topics::for_kind(kind));
        Self {
            original: current.book,
            drawn: Cell::new(false),
            search_first: false,
            current,
            back: VecDeque::new(),
            history: VecDeque::from([current]),
            bookmarks: Vec::new(),
            notes: HashMap::new(),
            page: RefCell::default(),
            focused: None,
            capture: None,
            dialog: None,
            print: Setup::default(),
            client: Cell::new(Rect::new(217, 44, 417, 430)),
            topmost: false,
            now: 0,
            skip_char: None,
        }
    }
    fn page(&self, v: View) -> Ref<'_, Page> {
        let area = v.body;
        if self
            .page
            .borrow()
            .as_ref()
            .is_none_or(|(last, _)| *last != area)
        {
            let topic = self.current.current();
            let mut p = Page::build(topic, area.w);
            if p.height > area.h {
                p = Page::build(topic, (area.w - 17).max(1));
            }
            self.page.replace(Some((area, p)));
        }
        Ref::map(self.page.borrow(), |cache| &cache.as_ref().unwrap().1)
    }
    // BACK.C stores the reading position, HISTORY.C lists the most
    // recently viewed topic first. Going back must not push itself again.
    fn jump(&mut self, next: Place, save: bool) {
        if save && self.current.key() != next.key() {
            self.back.push_back(self.current);
            if self.back.len() > LIMIT {
                self.back.pop_front();
            }
        }
        self.current = next;
        self.history.retain(|p| p.key() != next.key());
        self.history.push_front(next);
        self.history.truncate(LIMIT);
        self.focused = None;
        self.capture = None;
        self.page.take();
    }
    fn enabled(&self, i: usize) -> bool {
        match i {
            2 => !self.back.is_empty(),
            4 => topics::book("glossary").is_some(),
            _ => true,
        }
    }
    fn move_by(&mut self, v: View, amount: i32) {
        let max = (self.page(v).height - v.body.h).max(0) as usize;
        self.current.scroll = self
            .current
            .scroll
            .min(max)
            .saturating_add_signed(amount as isize)
            .min(max);
    }
    fn hit(&self, v: View, x: i32, y: i32) -> Option<usize> {
        if !v.body.contains(x, y) {
            return None;
        }
        let p = self.page(v);
        let scroll = v.bar(&p, self.current.scroll).map_or(0, |bar| bar.position);
        p.hit(x, y - v.body.y + scroll as i32)
    }
    fn follow(&mut self, v: View, index: usize) -> Action {
        let (link, anchor) = {
            let page = self.page(v);
            let Some(&link) = page.links.get(index) else {
                return Action::None;
            };
            (link, page.bounds(index).unwrap_or_default())
        };
        if let Some(place) = target(link) {
            if link.popup {
                let pos = anchor.offset(0, v.body.y - self.current.scroll as i32);
                self.dialog = Some(Dialog::popup(place, pos, self.client.get()));
            } else {
                self.jump(place, true);
            }
            Action::None
        } else {
            Action::Message("Windows Help".into(), "Help topic does not exist.".into())
        }
    }
    fn cycle(&mut self, v: View, reverse: bool) {
        let page = self.page(v);
        let n = page.links.len();
        if n == 0 {
            return;
        }
        let index = match (self.focused, reverse) {
            (None, false) => 0,
            (None, true) => n - 1,
            (Some(i), true) => (i + n - 1) % n,
            (Some(i), false) => (i + 1) % n,
        };
        let focus = page.bounds(index);
        drop(page);
        self.focused = Some(index);
        if let Some(r) = focus {
            self.move_by(v, 0);
            let top = self.current.scroll as i32;
            if r.y < top {
                self.move_by(v, r.y - top - 8);
            } else if r.bottom() > top + v.body.h {
                self.move_by(v, r.bottom() - top - v.body.h + 8);
            }
        }
    }
    fn command(&mut self, cmd: &str) -> Action {
        self.capture = None;
        match cmd {
            "contents" => self.jump(Place::contents(self.current.book), true),
            "back" => {
                if let Some(next) = self.back.pop_back() {
                    self.jump(next, false)
                }
            }
            "history" => self.dialog = Some(Dialog::history(&self.history, self.client.get())),
            "search" | "search_help" => {
                self.dialog = Some(Dialog::search(self.current.book, self.client.get()))
            }
            "use_help" | "help" | "glossary" => {
                if let Some(book) = topics::book(if cmd == "glossary" {
                    "glossary"
                } else {
                    "winhelp"
                }) {
                    self.jump(Place::contents(book), true);
                }
            }
            "open" => self.dialog = Some(Dialog::open(self.current)),
            "copy" => {
                let r = self.client.get();
                let text = self.page(View::new(r.w, r.h)).copy_text();
                self.dialog = Some(Dialog::copy(text));
            }
            "annotate" => {
                self.dialog = Some(Dialog::annotate(
                    self.notes
                        .get(&self.current.key())
                        .map_or("", String::as_str),
                ))
            }
            "define" => self.dialog = Some(Dialog::define(self.current, &self.bookmarks)),
            "bookmarks" => self.dialog = Some(Dialog::bookmarks(&self.bookmarks)),
            "print" | "print_setup" => self.print.show(false),
            "always_on_top" => self.topmost = !self.topmost,
            "about_help" => self.dialog = Some(Dialog::about()),
            "exit" => return Action::Close,
            _ => {}
        }
        Action::None
    }
    fn dialog_reply(&mut self, result: Reply) -> Action {
        if let Reply::Action(a) = result {
            return a;
        }
        self.dialog = None;
        if std::mem::take(&mut self.search_first) && matches!(result, Reply::Cancel) {
            return Action::Close;
        }
        match result {
            Reply::Go(place) => self.jump(place, true),
            Reply::Define(name) => {
                self.bookmarks
                    .retain(|(n, _)| !n.eq_ignore_ascii_case(&name));
                self.bookmarks.push((name, self.current));
                self.bookmarks.sort_by_cached_key(|(n, _)| n.to_lowercase());
            }
            Reply::Delete(index) => {
                self.bookmarks.remove(index);
            }
            Reply::Annotate(note) => {
                if note.is_empty() {
                    self.notes.remove(&self.current.key());
                } else {
                    self.notes.insert(self.current.key(), note);
                }
            }
            Reply::Copy(text) => return Action::Copy(text),
            _ => {}
        }
        Action::None
    }
    fn scroll_part(&mut self, v: View, part: Part) {
        let amount = match part {
            Part::Previous => -16,
            Part::Next => 16,
            Part::PageBack => -(v.body.h - 16).max(1),
            Part::PageForward => (v.body.h - 16).max(1),
            Part::Thumb(_) => return,
        };
        self.move_by(v, amount);
    }
    fn key(&mut self, v: View, k: Key, m: Mods) -> Action {
        let command = match k {
            Key::Escape => "exit",
            Key::Backspace | Key::F(9) => "back",
            Key::F(1) => "use_help",
            Key::F(2) => "contents",
            Key::Char('c') | Key::Insert if m.shortcut() => {
                return Action::Copy(dialog::text(self.current.current()));
            }
            Key::Char('f') if m.shortcut() => "search",
            Key::Char('o') if m.shortcut() => "open",
            Key::Char(ch) if !m.shortcut() => {
                let cmd = match ch {
                    'c' => "contents",
                    's' => "search",
                    'b' => "back",
                    't' => "history",
                    'g' => "glossary",
                    _ => return Action::None,
                };
                if !m.alt {
                    self.skip_char = Some(ch);
                }
                cmd
            }
            Key::Tab => {
                self.cycle(v, m.shift);
                return Action::None;
            }
            Key::Enter | Key::Space if self.focused.is_some() => {
                if k == Key::Space {
                    self.skip_char = Some(' ');
                }
                return self.follow(v, self.focused.unwrap());
            }
            _ => {
                let n = match k {
                    Key::Up | Key::Left => -16,
                    Key::Down | Key::Right => 16,
                    Key::PageUp => -(v.body.h - 16).max(1),
                    Key::PageDown | Key::Space => (v.body.h - 16).max(1),
                    Key::Home => i32::MIN,
                    Key::End => i32::MAX,
                    _ => return Action::None,
                };
                self.move_by(v, n);
                return Action::None;
            }
        };
        self.command(command)
    }
}

impl App for Help {
    fn title(&self) -> String {
        self.current.book.title.clone()
    }
    // WINAPP/HMESSAGE.C PrintHelpFile uses the active topic, even after a
    // jump to another Help project. The desktop owns the native print sheet.
    fn print_job(&self) -> Result<crate::printing::PrintJob, String> {
        Page::print_topic(self.current.current())
    }
    fn overlay_only(&self) -> bool {
        self.search_first
    }
    fn always_on_top(&self) -> bool {
        self.topmost
    }
    fn menus(&self) -> Vec<Menu> {
        let i = Item::new;
        let mut marks = vec![i("&Define...", "define")];
        if !self.bookmarks.is_empty() {
            marks.extend([Item::sep(), i("&Go To Bookmark...", "bookmarks")]);
        }
        vec![
            (
                "&File",
                vec![
                    i("&Open...", "open"),
                    Item::sep(),
                    i("&Print Topic", "print"),
                    i("P&rint Setup...", "print_setup"),
                    Item::sep(),
                    i("E&xit", "exit"),
                ],
            ),
            (
                "&Edit",
                vec![
                    i("&Copy...", "copy"),
                    Item::sep(),
                    i("&Annotate...", "annotate"),
                ],
            ),
            ("Book&mark", marks),
            (
                "&Help",
                vec![
                    i("&How to Use Help", "use_help"),
                    i("Always on &Top", "always_on_top").checked(self.topmost),
                    Item::sep(),
                    i("&About Help...", "about_help"),
                ],
            ),
        ]
    }
    fn draw(&self, c: &mut Canvas, r: Rect, _active: bool, _now: u64) {
        self.drawn.set(true);
        self.client.set(r);
        let v = View::new(r.w, r.h);
        c.fill(r, WHITE);
        c.fill(Rect::new(r.x, r.y, r.w, v.body.y), DARK);
        let used = (((BUTTONS.len() as i32 - 1) % v.per_row) + 1) * v.width;
        c.fill(
            Rect::new(r.x + used, r.y + v.body.y - 1, r.w - used, 1),
            BLACK,
        );
        for (i, (label, _)) in BUTTONS.iter().enumerate() {
            c.button_with(
                v.button(i).offset(r.x, r.y),
                label,
                ButtonStyle {
                    pressed: matches!(self.capture,Some(Capture::Button(n,true)) if n==i),
                    disabled: !self.enabled(i),
                    ..ButtonStyle::default()
                },
            );
        }
        let page = self.page(v);
        let bar = v.bar(&page, self.current.scroll);
        let selected = match self.capture {
            Some(Capture::Link(i, true)) => Some(i),
            _ => self.focused,
        };
        let mut body = v.body.offset(r.x, r.y);
        body.w = page.width;
        page.paint(c, body, bar.map_or(0, |b| b.position as i32), selected);
        if let Some(mut b) = bar {
            b.rect = b.rect.offset(r.x, r.y);
            let part = match self.capture {
                Some(Capture::Bar(part, y, _)) if b.hit(y) == part => Some(part),
                _ => None,
            };
            b.draw(c, part);
        }
    }
    fn inactive_title(&self) -> bool {
        self.print.visible() || self.dialog.is_some()
    }
    fn overlay_hit(&self, _x: i32, _y: i32) -> bool {
        self.inactive_title()
    }
    fn overlay(&self, c: &mut Canvas, r: Rect, now: u64) {
        if let Some(d) = &self.dialog {
            d.draw(c, r, now);
        }
        self.print.draw(c, r, now);
    }
    fn cursor(&self, x: i32, y: i32) -> Cursor {
        if let Some(d) = &self.dialog {
            return d.cursor(x, y);
        }
        if self.print.visible() {
            return Cursor::Arrow;
        }
        let r = self.client.get();
        if self.hit(View::new(r.w, r.h), x, y).is_some() {
            Cursor::Hand
        } else {
            Cursor::Arrow
        }
    }
    fn event(&mut self, e: Event, w: i32, h: i32) -> Action {
        let v = View::new(w, h);
        if let Event::Tick(now) = e {
            self.now = now;
            if let Some(Capture::Bar(part, y, next)) = self.capture
                && now >= next
            {
                let bar = v.bar(&self.page(v), self.current.scroll);
                if bar.is_some_and(|b| b.hit(y) == part) {
                    self.scroll_part(v, part);
                }
                self.capture = Some(Capture::Bar(part, y, now + 65));
            }
            return Action::None;
        }
        if matches!(e, Event::Key(..) | Event::Text(_))
            && let Some(ch) = self.skip_char.take()
            && matches!(&e,Event::Text(s) if s.eq_ignore_ascii_case(&ch.to_string()))
        {
            return Action::None;
        }
        // A fresh WinHelp request from the caller names its own project
        // even if this viewer has since jumped into another help file.
        if let Event::Command(cmd @ ("contents" | "search")) = e {
            self.dialog = None;
            self.print = Setup::default();
            self.search_first = cmd == "search" && !self.drawn.get();
            if cmd == "contents" || self.current.book.id != self.original.id {
                self.jump(Place::contents(self.original), true);
            }
            if cmd == "search" {
                let mut d = Dialog::search(self.original, self.client.get());
                if self.search_first {
                    d.startup_search(self.client.get());
                }
                self.dialog = Some(d);
            }
            return Action::None;
        }
        if self.print.visible() {
            return self.print.event(&e, Rect::new(0, 0, w, h), self.now);
        }
        if let Some(d) = &mut self.dialog {
            let reply = d.event(&e, self.now);
            return self.dialog_reply(reply);
        }
        match e {
            Event::Command(cmd) => return self.command(cmd),
            Event::Key(k, m) => return self.key(v, k, m),
            Event::Scroll(_, _, _, dy, _) => self.move_by(v, dy.saturating_mul(-16)),
            Event::Down(x, y, Mouse::Left, ..) => {
                self.focused = None;
                let bar = v.bar(&self.page(v), self.current.scroll);
                if let Some(i) =
                    (0..BUTTONS.len()).find(|&i| v.button(i).contains(x, y) && self.enabled(i))
                {
                    self.capture = Some(Capture::Button(i, true));
                } else if let Some(bar) = bar.filter(|b| b.rect.contains(x, y)) {
                    let along = bar.along(x, y);
                    let part = bar.hit(along);
                    self.scroll_part(v, part);
                    self.capture = Some(Capture::Bar(part, along, self.now + 350));
                } else if let Some(i) = self.hit(v, x, y) {
                    self.capture = Some(Capture::Link(i, true));
                }
            }
            Event::Move(x, y, _) => match self.capture {
                Some(Capture::Button(i, _)) => {
                    self.capture = Some(Capture::Button(i, v.button(i).contains(x, y)))
                }
                Some(Capture::Link(i, _)) => {
                    self.capture = Some(Capture::Link(i, self.hit(v, x, y) == Some(i)))
                }
                Some(Capture::Bar(part, _, next)) => {
                    let bar = v.bar(&self.page(v), self.current.scroll);
                    if let Some(b) = bar {
                        let along = b.along(x, y);
                        if let Part::Thumb(grab) = part {
                            self.current.scroll = b.drag(along, grab);
                        }
                        self.capture = Some(Capture::Bar(part, along, next));
                    }
                }
                None => {}
            },
            Event::Up(x, y, Mouse::Left, _) => match self.capture.take() {
                Some(Capture::Button(i, _)) if v.button(i).contains(x, y) => {
                    return self.command(BUTTONS[i].1);
                }
                Some(Capture::Link(i, _)) if self.hit(v, x, y) == Some(i) => {
                    return self.follow(v, i);
                }
                _ => {}
            },
            Event::Blur => self.capture = None,
            _ => {}
        }
        Action::None
    }
}
