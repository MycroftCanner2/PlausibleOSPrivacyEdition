//! Port of WIN31/WIN386R/PIFEDIT/PIF.C (PifWndProc, PifAdvWndProc,
//! SetMode286, SetMode386, SetStatusText) and its three dialog templates.
//! The auxiliary windows use the same desktop canvas and VGA nonclient code.
mod dialogs;
mod format;
mod popup;

use super::*;
use crate::kernel::{read_file, write_file};
use format::{Field, File};
use std::path::{Path, PathBuf};

const FONT: Font = Font::NormalBold;
const STANDARD_HELP: &str = "Choose the DOS video mode, memory requirements and hardware used by the program. Reserve shortcut keys to pass them through to the DOS program.";
const ENHANCED_HELP: &str = "Choose text or graphics memory and full screen or windowed display. Background lets the program continue when inactive. Exclusive gives it sole use of the processor when active.";
const ADVANCED_HELP: &str = "Set foreground and background priorities, hardware access and keyboard shortcuts. OK keeps these changes in the editor. Cancel restores the previous settings. Save the PIF to write them to disk.";
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Control {
    Label,
    Group,
    Edit(Field),
    Video(u8),
    Full(bool),
    Graphics(bool),
    Base(u8),
    Enh(u32),
    Std(u32),
    VidFlag(u8),
    Trap(u8),
    Inverse(u32),
    Keyboard,
    Hotkey,
    Advanced,
    Ok,
    Cancel,
}
use Control::{
    Advanced, Base, Cancel, Edit, Enh, Full, Graphics, Group, Hotkey, Inverse, Keyboard, Label,
    Std, Trap, VidFlag, Video,
};

#[derive(Clone, Copy)]
struct Widget(Control, &'static str, i32, i32, i32, i32);
impl Widget {
    fn rect(self) -> Rect {
        let Self(_, _, x, y, w, h) = self;
        Rect::new(
            (x * 7 + 2) / 4,
            (y * 13 + 4) / 8,
            (w * 7 + 2) / 4,
            (h * 13 + 4) / 8,
        )
    }
    fn interactive(self) -> bool {
        !matches!(self.0, Label | Group)
    }
    fn radio(self) -> bool {
        matches!(self.0, Video(_) | Graphics(_) | Full(_))
    }
}

pub struct Pif {
    file: File,
    saved: File,
    original: Option<Vec<u8>>,
    accepted_name: Option<String>,
    path: Option<PathBuf>,
    enhanced: bool,
    advanced: Option<File>,
    popup: popup::Popup,
    selected: usize,
    buf: String,
    cursor: usize,
    anchor: usize,
    dragging: bool,
    pressed: Option<(usize, bool)>,
    status: String,
}

impl Default for Pif {
    fn default() -> Self {
        let file = File::new();
        Self {
            saved: file.clone(),
            original: None,
            accepted_name: None,
            file,
            path: None,
            enhanced: true,
            advanced: None,
            popup: popup::Popup::default(),
            selected: 1,
            buf: String::new(),
            cursor: 0,
            anchor: 0,
            dragging: false,
            pressed: None,
            status: String::new(),
        }
    }
}

fn radio(c: &mut Canvas, x: i32, y: i32, checked: bool) {
    for (n, span) in [1, 3, 4, 5, 5, 6, 6, 6, 5, 5, 4, 3, 1]
        .into_iter()
        .enumerate()
    {
        let cy = y + n as i32;
        let cx = x + 6;
        if n == 0 || n == 12 {
            c.line(cx - 1, cy, cx + 1, cy, BLACK)
        } else {
            c.pixel(cx - span, cy, BLACK);
            c.pixel(cx + span, cy, BLACK);
            if n == 1 || n == 11 {
                c.pixel(cx - 2, cy, BLACK);
                c.pixel(cx + 2, cy, BLACK)
            }
        }
        if checked && (3..=9).contains(&n) {
            let t = [1, 2, 3, 3, 3, 2, 1][n - 3];
            c.line(cx - t, cy, cx + t, cy, BLACK)
        }
    }
}

fn hotkey_label(file: &File) -> String {
    let (scan, flags) = file.hotkey();
    if scan == 0 {
        return "None".into();
    }
    let mut label = String::new();
    for (mask, name) in [(8, "Alt+"), (4, "Ctrl+"), (3, "Shift+")] {
        if flags & mask != 0 {
            label.push_str(name)
        }
    }
    label.push_str(&match scan {
        59..=68 => format!("F{}", scan - 58),
        87..=88 => format!("F{}", scan - 76),
        _ => scan_pairs()
            .find_map(|(ch, code)| (code == scan).then_some(ch.to_string()))
            .unwrap_or_else(|| format!("Scan {scan}")),
    });
    label
}
fn scan_pairs() -> impl Iterator<Item = (char, u16)> {
    [
        (2, "1234567890-="),
        (16, "QWERTYUIOP[]"),
        (30, "ASDFGHJKL;'"),
        (44, "ZXCVBNM,./"),
    ]
    .into_iter()
    .flat_map(|(base, chars)| chars.chars().zip(base..))
}

impl Pif {
    fn widgets(&self) -> &'static [Widget] {
        if self.advanced.is_some() {
            dialogs::ADVANCED
        } else if self.enhanced {
            dialogs::ENHANCED
        } else {
            dialogs::STANDARD
        }
    }
    fn field(&self) -> Option<Field> {
        if let Edit(f) = self.widgets()[self.selected].0 {
            Some(f)
        } else {
            None
        }
    }
    fn pending(&self) -> bool {
        self.field()
            .is_some_and(|f| self.buf != self.file.field(f, self.enhanced))
    }
    fn flush(&mut self) -> Result<(), String> {
        if let Some(f) = self.field().filter(|_| self.pending()) {
            self.file.update(f, self.enhanced, &self.buf)?;
        }
        Ok(())
    }
    fn focus(&mut self, i: usize) -> Result<(), String> {
        self.flush()?;
        self.select(i);
        Ok(())
    }
    fn select(&mut self, i: usize) {
        self.selected = i;
        self.buf = self
            .field()
            .map(|f| self.file.field(f, self.enhanced))
            .unwrap_or_default();
        self.anchor = 0;
        self.cursor = self.buf.len();
        self.status.clear();
    }
    fn range(&self) -> std::ops::Range<usize> {
        self.anchor.min(self.cursor)..self.anchor.max(self.cursor)
    }
    fn replace(&mut self, text: &str) {
        let Some(f) = self.field() else { return };
        let range = self.range();
        let room = f
            .len()
            .saturating_sub(self.buf.chars().count() - self.buf[range.clone()].chars().count());
        let s = text
            .chars()
            .filter(|c| !c.is_control() && (!f.number() || c.is_ascii_digit() || *c == '-'))
            .take(room)
            .collect::<String>();
        if !text.is_empty() && s.is_empty() {
            return;
        }
        self.cursor = range.start + s.len();
        self.anchor = self.cursor;
        self.buf.replace_range(range, &s);
        self.status.clear()
    }
    fn horizontal(&self, width: i32) -> i32 {
        (FONT.width(&self.buf[..self.cursor]) - width + 5).max(0)
    }
    fn mouse_cursor(&mut self, x: i32, extend: bool) {
        let r = self.widgets()[self.selected].rect();
        let mut pos = r.x + 3 - self.horizontal(r.w);
        let mut at = self.buf.len();
        for (idx, ch) in self.buf.char_indices() {
            let width = FONT.advance(ch);
            if x < pos + width / 2 {
                at = idx;
                break;
            }
            pos += width;
        }
        self.cursor = at;
        if !extend {
            self.anchor = at
        }
    }

    fn change_page(
        &mut self,
        enhanced: bool,
        advanced: bool,
        cancel: bool,
    ) -> Result<Action, String> {
        if !cancel {
            self.flush()?
        }
        let was_advanced = self.advanced.is_some();
        if let Some(old) = self.advanced.take()
            && cancel
        {
            self.file = old
        }
        self.file.ensure(enhanced)?;
        self.enhanced = enhanced;
        if advanced {
            self.advanced = Some(self.file.clone())
        }
        self.select(if advanced { 2 } else { 1 });
        self.popup = popup::Popup::default();
        self.dragging = false;
        self.pressed = None;
        Ok(if advanced || was_advanced {
            Action::None
        } else if enhanced {
            Action::ResizeClient(447, 285)
        } else {
            Action::ResizeClient(449, 322)
        })
    }

    fn flag(&self, ctl: Control) -> (usize, u8, bool) {
        let (start, mask, reverse) = match ctl {
            Keyboard => (367, 16, false),
            Base(m) => (99, m as u32, false),
            Std(m) => (self.file.standard().unwrap() + 4, m, false),
            Enh(m) | Inverse(m) => (
                self.file.enhanced().unwrap() + 16,
                m,
                matches!(ctl, Inverse(_)),
            ),
            VidFlag(m) | Trap(m) => (
                self.file.enhanced().unwrap() + 20,
                m as u32,
                matches!(ctl, Trap(_)),
            ),
            _ => unreachable!(),
        };
        let n = mask.trailing_zeros() / 8;
        (start + n as usize, (mask >> (8 * n)) as u8, reverse)
    }
    fn checked(&self, ctl: Control) -> bool {
        match ctl {
            Full(value) => self.file.bit(self.file.enhanced().unwrap() + 16, 8) == value,
            Graphics(value) => self.file.graphics() == value,
            Video(m) => {
                let addr = self.file.enhanced().unwrap() + 20;
                (if self.file.bit(addr, 16) {
                    16
                } else if self.file.bit(addr, 32) {
                    32
                } else {
                    64
                }) == m
            }
            _ => {
                let (addr, mask, flip) = self.flag(ctl);
                self.file.bit(addr, mask) ^ flip
            }
        }
    }
    fn activate(&mut self, ctl: Control) -> Result<Action, String> {
        match ctl {
            Advanced => return self.change_page(true, true, false),
            Control::Ok => return self.change_page(true, false, false),
            Cancel => return self.change_page(true, false, true),
            Full(value) => self
                .file
                .set_bit(self.file.enhanced().unwrap() + 16, 8, value),
            Graphics(value) => self.file.set_bit(99, 2, value),
            Video(m) => {
                let addr = self.file.enhanced().unwrap() + 20;
                self.file.set_bit(addr, 0x70, false);
                self.file.set_bit(addr, m, true);
            }
            Label | Group | Edit(_) | Hotkey => {}
            _ => {
                let (addr, mask, _) = self.flag(ctl);
                self.file.set_bit(addr, mask, !self.file.bit(addr, mask))
            }
        }
        Ok(Action::None)
    }

    fn status_text(&self) -> String {
        if !self.status.is_empty() {
            return self.status.clone();
        }
        let name = match self.widgets()[self.selected].0 {
            Edit(Field::Program) => "Program Filename",
            Edit(Field::Title) => "Window Title",
            Edit(Field::Parameters) => "Optional Parameters",
            Edit(Field::Directory) => "Start-up Directory",
            Edit(Field::Memory | Field::Desired) => "Memory Requirements",
            Edit(Field::EmsMin | Field::EmsMax) => "EMS Memory",
            Edit(Field::XmsMin | Field::XmsMax) => "XMS Memory",
            Edit(Field::Foreground | Field::Background) => "Priority",
            Video(_) => "Video Memory",
            Full(_) => "Display Usage",
            Enh(2 | 4) => "Execution",
            Base(16) => "Close Window on Exit",
            Base(0x40 | 0x80) | Std(0x4000 | 0x8000) | Keyboard => "Directly Modifies",
            Base(8) => "No Screen Exchange",
            Base(4) => "Prevent Program Switch",
            Std(0x20) => "No Save Screen",
            Enh(0x1000) => "Detect Idle Time",
            Enh(0x8000) => "EMS Memory Locked",
            Enh(0x10000) => "XMS Memory Locked",
            Inverse(0x2000) => "Uses High Memory Area",
            Enh(0x40000) => "Lock Application Memory",
            Trap(_) => "Monitor Ports",
            VidFlag(1) => "Emulate Text Mode",
            VidFlag(0x80) => "Retain Video Memory",
            Enh(0x20000) => "Allow Fast Paste",
            Enh(1) => "Allow Close When Active",
            Enh(0x20 | 0x40 | 0x80 | 0x100 | 0x200 | 0x400 | 0x800) | Std(1 | 2 | 4 | 8 | 16) => {
                "Reserve Shortcut Keys"
            }
            Cancel => {
                return "Choose Cancel to discard changes and close the Advanced window.".into();
            }
            Control::Ok => {
                return "Choose OK to accept changes and close the Advanced window.".into();
            }
            Graphics(_) => "Video Mode",
            Hotkey => "Application Shortcut Key",
            Advanced => {
                return "Choose the Advanced button for more PIF Editor options.".to_string();
            }
            _ => return "Press F1 for PIF Editor Help.".to_string(),
        };
        format!("Press F1 for Help on {name}.")
    }

    fn name_warning(&self) -> Option<format::NameWarning> {
        let name = self.file.field(Field::Program, self.enhanced);
        if self.path.is_some() && name == self.saved.field(Field::Program, self.enhanced) {
            return None;
        }
        format::name_warning(&name)
    }

    fn request_save(&mut self, save_as: bool) -> Result<Action, String> {
        self.flush()?;
        if let Some(warning) = self.name_warning() {
            self.popup.confirm = Some(false);
            self.popup.save_warning = Some((warning, save_as));
            self.dragging = false;
            return Ok(Action::None);
        }
        Ok(if save_as {
            Action::SaveAs
        } else {
            Action::Save
        })
    }

    fn receive(&mut self, e: Event) -> Result<Action, String> {
        if self.popup.confirm.is_some() {
            return self.confirm_event(e);
        }
        let e = if self.advanced.is_some() {
            match self.advanced_event(e)? {
                Some(e) => e,
                None => return Ok(Action::None),
            }
        } else {
            e
        };
        let widgets = self.widgets();
        let ctl = widgets[self.selected].0;
        match e {
            Event::Key(Key::F(1), _) => {
                let topic = match ctl {
                    Edit(Field::Program) => {
                        "Enter a DOS path ending in .EXE, .COM or .BAT. Use the program's short DOS name. Put arguments in Optional Parameters."
                    }
                    Edit(Field::Title) => {
                        "Enter a title of up to 30 DOS characters. A blank title lets the DOS runtime choose the window title."
                    }
                    Edit(Field::Directory) => {
                        "Enter the DOS working directory for the program. Use the path as it appears on the destination PC."
                    }
                    Edit(Field::Parameters) => {
                        "Enter up to 63 characters of command-line arguments. Standard mode and 386 enhanced mode store separate parameters."
                    }
                    Edit(Field::Memory | Field::Desired) => {
                        "Set conventional memory in kilobytes, from 0 to 640 or -1. KB Required must fit within KB Desired."
                    }
                    Edit(Field::XmsMin | Field::XmsMax | Field::EmsMin | Field::EmsMax) => {
                        "Enter the minimum and maximum memory in kilobytes, up to 16384. Only the limit accepts -1."
                    }
                    Edit(Field::Background | Field::Foreground) => {
                        "Enter a priority between 1 and 10000. The initial priorities are 100 for the foreground and 50 for the background."
                    }
                    Hotkey => {
                        "Press Ctrl or Alt with a letter, number or function key. Delete clears the shortcut. The shortcut is stored in the PIF only."
                    }
                    _ if self.advanced.is_some() => ADVANCED_HELP,
                    _ if self.enhanced => ENHANCED_HELP,
                    _ => STANDARD_HELP,
                };
                return Ok(message("PIF Editor Help", topic));
            }
            Event::Command("help") => {
                return Ok(message(
                    "PIF Editor",
                    "Enter a DOS program and its settings, then use File > Save As. Use Mode to switch between standard and 386 enhanced settings. The editor saves PIF files without running them.",
                ));
            }
            Event::Command("help286") => return Ok(message("Standard Options", STANDARD_HELP)),
            Event::Command("help386") => return Ok(message("386 Enhanced Options", ENHANCED_HELP)),
            Event::Command("helpadv") => return Ok(message("Advanced Options", ADVANCED_HELP)),
            Event::Command("usehelp") => {
                return Ok(message(
                    "PIF Editor Help",
                    "Select a field and press F1 to see help for that setting. Press Tab or Shift+Tab to move between controls. Use the arrow keys to change a radio button.",
                ));
            }
            Event::Command("about") => return Ok(Action::About),
            Event::Command("new") => return Ok(Action::New),
            Event::Command("close") => return Ok(Action::Close),
            Event::Command("open") => return Ok(Action::Open),
            Event::Command("save") => return self.request_save(false),
            Event::Command("as") => return self.request_save(true),
            Event::Command("286") if self.enhanced => {
                self.flush()?;
                self.popup.confirm = Some(true);
                self.dragging = false;
                return Ok(Action::None);
            }
            Event::Command("386") => return self.change_page(true, false, false),
            Event::Down(x, y, Mouse::Left, mods, n) => {
                if let Some(i) = widgets
                    .iter()
                    .position(|w| w.interactive() && w.rect().contains(x, y))
                {
                    if widgets[i].0 == Cancel {
                        // Cancel remains operable during a numeric edit error.
                        self.pressed = Some((i, true));
                        return Ok(Action::None);
                    }
                    if i != self.selected {
                        self.focus(i)?
                    }
                    if self.field().is_some() {
                        if n >= 2 {
                            self.anchor = 0;
                            self.cursor = self.buf.len()
                        } else {
                            self.mouse_cursor(x, mods.shift);
                            self.dragging = true
                        }
                    } else {
                        self.pressed = Some((i, true));
                    }
                }
            }
            Event::Move(x, y, _) if self.pressed.is_some() => {
                if let Some((i, inside)) = &mut self.pressed {
                    *inside = widgets.get(*i).is_some_and(|w| w.rect().contains(x, y))
                }
            }
            Event::Move(x, _, _) if self.dragging && self.field().is_some() => {
                self.mouse_cursor(x, true)
            }
            Event::Up(x, y, Mouse::Left, _) => {
                self.dragging = false;
                if let Some((i, _)) = self.pressed.take()
                    && let Some(w) = widgets.get(i)
                    && w.rect().contains(x, y)
                {
                    return self.activate(w.0);
                }
            }
            Event::Blur => {
                self.pressed = None;
                self.dragging = false
            }
            Event::Key(Key::Escape, _) if self.advanced.is_some() => return self.activate(Cancel),
            Event::Key(Key::Escape, _) => self.select(self.selected),
            Event::Key(Key::Tab, m) => {
                let n = widgets.len();
                let step = if m.shift { n - 1 } else { 1 };
                let mut i = (self.selected + step) % n;
                while !widgets[i].interactive()
                    || (widgets[i].radio() && !self.checked(widgets[i].0))
                {
                    i = (i + step) % n
                }
                self.focus(i)?;
            }
            Event::Key(k @ (Key::Left | Key::Up | Key::Right | Key::Down), _)
                if widgets[self.selected].radio() =>
            {
                // The RC's WS_GROUP radios have one Tab stop per group.
                let mut i = self.selected;
                let step = if matches!(k, Key::Left | Key::Up) {
                    widgets.len() - 1
                } else {
                    1
                };
                loop {
                    i = (i + step) % widgets.len();
                    if std::mem::discriminant(&widgets[i].0) == std::mem::discriminant(&ctl) {
                        break;
                    }
                }
                self.focus(i)?;
                return self.activate(widgets[i].0);
            }
            Event::Key(Key::Enter, _) if self.advanced.is_some() && ctl != Cancel => {
                return self.activate(Control::Ok);
            }
            Event::Key(Key::Enter, _) if self.field().is_some() => {
                return self.receive(Event::Key(Key::Tab, Mods::default()));
            }
            Event::Key(Key::Space | Key::Enter, _) if self.field().is_none() => {
                return self.activate(ctl);
            }
            Event::Key(key, m) if ctl == Hotkey => match key {
                Key::Backspace | Key::Delete => self.file.set_hotkey(0, 0),
                _ if m.alt || m.ctrl => {
                    let code = match key {
                        Key::Char(c) => scan_pairs()
                            .find_map(|(ch, scan)| (ch == c.to_ascii_uppercase()).then_some(scan)),
                        Key::F(i @ 1..=10) => Some(58 + u16::from(i)),
                        Key::F(i @ 11..=12) => Some(76 + u16::from(i)),
                        _ => None,
                    };
                    if let Some(scan) = code {
                        self.file.set_hotkey(
                            scan,
                            u16::from(m.alt) * 8 + u16::from(m.ctrl) * 4 + u16::from(m.shift) * 3,
                        );
                    }
                }
                _ => self.status = "Use Alt or Ctrl with a letter, number or function key.".into(),
            },
            Event::Key(Key::Char(ch), m) if m.alt => {
                if let Some(i) = widgets.iter().position(|w| {
                    w.1.split_once('&')
                        .and_then(|(_, s)| s.chars().next())
                        .is_some_and(|c| c.eq_ignore_ascii_case(&ch))
                }) && let Some(next) = widgets[i..].iter().position(|w| w.interactive())
                {
                    self.focus(i + next)?;
                    if widgets[i].interactive() {
                        return self.activate(widgets[i].0);
                    }
                }
            }
            Event::Key(Key::Char(ch), m) if m.shortcut() => match ch {
                'n' => return Ok(Action::New),
                'o' => return Ok(Action::Open),
                's' => return self.request_save(m.shift),
                'a' => {
                    self.anchor = 0;
                    self.cursor = self.buf.len()
                }
                'c' | 'x' if !self.range().is_empty() => {
                    let text = self.buf[self.range()].to_owned();
                    if ch == 'x' {
                        self.replace("")
                    }
                    return Ok(Action::Copy(text));
                }
                'v' if self.field().is_some() => return Ok(Action::Paste),
                _ => (),
            },
            Event::Text(s) | Event::Paste(s) => self.replace(&s),
            Event::Key(key, m) if self.field().is_some() => {
                let prev = self.buf[..self.cursor]
                    .char_indices()
                    .next_back()
                    .map_or(0, |(i, _)| i);
                let next = self.buf[self.cursor..]
                    .chars()
                    .next()
                    .map_or(self.cursor, |c| self.cursor + c.len_utf8());
                match key {
                    Key::Backspace | Key::Delete => {
                        if self.cursor == self.anchor {
                            self.anchor = if key == Key::Delete { next } else { prev }
                        }
                        self.replace("");
                    }
                    Key::Home | Key::End | Key::Left | Key::Right => {
                        self.cursor = match key {
                            Key::Home => 0,
                            Key::End => self.buf.len(),
                            Key::Left => {
                                if m.shift || self.range().is_empty() {
                                    prev
                                } else {
                                    self.range().start
                                }
                            }
                            _ => {
                                if m.shift || self.range().is_empty() {
                                    next
                                } else {
                                    self.range().end
                                }
                            }
                        };
                        if !m.shift {
                            self.anchor = self.cursor
                        }
                    }
                    _ => (),
                }
            }
            _ => (),
        }
        Ok(Action::None)
    }
}

impl App for Pif {
    fn inactive_title(&self) -> bool {
        self.advanced.is_some() || self.popup.confirm.is_some()
    }
    fn overlay(&self, c: &mut Canvas, r: Rect, now: u64) {
        self.draw_popup(c, r, now)
    }
    fn cursor(&self, x: i32, y: i32) -> Cursor {
        if self.popup.confirm.is_some() {
            return Cursor::Arrow;
        }
        let (x, y) = if self.advanced.is_some() {
            let cl = self.popup.advanced_frame().client();
            (x - cl.x, y - cl.y)
        } else {
            (x, y)
        };
        if self
            .widgets()
            .iter()
            .any(|w| matches!(w.0, Edit(_)) && w.rect().contains(x, y))
        {
            Cursor::Text
        } else {
            Cursor::Arrow
        }
    }
    fn title(&self) -> String {
        format!(
            "PIF Editor - {}",
            self.path
                .as_ref()
                .and_then(|p| p.file_name())
                .map(|p| p.to_string_lossy().to_uppercase())
                .unwrap_or_else(|| "(Untitled)".into())
        )
    }
    fn menus(&self) -> Vec<Menu> {
        vec![
            (
                "&File",
                vec![
                    Item::new("&New", "new"),
                    Item::new("&Open...", "open"),
                    Item::new("&Save", "save"),
                    Item::new("Save &As...", "as"),
                    Item::sep(),
                    Item::new("E&xit", "close"),
                ],
            ),
            (
                "&Mode",
                vec![
                    Item::new("&Standard", "286").checked(!self.enhanced),
                    Item::new("&386 Enhanced", "386").checked(self.enhanced),
                ],
            ),
            (
                "&Help",
                vec![
                    Item::new("&Contents", "help"),
                    Item::new("&Search for Help on...", "search").enabled(false),
                    Item::sep(),
                    Item::new("&Standard Options", "help286"),
                    Item::new("&386 Enhanced Options", "help386"),
                    Item::new("A&dvanced Options", "helpadv"),
                    Item::sep(),
                    Item::new("&How to Use Help", "usehelp"),
                    Item::sep(),
                    Item::new("&About PIF Editor...", "about"),
                ],
            ),
        ]
    }
    fn event(&mut self, e: Event, _w: i32, _h: i32) -> Action {
        self.receive(e).unwrap_or_else(|msg| {
            self.status = msg;
            Action::None
        })
    }
    fn dirty(&self) -> bool {
        self.file != self.saved || self.pending()
    }
    fn extensions(&self) -> Vec<&'static str> {
        vec!["pif"]
    }
    fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }
    fn filename(&self) -> String {
        self.path()
            .and_then(|p| p.file_name())
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Untitled.pif".into())
    }
    fn new_document(&mut self) {
        *self = Self {
            enhanced: self.enhanced,
            ..Self::default()
        }
    }
    fn load(&mut self, path: &Path) -> Result<(), String> {
        let raw = read_file(path, format::MAX - 1)?;
        let mut file = File::parse(raw.clone())?;
        let enhanced = self.enhanced;
        file.ensure(enhanced)?;
        *self = Self {
            saved: file.clone(),
            file,
            original: Some(raw),
            path: Some(path.to_path_buf()),
            enhanced,
            ..Self::default()
        };
        self.select(1);
        Ok(())
    }
    fn save(&mut self, path: &Path) -> Result<(), String> {
        self.flush()?;
        if self.name_warning().is_some()
            && self.accepted_name.take() != Some(self.file.field(Field::Program, self.enhanced))
        {
            return Err("Use File > Save to check the DOS program filename.".into());
        }
        // Untouched files retain their original extension chain even if we
        // allocated a missing 286 or 386 record for the editing controls.
        let b = match &self.original {
            Some(raw) if self.file == self.saved => raw.clone(),
            _ => self.file.encoded(true)?,
        };
        let mut saved = File::parse(b.clone())?;
        saved.ensure(self.enhanced)?;
        write_file(path, &b)?;
        self.original = Some(b);
        self.file = saved.clone();
        self.saved = saved;
        self.path = Some(path.to_path_buf());
        if self.advanced.is_some() {
            self.advanced = Some(self.file.clone())
        }
        self.select(self.selected);
        Ok(())
    }

    fn draw(&self, c: &mut Canvas, r: Rect, active: bool, now: u64) {
        self.draw_dialog(c, r, active, now, false)
    }
}
impl Pif {
    fn draw_dialog(&self, c: &mut Canvas, r: Rect, active: bool, now: u64, advanced: bool) {
        c.fill(r, WHITE);
        let behind = !advanced && self.advanced.is_some();
        let controls = if behind {
            dialogs::ENHANCED
        } else {
            self.widgets()
        };
        for (i, &widget) in controls.iter().enumerate() {
            let Widget(ctl, name, ..) = widget;
            let b = widget.rect().offset(r.x, r.y);
            let selected = !behind && i == self.selected;
            let focused = active && selected;
            match ctl {
                Label => c.label(b.x, b.y, name, FONT, BLACK),
                Group => {
                    c.frame(Rect::new(b.x, b.y + 6, b.w, b.h - 6), BLACK);
                    c.fill(Rect::new(b.x + 7, b.y, FONT.width(name) + 4, 13), WHITE);
                    c.label(b.x + 9, b.y + 3, name, FONT, BLACK)
                }
                Edit(_) | Hotkey => {
                    let text = match ctl {
                        Edit(_) if selected => self.buf.clone(),
                        Edit(f) => self.file.field(f, self.enhanced),
                        _ => hotkey_label(&self.file),
                    };
                    c.frame(b, BLACK);
                    c.push_clip(b.inset(1));
                    let x = b.x + 3 - if selected { self.horizontal(b.w) } else { 0 };
                    let y = b.y + (b.h - FONT.height()) / 2;
                    let (x, y) = if ctl == Hotkey {
                        (x + 2, y - 1)
                    } else {
                        (x, y)
                    };
                    c.text(x, y, &text, FONT, BLACK);
                    if focused && ctl != Hotkey {
                        let range = self.range();
                        if range.is_empty() {
                            if now % 1000 < 500 {
                                let cx = x - 1 + FONT.width(&text[..self.cursor]);
                                c.line(cx, y, cx, y + 13, BLACK)
                            }
                        } else {
                            let sx = x + FONT.width(&text[..range.start]);
                            let s = &text[range];
                            c.fill(Rect::new(sx, y, FONT.width(s), 14), NAVY);
                            c.text(sx, y, s, FONT, WHITE);
                            if now % 1000 < 500 {
                                let cx = x - 1 + FONT.width(&text[..self.cursor]);
                                c.line(cx, y, cx, y + 13, 0xffff00)
                            }
                        }
                    } else if focused {
                        c.dotted(b.inset(2), BLACK)
                    }
                    c.pop_clip()
                }
                Advanced | Control::Ok | Cancel => {
                    let name = if ctl == Cancel { "Cancel" } else { name };
                    c.button_with(
                        b,
                        name,
                        ButtonStyle {
                            focused,
                            pressed: !behind && self.pressed == Some((i, true)),
                            disabled: behind && ctl == Advanced,
                            default: ctl == Control::Ok,
                            ..Default::default()
                        },
                    );
                }
                _ => {
                    let y = b.y + (b.h - 13) / 2;
                    let checked = self.checked(ctl);
                    if matches!(ctl, Video(_) | Graphics(_) | Full(_)) {
                        radio(c, b.x, y, checked)
                    } else {
                        c.frame(Rect::new(b.x, y, 13, 13), BLACK);
                        if checked {
                            c.line(b.x + 1, y + 1, b.x + 11, y + 11, BLACK);
                            c.line(b.x + 1, y + 11, b.x + 11, y + 1, BLACK)
                        }
                    }
                    c.label(b.x + 18, y + 1, name, FONT, BLACK);
                    if focused {
                        c.dotted(
                            Rect::new(b.x + 16, y, FONT.width(&name.replace('&', "")) + 4, 15),
                            BLACK,
                        )
                    }
                }
            }
        }
        // PIF.C PaintStatusBar: sunken single-line field inside a gray strip.
        let y = r.bottom() - 25;
        c.fill(Rect::new(r.x, y, r.w, 25), GRAY);
        c.line(r.x, y, r.right() - 1, y, BLACK);
        let b = Rect::new(r.x + 8, y + 3, r.w - 16, 20);
        c.frame(b, DARK);
        c.line(b.x, b.bottom() - 1, b.right() - 1, b.bottom() - 1, WHITE);
        c.line(b.right() - 1, b.y, b.right() - 1, b.bottom() - 1, WHITE);
        c.push_clip(b.inset(1));
        if !behind {
            c.text(b.x + 3, b.y + 1, &self.status_text(), Font::Sans10, BLACK);
        }
        c.pop_clip();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn original_dialog_units_and_focus() {
        let mut p = Pif::default();
        assert_eq!(p.widgets()[1].rect(), Rect::new(154, 3, 266, 20));
        p.receive(Event::Text("edit.com".into())).unwrap();
        assert!(p.dirty());
        p.receive(Event::Key(Key::Tab, Mods::default())).unwrap();
        assert_eq!(p.file.field(Field::Program, true), "EDIT.COM");
        assert_eq!(p.field(), Some(Field::Title));
        p.receive(Event::Text("Café".into())).unwrap();
        p.receive(Event::Key(Key::Backspace, Mods::default()))
            .unwrap();
        assert_eq!(p.buf, "Caf");
        p.receive(Event::Command("286")).unwrap();
        assert!(p.inactive_title());
        p.receive(Event::Key(Key::Enter, Mods::default())).unwrap();
        assert_eq!(p.file.field(Field::Title, false), "Caf");
        assert!(!p.enhanced)
    }
    #[test]
    fn cancel_advanced_preserves_main_page() {
        let mut p = Pif::default();
        p.activate(Enh(2)).unwrap();
        p.activate(Advanced).unwrap();
        p.activate(Enh(0x20000)).unwrap();
        assert!(!p.checked(Enh(0x20000)));
        p.activate(Cancel).unwrap();
        assert!(p.checked(Enh(0x20000)));
        assert!(p.checked(Enh(2)))
    }
    #[test]
    fn invalid_dos_name_defaults_to_cancel() {
        let mut p = Pif::default();
        p.receive(Event::Text("INVALID.TXT".into())).unwrap();
        assert!(matches!(p.receive(Event::Command("as")), Ok(Action::None)));
        assert!(p.inactive_title());
        p.overlay(&mut Canvas::new(640, 480), Rect::new(16, 90, 447, 285), 0);
        let key = |k| Event::Key(k, Mods::default());
        assert!(matches!(p.receive(key(Key::Enter)), Ok(Action::None)));
        assert!(!p.inactive_title());
        p.receive(Event::Command("as")).unwrap();
        p.receive(key(Key::Tab)).unwrap();
        assert!(matches!(p.receive(key(Key::Enter)), Ok(Action::SaveAs)));
        assert_eq!(p.accepted_name.as_deref(), Some("INVALID.TXT"));
    }
    #[test]
    fn radio_navigation_and_button_capture() {
        let mut p = Pif::default();
        let key = |k| Event::Key(k, Mods::default());
        for _ in 0..4 {
            p.receive(key(Key::Tab)).unwrap();
        }
        assert_eq!(p.widgets()[p.selected].0, Video(16));
        p.receive(key(Key::Left)).unwrap();
        assert!(p.checked(Video(64)));
        p.receive(key(Key::Tab)).unwrap();
        assert_eq!(p.field(), Some(Field::Memory));
        p.receive(Event::Down(230, 239, Mouse::Left, Mods::default(), 1))
            .unwrap();
        p.receive(Event::Up(0, 0, Mouse::Left, Mods::default()))
            .unwrap();
        assert!(!p.inactive_title());
    }
    #[test]
    fn physical_save_open_and_noop_save() {
        let file =
            std::env::temp_dir().join(format!("plausible-os-{}-test.pif", std::process::id()));
        let mut p = Pif::default();
        p.receive(Event::Text("DEMO.COM".into())).unwrap();
        p.save(&file).unwrap();
        let original = read_file(&file, 1023).unwrap();
        p.new_document();
        p.load(&file).unwrap();
        assert_eq!(p.buf, "DEMO.COM");
        assert!(!p.dirty());
        p.save(&file).unwrap();
        assert_eq!(original, read_file(&file, 1023).unwrap());
        std::fs::remove_file(file).unwrap();
    }
}
