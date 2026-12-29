//! USER/MDIWIN.C SetFrameTitle, AddSysMenu, DefFrameProc and child commands.
use super::*;

fn invert_box(c: &mut Canvas, r: Rect) {
    for y in r.y..r.y + 18 {
        for x in r.x..r.x + 18 {
            if let Some(color) = c.get_pixel(x, y) {
                c.pixel(x, y, Rop3::DSTINVERT.apply(BLACK, BLACK, color));
            }
        }
    }
}

impl Manager {
    pub(super) fn paint_sysmenu(&self, c: &mut Canvas, r: Rect) {
        if let Some(menu) = &self.system_menu {
            if !self.mdi_maximized() {
                let window = self.window(self.active(), r.w, r.h).offset(r.x, r.y);
                invert_box(c, chrome::system(window));
            }
            let mut popup = menu.clone();
            popup.r = popup.r.offset(r.x, r.y);
            popup.draw(c);
        }
    }

    pub(super) fn paint_merged_controls(&self, c: &mut Canvas, r: Rect) {
        if self.mdi_maximized() {
            // WM_MDIMAXIMIZE merges the child's system menu and Restore
            // control into the frame's horizontal menu.
            let rc = Rect::new(r.x - 4, r.y - 23, r.w + 8, r.h + 27);
            for x in [r.x, r.right() - 19] {
                c.push_clip(Rect::new(x, r.y - 19, 19, 19));
                chrome::window(c, rc, "", true, true, true);
                c.pop_clip();
            }
            if self.system_menu.is_some() {
                invert_box(c, chrome::system(rc))
            }
        }
    }

    pub(super) fn show_system(&mut self, w: i32, h: i32, key: bool) {
        let id = self.active();
        let full = self.mdi_maximized();
        let minimized = self.groups[id].minimized;
        let items = vec![
            Item::new("&Restore", "mdi_restore").enabled(full || minimized),
            Item::new("&Move", "mdi_move").enabled(!full && !minimized),
            Item::new("&Size", "mdi_size").enabled(!full && !minimized),
            Item::new("Mi&nimize", "mdi_min").enabled(!minimized),
            Item::new("Ma&ximize", "mdi_max").enabled(!full),
            Item::sep(),
            Item::new("&Close\tCtrl+F4", "mdi_min"),
            Item::sep(),
            Item::new("Nex&t\tCtrl+F6", "mdi_next"),
        ];
        self.system_menu = Some(crate::menu::Popup::new(
            None,
            chrome::system(self.window(id, w, h)),
            items,
            w,
            h,
            key,
        ));
    }

    pub(super) fn system_event(&mut self, e: &Event, w: i32, h: i32) -> Action {
        let Some(mut menu) = self.system_menu.take() else {
            return Action::None;
        };
        let id = self.active();
        let cmd = match *e {
            Event::Down(x, y, Mouse::Left, _, n) => {
                if n >= 2 && chrome::system(self.window(id, w, h)).contains(x, y) {
                    self.minimize(id);
                    return Action::None;
                }
                if !menu.r.contains(x, y) {
                    return Action::None;
                }
                menu.hover(x, y);
                menu.command()
            }
            Event::Move(x, y, _) => {
                menu.hover(x, y);
                None
            }
            Event::Key(Key::Enter, _) => menu.command(),
            Event::Key(Key::Escape, _) | Event::Blur => return Action::None,
            Event::Key(Key::Up, _) => {
                menu.navigate(-1);
                None
            }
            Event::Key(Key::Down, _) => {
                menu.navigate(1);
                None
            }
            Event::Key(Key::Char(ch), _) => menu
                .items
                .iter()
                .find(|i| i.enabled && crate::menu::mnemonic(i.label) == Some(ch))
                .map(|i| i.command),
            Event::Command(cmd) => Some(cmd),
            _ => None,
        };
        if let Some(cmd) = cmd {
            return self.command(cmd, w, h);
        }
        self.system_menu = Some(menu);
        Action::None
    }

    pub(super) fn keyboard_frame_event(&mut self, e: &Event, w: i32, h: i32) {
        let Some((base, resize)) = self.keyboard_frame else {
            return;
        };
        let id = self.active();
        match *e {
            Event::Key(Key::Escape, _) => {
                self.groups[id].frame = Some(base);
                self.keyboard_frame = None
            }
            Event::Key(Key::Enter, _) | Event::Blur | Event::Down(..) => self.keyboard_frame = None,
            Event::Key(key, m) => {
                let step = if m.ctrl { 1 } else { 8 };
                let (dx, dy) = match key {
                    Key::Left => (-step, 0),
                    Key::Right => (step, 0),
                    Key::Down => (0, step),
                    Key::Up => (0, -step),
                    _ => return,
                };
                let mut r = self.window(id, w, h);
                if resize {
                    r.w += dx;
                    r.h += dy
                } else {
                    r = r.offset(dx, dy)
                }
                self.groups[id].frame = Some(fit(r, w, h));
            }
            _ => {}
        }
    }
}
