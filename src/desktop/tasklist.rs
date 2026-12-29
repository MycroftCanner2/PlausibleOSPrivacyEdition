//! WIN31/CORE/SHELL/TASKMAN/TASKMAN.C, TaskmanDlgProc and
//! ActivateSelectedWindow. The desktop supplies visible, unowned windows
//! front to back. Each row retains its USER handle, including minimized
//! windows and separate windows with identical captions. The desktop
//! revalidates the selected handle before activation or WM_CLOSE.
//!
//! The Win16 dialog was topmost and dismissed itself on losing activation.
//! Here it runs in the desktop's event loop. No host processes are queried.
use super::*;
use crate::control::system_color as sys;
use crate::notepad::scroll::{Bar, Part};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ResultAction {
    Pending,
    Cancel,
    Switch(Handle),
    End(Handle),
    Cascade,
    Tile,
    TileShift,
    Arrange,
}
use ResultAction::*;

// MESSAGES/USA/TASKMAN.RC, TASKMANDLG. 160 x 107 dialog units in 8-point
// Helv (7 x 13 at VGA resolution). The list has seven integral-height rows.
const PANEL: Rect = Rect::new(0, 0, 290, 203);
const LIST: Rect = Rect::new(9, 28, 272, 93);
const ROW: i32 = 13;
const ROWS: usize = 7;
const PAGE: usize = ROWS - 1;
const BUTTONS: [&str; 6] = [
    "&Switch To",
    "&End Task",
    "Cancel",
    "&Cascade",
    "&Tile",
    "&Arrange Icons",
];

#[derive(Clone, Copy)]
enum Tracking {
    Button(usize, bool),
    Caption(i32, i32),
    List,
    Scroll(Part, i32, Option<u64>),
}

pub(super) struct TaskList {
    tasks: Vec<(Handle, String)>,
    r: Rect,
    bounds: (i32, i32),
    selected: usize,
    top: usize,
    // None denotes focus in the list. The default action is then IDOK.
    button_focus: Option<usize>,
    tracking: Option<Tracking>,
    now: u64,
    last_click: Option<(i32, i32, u64)>,
    system: Option<Popup>,
    menu_focus: bool,
    preview: Option<Rect>,
}

impl TaskList {
    pub(super) fn new(mut tasks: Vec<(Handle, String)>, w: i32, h: i32) -> Self {
        // WM_INITDIALOG: GetWindowText into MAXTASKNAMELEN including NUL.
        tasks.retain_mut(|(_, title)| {
            if let Some((end, _)) = title.char_indices().nth(79) {
                title.truncate(end);
            }
            !title.is_empty()
        });
        let mut dlg = Self {
            tasks,
            r: PANEL,
            bounds: (w, h),
            selected: 0,
            top: 0,
            button_focus: None,
            tracking: None,
            now: 0,
            last_click: None,
            system: None,
            menu_focus: false,
            preview: None,
        };
        dlg.recenter(w, h);
        dlg
    }
    pub(super) fn recenter(&mut self, w: i32, h: i32) {
        self.bounds = (w, h);
        self.tracking = None;
        self.last_click = None;
        self.menu_focus = false;
        self.system = None;
        self.preview = None;
        self.move_to((w - PANEL.w) / 2, (h - PANEL.h) / 2);
    }
    /// WinMain passes a desktop double-click position to WM_INITDIALOG.
    /// TASKMAN uses half the dialog height for the *horizontal* offset.
    pub(super) fn place_at(&mut self, x: i32, y: i32) {
        if (x, y) == (0, 0) {
            self.recenter(self.bounds.0, self.bounds.1)
        } else {
            self.move_to(x - self.r.h / 2, y - 2 * crate::chrome::CAPTION);
        }
    }
    fn move_to(&mut self, x: i32, y: i32) {
        self.r.x = x.clamp(0, (self.bounds.0 - self.r.w).max(0));
        self.r.y = y.clamp(0, (self.bounds.1 - self.r.h).max(0));
    }
    fn preview_at(&mut self, x: i32, y: i32) {
        self.preview = Some(Rect::new(
            x.clamp(0, (self.bounds.0 - self.r.w).max(0)),
            y.clamp(0, (self.bounds.1 - self.r.h).max(0)),
            self.r.w,
            self.r.h,
        ));
    }
    fn list(&self) -> Rect {
        LIST.offset(self.r.x, self.r.y)
    }
    fn button(&self, i: usize) -> Rect {
        let (x, w) = [(7, 79), (96, 79), (185, 96)][i % 3];
        Rect::new(self.r.x + x, self.r.y + 138 + (i / 3) as i32 * 32, w, 23)
    }
    fn icon(&self) -> Rect {
        Rect::new(self.r.x + 6, self.r.y + 5, 18, 18)
    }
    fn scrollbar(&self) -> Bar {
        let list = self.list();
        Bar {
            rect: Rect::new(list.right() - 17, list.y, 17, list.h),
            vertical: true,
            position: self.top,
            max: self.tasks.len().saturating_sub(ROWS),
        }
    }
    pub(super) fn repeating(&self) -> bool {
        matches!(self.tracking, Some(Tracking::Scroll(_, _, Some(_))))
    }

    // CORE/USER/WINSB.C TrackBox and ContScroll. Hold a scrollbar button
    // for 200 ms, then repeat every 50 ms while the pointer stays over it.
    // A page press stops when the thumb has reached the pointer.
    fn scroll_once(&mut self, part: Part, along: i32, delay: u64) {
        let max = self.scrollbar().max;
        self.top = match part {
            Part::Previous => self.top.saturating_sub(1),
            Part::Next => (self.top + 1).min(max),
            Part::PageBack => self.top.saturating_sub(PAGE),
            Part::PageForward => (self.top + PAGE).min(max),
            Part::Thumb(_) => self.top,
        };
        let next = (!matches!(part, Part::Thumb(_)) && self.scrollbar().hit(along) == part)
            .then(|| self.now.saturating_add(delay));
        self.tracking = Some(Tracking::Scroll(part, along, next));
    }

    fn select(&mut self, i: usize) {
        self.selected = i.min(self.tasks.len().saturating_sub(1));
        self.top = self
            .top
            .clamp(self.selected.saturating_sub(PAGE), self.selected);
    }
    fn row_at(&self, y: i32) -> usize {
        let row = (y - self.list().y - 1).div_euclid(ROW);
        self.top.saturating_add_signed(row as isize)
    }
    fn invoke(&self, i: usize, m: Mods) -> ResultAction {
        let selected = self.tasks.get(self.selected).map(|&(id, _)| id);
        match i {
            0 => selected.map_or(Cancel, Switch),
            1 => selected.map_or(Cancel, End),
            3 => Cascade,
            4 if m.shift => TileShift,
            4 => Tile,
            5 => Arrange,
            _ => Cancel,
        }
    }
    fn open_menu(&mut self, keyboard: bool) {
        self.menu_focus = false;
        let mut anchor = self.icon();
        anchor.h += 1;
        self.system = Some(Popup::new(
            None,
            anchor,
            vec![
                Item::new("&Move", "move"),
                Item::new("&Close\tAlt+F4", "close"),
            ],
            self.bounds.0,
            self.bounds.1,
            keyboard,
        ));
    }
    fn menu_input(&mut self, e: &Input) -> ResultAction {
        let icon = self.icon();
        let popup = self.system.as_mut().unwrap();
        let command = match *e {
            Input::Key(Key::Escape | Key::F(10), _) => None,
            Input::Key(Key::Char(ch), _) => {
                popup.selected = popup
                    .items
                    .iter()
                    .position(|i| menu::mnemonic(i.label) == Some(ch.to_ascii_lowercase()));
                popup.command()
            }
            Input::Key(Key::Enter, _) => popup.command(),
            Input::Key(Key::Up | Key::Down, _) => {
                popup.navigate(if matches!(e, Input::Key(Key::Down, _)) {
                    1
                } else {
                    -1
                });
                return Pending;
            }
            Input::Down(x, y, Mouse::Left, _) if icon.contains(x, y) => {
                // A second click on the system icon closes the dialog.
                return if self.double_click(x, y) {
                    Cancel
                } else {
                    self.system = None;
                    Pending
                };
            }
            Input::Down(x, y, ..) if !popup.r.contains(x, y) => None,
            Input::Move(x, y, _) | Input::Down(x, y, ..) => {
                popup.hover(x, y);
                return Pending;
            }
            Input::Up(x, y, Mouse::Left, _) if popup.r.contains(x, y) => {
                popup.hover(x, y);
                popup.command()
            }
            _ => return Pending,
        };
        self.system = None;
        match command {
            Some("close") => Cancel,
            Some("move") => {
                self.preview = Some(self.r);
                Pending
            }
            _ => Pending,
        }
    }
    // DLGMGR2.C IsDialogMessage and LBOXCTL2.C LBoxCtlKeyInput. A focused
    // list takes bare letters for incremental selection. Alt uses mnemonics.
    fn key(&mut self, k: Key, m: Mods) -> ResultAction {
        self.last_click = None;
        if let Some(p) = self.preview {
            // WMMOVE.C MS_TrackMove uses half a caption button for a step.
            let step = if m.ctrl {
                1
            } else {
                9.max(crate::control::grid_granularity())
            };
            match k {
                Key::Left => self.preview_at(p.x - step, p.y),
                Key::Right => self.preview_at(p.x + step, p.y),
                Key::Up => self.preview_at(p.x, p.y - step),
                Key::Down => self.preview_at(p.x, p.y + step),
                Key::Escape | Key::Enter => {
                    if k == Key::Enter {
                        self.r = p
                    }
                    self.preview = None;
                    self.tracking = None;
                }
                _ => {}
            }
            return Pending;
        }
        if self.menu_focus {
            self.menu_focus = false;
            if matches!(k, Key::Down | Key::Enter | Key::Up | Key::Space) {
                self.open_menu(true);
            }
            return Pending;
        }
        match k {
            Key::F(10) => self.menu_focus = true,
            Key::Space if m.alt => self.open_menu(true),
            Key::Escape => return Cancel,
            Key::Enter => return self.invoke(self.button_focus.unwrap_or(0), m),
            Key::Space if self.button_focus.is_some() => {
                return self.invoke(self.button_focus.unwrap(), m);
            }
            Key::Tab | Key::Up | Key::Down | Key::Left | Key::Right
                if k == Key::Tab || self.button_focus.is_some() =>
            {
                let back = if k == Key::Tab {
                    m.shift
                } else {
                    matches!(k, Key::Up | Key::Left)
                };
                let n = BUTTONS.len() + 1;
                let i = self.button_focus.map_or(0, |i| i + 1);
                self.button_focus = ((i + if back { n - 1 } else { 1 }) % n).checked_sub(1);
            }
            Key::Char(ch) if m.alt || self.button_focus.is_some() => {
                if let Some(i) = BUTTONS
                    .iter()
                    .position(|s| menu::mnemonic(s) == Some(ch.to_ascii_lowercase()))
                {
                    return self.invoke(i, m);
                }
            }
            Key::Char(ch) => {
                // LBoxCtlCharInput searches from the next row and wraps.
                for i in 1..=self.tasks.len() {
                    let idx = (self.selected + i) % self.tasks.len();
                    if self.tasks[idx]
                        .1
                        .starts_with(|c: char| c.eq_ignore_ascii_case(&ch))
                    {
                        self.select(idx);
                        break;
                    }
                }
            }
            Key::Home => self.select(0),
            Key::End => self.select(self.tasks.len()),
            Key::Up | Key::Left => self.select(self.selected.saturating_sub(1)),
            Key::Down | Key::Right => self.select(self.selected + 1),
            Key::PageDown => self.select(self.selected + PAGE),
            Key::PageUp => self.select(self.selected.saturating_sub(PAGE)),
            _ => {}
        }
        Pending
    }
    fn double_click(&mut self, x: i32, y: i32) -> bool {
        let prev = self.last_click.replace((x, y, self.now));
        prev.is_some_and(|(px, py, t)| {
            x.abs_diff(px) < 4
                && y.abs_diff(py) < 4
                && self.now.saturating_sub(t) <= crate::control::double_click_ms()
        })
    }
    fn down(&mut self, x: i32, y: i32, m: Mods) -> ResultAction {
        self.menu_focus = false;
        self.tracking = None;
        let double = self.double_click(x, y);
        let bar = self.scrollbar();
        if self.icon().contains(x, y) {
            if double {
                return Cancel;
            }
            self.open_menu(false);
        } else if Rect::new(self.r.x + 25, self.r.y + 5, self.r.w - 31, 18).contains(x, y) {
            self.preview = Some(self.r);
            self.tracking = Some(Tracking::Caption(x - self.r.x, y - self.r.y));
        } else if bar.max != 0 && bar.rect.contains(x, y) {
            let along = y - bar.rect.y;
            self.scroll_once(bar.hit(along), along, 200);
        } else if self.list().inset(1).contains(x, y) {
            self.button_focus = None;
            let row = self.row_at(y);
            if row < self.tasks.len() {
                self.select(row);
                if double {
                    return self.invoke(0, m);
                }
                self.tracking = Some(Tracking::List)
            }
        } else if let Some(i) = (0..BUTTONS.len()).find(|&i| self.button(i).contains(x, y)) {
            self.button_focus = Some(i);
            self.tracking = Some(Tracking::Button(i, true));
        }
        Pending
    }
    pub(super) fn input(&mut self, e: &Input) -> ResultAction {
        match *e {
            Input::Tick(ms) => {
                self.now = ms;
                if let Some(Tracking::Scroll(part, along, Some(next))) = self.tracking
                    && ms >= next
                {
                    self.scroll_once(part, along, 50);
                }
                return Pending;
            }
            Input::Resize(w, h) => {
                self.recenter(w, h);
                return Pending;
            }
            Input::Blur | Input::Quit => return Cancel,
            Input::Key(Key::F(4), m) if m.alt => return Cancel,
            Input::Key(Key::Char('w'), m) if m.cmd => return Cancel,
            _ if self.system.is_some() => return self.menu_input(e),
            Input::Key(k, m) => return self.key(k, m),
            Input::Down(..) if self.preview.is_some() => {
                self.r = self.preview.take().unwrap();
                self.tracking = None;
            }
            Input::Down(x, y, ..) if !self.r.contains(x, y) => return Cancel,
            Input::Down(x, y, Mouse::Left, m) => return self.down(x, y, m),
            Input::Up(x, y, Mouse::Left, m) => {
                if let Some(p) = self.preview.take() {
                    self.r = p
                }
                if let Some(Tracking::Button(i, _)) = self.tracking.take()
                    && self.button(i).contains(x, y)
                {
                    return self.invoke(i, m);
                }
            }
            Input::Move(x, y, _) if self.preview.is_some() => {
                let (dx, dy) = if let Some(Tracking::Caption(dx, dy)) = self.tracking {
                    (dx, dy)
                } else {
                    (self.r.w / 2, 14)
                };
                self.tracking = Some(Tracking::Caption(dx, dy));
                self.preview_at(x - dx, y - dy);
            }
            Input::Move(x, y, _) => match self.tracking {
                Some(Tracking::Button(i, _)) => {
                    self.tracking = Some(Tracking::Button(i, self.button(i).contains(x, y)))
                }
                Some(Tracking::List) => self.select(self.row_at(y)),
                Some(Tracking::Scroll(Part::Thumb(grab), ..)) => {
                    let bar = self.scrollbar();
                    self.top = bar.drag(y - bar.rect.y, grab);
                }
                Some(Tracking::Scroll(part, _, next)) => {
                    let bar = self.scrollbar();
                    let along = y - bar.rect.y;
                    if !bar.rect.contains(x, y) || bar.hit(along) != part {
                        self.tracking = Some(Tracking::Scroll(part, along, None));
                    } else if next.is_none() {
                        self.scroll_once(part, along, 200);
                    } else {
                        self.tracking = Some(Tracking::Scroll(part, along, next));
                    }
                }
                _ => {}
            },
            Input::Scroll(x, y, _, dy, _) if self.list().contains(x, y) => {
                self.top = self
                    .top
                    .saturating_add_signed(-(dy as isize))
                    .min(self.scrollbar().max);
            }
            _ => {}
        }
        Pending
    }
    pub(super) fn keyboard_move(&self) -> bool {
        self.preview.is_some() && !matches!(self.tracking, Some(Tracking::Caption(..)))
    }
    pub(super) fn draw(&self, c: &mut Canvas) {
        crate::notepad::dialogs::frame(c, self.r, "Task List", true);
        let list = self.list();
        c.frame(list, BLACK);
        let mut body = list.inset(1);
        let bar = self.scrollbar();
        if bar.max != 0 {
            body.w -= 16;
            let pressed = if let Some(Tracking::Scroll(p, _, Some(_))) = self.tracking {
                Some(p)
            } else {
                None
            };
            bar.draw(c, pressed);
        }
        c.push_clip(body);
        c.fill(body, sys(5));
        for (i, (_, caption)) in self.tasks.iter().enumerate().skip(self.top).take(ROWS) {
            let row = Rect::new(body.x, body.y + (i - self.top) as i32 * ROW, body.w, ROW);
            if self.selected == i {
                c.fill(row, sys(13))
            }
            c.text(
                row.x + 2,
                row.y,
                caption,
                Font::NormalBold,
                sys(if self.selected == i { 14 } else { 8 }),
            );
            if i == self.selected && self.button_focus.is_none() {
                c.focus_rect_from(row, body.x, body.y);
            }
        }
        c.pop_clip();
        c.fill(
            Rect::new(self.r.x + 5, self.r.y + 165, self.r.w - 10, 2),
            BLACK,
        );
        for (i, label) in BUTTONS.iter().enumerate() {
            c.button_with(
                self.button(i),
                label,
                ButtonStyle {
                    default: self.button_focus.unwrap_or(0) == i,
                    focused: self.button_focus == Some(i),
                    pressed: matches!(self.tracking,Some(Tracking::Button(idx,true)) if idx==i),
                    ..Default::default()
                },
            );
        }
        if self.menu_focus || self.system.is_some() {
            c.invert(self.icon());
        }
        if let Some(m) = &self.system {
            m.draw(c)
        }
        if let Some(p) = self.preview {
            // WMFRAME.C DrawDragRect anchors the one-pixel XOR brush to the
            // original window. The client remains stationary until commit.
            c.focus_rect_from(p, self.r.x, self.r.y);
            // DrawFocusRect paints each corner twice. DrawFrame includes
            // each corner exactly once, so restore the odd checker cells.
            for y in [p.y, p.bottom() - 1] {
                for x in [p.x, p.right() - 1] {
                    if (x ^ y ^ self.r.x ^ self.r.y) & 1 != 0 {
                        c.invert(Rect::new(x, y, 1, 1));
                    }
                }
            }
            if self.keyboard_move() {
                // WMMOVE.C MS_TrackMove centers the cursor in the caption.
                crate::pointer::draw_cursor(c, p.x + p.w / 2, p.y + 13, Cursor::Arrow);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dialog(names: &[&str]) -> TaskList {
        let mut ids = HandleTable::default();
        let tasks = names
            .iter()
            .map(|s| (ids.insert(()), s.to_string()))
            .collect();
        TaskList::new(tasks, 640, 480)
    }
    fn key(t: &mut TaskList, k: Key) -> ResultAction {
        t.input(&Input::Key(k, Mods::default()))
    }
    fn click(t: &mut TaskList, x: i32, y: i32) -> ResultAction {
        let m = Mods::default();
        let down = t.input(&Input::Down(x, y, Mouse::Left, m));
        if down != Pending {
            return down;
        }
        t.input(&Input::Up(x, y, Mouse::Left, m))
    }
    // RGB bytes of the *entire* 290 x 203 window on the original 640 x 480
    // VGA desktop, from the source-built TASKMAN.EXE with NOMOUSE.DRV.
    fn hash(t: &TaskList) -> u64 {
        let mut c = Canvas::new(640, 480);
        t.draw(&mut c);
        (138..341)
            .flat_map(|y| &c.pixels[y * 640 + 175..y * 640 + 465])
            .flat_map(|p| p.to_be_bytes().into_iter().skip(1))
            .fold(0xcbf2_9ce4_8422_2325, |h, b| {
                (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
            })
    }

    #[test]
    fn original_vga_focus_and_dialog_menu() {
        let single = dialog(&["Program Manager"]);
        assert_eq!(hash(&single), 0xf3a60fb64508b380);
        let mut t = dialog(&["Notepad - (Untitled)", "Program Manager"]);
        assert_eq!(hash(&t), 0x83753579d6e25ad8);
        for (input, expected) in [
            (Key::Down, 0x9b2e3a75085ae755),
            (Key::Tab, 0x9f1d1881290031b0),
            (Key::Tab, 0x351aeeb87b903c5d),
        ] {
            assert_eq!(key(&mut t, input), Pending);
            assert_eq!(hash(&t), expected);
        }
        key(&mut t, Key::F(10));
        key(&mut t, Key::Down);
        assert_eq!(hash(&t), 0xdc8d671c375aecfe);
        assert_eq!(key(&mut t, Key::Escape), Pending);
        assert_eq!(key(&mut t, Key::Enter), End(t.tasks[1].0));
    }

    #[test]
    fn original_vga_scroll_positions() {
        let mut names = ["Notepad - (Untitled)"; 10];
        names[9] = "Program Manager";
        let mut t = dialog(&names);
        assert_eq!(hash(&t), 0x5e99d3b7b30ddc66);
        key(&mut t, Key::End);
        assert_eq!(hash(&t), 0xc7fb1fef0b201b70);

        names[1..6].copy_from_slice(&[
            "Cardfile - (Untitled)",
            "File Manager",
            "Write - (Untitled)",
            "Paintbrush - (Untitled)",
            "Clock",
        ]);
        names[7] = "Calendar - (Untitled)";
        names[8] = "Calculator";
        let mut t = dialog(&names);
        assert_eq!(hash(&t), 0x768fa76d373adeb5);
        key(&mut t, Key::PageDown);
        for expected in [0x5337111c8e50d703, 0x3864813244ec9fbb, 0x7fb180bce50358a1] {
            key(&mut t, Key::Down);
            assert_eq!(hash(&t), expected);
        }
    }

    #[test]
    fn duplicate_titles_keep_distinct_handles() {
        let mut t = dialog(&["", "Notepad", "Notepad", "Program Manager", &"ë".repeat(85)]);
        assert_eq!(t.tasks.len(), 4);
        assert_eq!(t.tasks[3].1.chars().count(), 79);
        assert_eq!(key(&mut t, Key::Enter), Switch(t.tasks[0].0));
        assert_eq!(key(&mut t, Key::Char('n')), Pending);
        assert_eq!(key(&mut t, Key::Enter), Switch(t.tasks[1].0));
        key(&mut t, Key::Char('N'));
        assert_eq!(key(&mut t, Key::Enter), Switch(t.tasks[0].0));
        let m = Mods {
            alt: true,
            ..Mods::default()
        };
        for (ch, out) in [
            ('s', Switch(t.tasks[0].0)),
            ('e', End(t.tasks[0].0)),
            ('c', Cascade),
            ('t', Tile),
            ('a', Arrange),
        ] {
            assert_eq!(t.input(&Input::Key(Key::Char(ch), m)), out)
        }
        assert_eq!(
            t.input(&Input::Key(Key::Char('t'), Mods { shift: true, ..m })),
            TileShift
        );
        assert_eq!(key(&mut dialog(&[]), Key::Enter), Cancel);
    }

    #[test]
    fn mouse_buttons_double_click_and_focus_loss() {
        let mut t = dialog(&["Clock", "Program Manager"]);
        let second = t.tasks[1].0;
        assert_eq!(click(&mut t, 240, 187), Pending);
        t.input(&Input::Tick(crate::control::double_click_ms() + 1));
        assert_eq!(click(&mut t, 240, 187), Pending);
        assert_eq!(click(&mut t, 241, 187), Switch(second));
        for (x, y, expected) in [
            (220, 287, Switch(second)),
            (310, 287, End(second)),
            (400, 287, Cancel),
            (220, 319, Cascade),
            (310, 319, Tile),
            (400, 319, Arrange),
        ] {
            assert_eq!(click(&mut t, x, y), expected)
        }
        // A press released outside its own button cannot end the task.
        let m = Mods::default();
        t.input(&Input::Down(310, 287, Mouse::Left, m));
        t.input(&Input::Move(400, 287, m));
        assert_eq!(t.input(&Input::Up(400, 287, Mouse::Left, m)), Pending);
        assert_eq!(t.input(&Input::Blur), Cancel);
        assert_eq!(click(&mut t, 16, 16), Cancel);
    }

    #[test]
    fn list_keyboard_wheel_arrows_and_thumb() {
        let mut t = dialog(&["Write"; 18]);
        key(&mut t, Key::PageDown);
        assert_eq!((t.selected, t.top), (6, 0));
        key(&mut t, Key::Down);
        assert_eq!((t.selected, t.top), (7, 1));
        key(&mut t, Key::End);
        assert_eq!((t.selected, t.top), (17, 11));
        key(&mut t, Key::Home);
        let m = Mods::default();
        t.input(&Input::Scroll(200, 222, 0, -3, m));
        assert_eq!(t.top, 3);
        click(&mut t, 448, 251);
        assert_eq!(t.top, 4);
        click(&mut t, 191, 170);
        assert_eq!(key(&mut t, Key::Enter), Switch(t.tasks[4].0));
        key(&mut t, Key::Home);
        t.input(&Input::Down(448, 188, Mouse::Left, m));
        t.input(&Input::Move(448, 300, m));
        t.input(&Input::Up(448, 300, Mouse::Left, m));
        assert_eq!(t.top, 11);
    }

    #[test]
    fn scroll_auto_repeat_stops_on_exit_and_release() {
        let mut t = dialog(&["Write"; 18]);
        let m = Mods::default();
        t.input(&Input::Down(448, 251, Mouse::Left, m));
        assert!(t.repeating());
        for (ms, top) in [(199, 1), (200, 2), (249, 2), (250, 3)] {
            t.input(&Input::Tick(ms));
            assert_eq!(t.top, top);
        }
        t.input(&Input::Move(420, 251, m));
        assert!(!t.repeating());
        t.input(&Input::Tick(600));
        assert_eq!(t.top, 3);
        t.input(&Input::Move(448, 251, m));
        assert_eq!(t.top, 4);
        t.input(&Input::Up(448, 251, Mouse::Left, m));
        t.input(&Input::Tick(900));
        assert_eq!(t.top, 4);
    }

    #[test]
    fn end_task_activates_then_requests_close_without_losing_edits() {
        let mut d = Desktop::new(640, 480);
        d.launch(Kind::Notepad);
        let edited = d.active().unwrap();
        d.event(Input::Text("Unsaved text".into()));
        d.launch(Kind::Notepad);
        let other = d.active().unwrap();
        assert_ne!(edited, other);
        d.event(Input::Key(
            Key::Escape,
            Mods {
                ctrl: true,
                ..Mods::default()
            },
        ));
        d.event(Input::Key(Key::Down, Mods::default()));
        d.event(Input::Key(
            Key::Char('e'),
            Mods {
                alt: true,
                ..Mods::default()
            },
        ));
        assert_eq!(d.active(), Some(edited));
        assert!(d.task_list.is_none() && d.dialog.is_some());
        d.event(Input::Key(Key::Escape, Mods::default()));
        assert!(d.dialog.is_none() && d.win(edited).app.dirty());
        assert!(!d.win(other).app.dirty());
    }

    #[test]
    fn stale_row_cannot_close_a_reused_window_slot() {
        // TASKMAN.C checks IsWindow again after the user selects a row.
        let mut d = Desktop::new(640, 480);
        d.launch(Kind::Notepad);
        let first = d.active().unwrap();
        d.show_tasks(None);
        d.close(first);
        let replacement = d.launch_window(Kind::Notepad, None);
        d.event(Input::Key(
            Key::Char('e'),
            Mods {
                alt: true,
                ..Mods::default()
            },
        ));
        assert!(d.task_list.is_none());
        assert_eq!(d.active(), Some(replacement));
    }

    #[test]
    fn original_move_outline_and_commit() {
        let mut t = dialog(&["Notepad - (Untitled)", "Program Manager"]);
        let mut c = Canvas::new(640, 480);
        c.clear(WHITE);
        for k in [Key::F(10), Key::Down, Key::Char('m'), Key::Right, Key::Down] {
            assert_eq!(key(&mut t, k), Pending);
        }
        t.draw(&mut c);
        // WMFRAME.C outline pixels after Right and Down. The original
        // positions the pointer inside the frame, outside these edges.
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        for y in 147..350 {
            for x in 184..474 {
                if y == 147 || y == 349 || x == 184 || x == 473 {
                    for b in c.pixels[y * 640 + x].to_be_bytes().into_iter().skip(1) {
                        h = (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3);
                    }
                }
            }
        }
        assert_eq!(h, 0x02121831dd0dddca);
        assert_eq!(key(&mut t, Key::Enter), Pending);
        assert_eq!(t.r, PANEL.offset(184, 147));
        assert!(t.preview.is_none());
    }

    #[test]
    fn position_drag_and_system_move() {
        let mut t = dialog(&["Program Manager"]);
        t.place_at(190, 170);
        assert_eq!((t.r.x, t.r.y), (89, 132));
        t.place_at(639, 479);
        assert_eq!((t.r.right(), t.r.bottom()), (640, 480));
        t.place_at(0, 0);
        assert_eq!((t.r.x, t.r.y), (175, 138));
        let m = Mods::default();
        t.input(&Input::Down(250, 153, Mouse::Left, m));
        t.input(&Input::Move(70, 10, m));
        t.input(&Input::Up(70, 10, Mouse::Left, m));
        assert_eq!((t.r.x, t.r.y), (0, 0));
        t.input(&Input::Key(Key::Space, Mods { alt: true, ..m }));
        key(&mut t, Key::Char('m'));
        key(&mut t, Key::Right);
        assert!(t.preview.unwrap().x > 0);
        assert_eq!(key(&mut t, Key::Escape), Pending);
        assert_eq!(t.r.x, 0);
        t.recenter(800, 600);
        assert_eq!((t.r.x, t.r.y), (255, 198));
        assert_eq!(click(&mut t, 266, 207), Pending);
        assert_eq!(click(&mut t, 266, 207), Cancel);
    }
}
