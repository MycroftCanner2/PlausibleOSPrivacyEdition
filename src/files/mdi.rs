//! CORE/USER/MDIWIN.C SetFrameTitle, AddSysMenu, DefFrameProc.
//! The native File Manager has one directory child per top-level window.
use super::*;
use crate::menu::{Popup, mnemonic};

impl Files {
    pub(super) fn frame(&self, r: Rect) -> chrome::Frame {
        chrome::Frame {
            child: true,
            menu: false,
            maxed: self.mdi_maximized(),
            ..chrome::Frame::standard(r)
        }
    }

    pub(super) fn draw_merged_controls(&self, c: &mut Canvas, r: Rect) {
        if self.mdi_maximized() {
            let frame = self.frame(Rect::new(r.x - 4, r.y - 23, r.w + 8, r.h + 27));
            for x in [r.x, r.right() - 19] {
                c.push_clip(Rect::new(x, r.y - 19, 19, 19));
                frame.draw(c, "", true, None);
                c.pop_clip();
            }
        }
        if let Some(popup) = &self.system {
            let mut popup = popup.clone();
            popup.r = popup.r.offset(r.x, r.y);
            popup.draw(c);
        }
    }

    pub(super) fn system_menu(&mut self, l: &Layout, key: bool) {
        let items = vec![
            Item::new("&Restore", "restore").enabled(self.state != State::Normal),
            Item::new("&Move", "move").enabled(self.state == State::Normal),
            Item::new("&Size", "size_frame").enabled(self.state == State::Normal),
            Item::new("Mi&nimize", "min").enabled(self.state != State::Minimized),
            Item::new("Ma&ximize", "max").enabled(self.state != State::Maximized),
            Item::sep(),
            Item::new("&Close\tCtrl+F4", "quit"),
        ];
        let anchor = if self.mdi_maximized() {
            Rect::new(0, -18, 19, 19)
        } else if self.state == State::Minimized {
            self.minimized_rect(l.desktop)
        } else {
            chrome::system(l.child)
        };
        self.system = Some(Popup::new(
            None,
            anchor,
            items,
            l.desktop.w,
            l.desktop.h,
            key,
        ));
    }

    pub(super) fn system_event(&mut self, l: &Layout, e: &Event) -> Action {
        let mut popup = self.system.take().unwrap();
        let command = match *e {
            Event::Down(x, y, Mouse::Left, _, count) => {
                if count >= 2 && chrome::system(l.child).contains(x, y) {
                    return Action::Close;
                }
                if !popup.r.contains(x, y) {
                    return Action::None;
                }
                popup.hover(x, y);
                popup.command()
            }
            Event::Move(x, y, _) => {
                popup.hover(x, y);
                None
            }
            Event::Key(Key::Escape, _) | Event::Blur => return Action::None,
            Event::Key(Key::Enter, _) => popup.command(),
            Event::Key(Key::Up, _) => {
                popup.navigate(-1);
                None
            }
            Event::Key(Key::Down, _) => {
                popup.navigate(1);
                None
            }
            Event::Key(Key::Char(ch), _) => popup
                .items
                .iter()
                .find(|i| i.enabled && mnemonic(i.label) == Some(ch))
                .map(|i| i.command),
            Event::Command(cmd) => Some(cmd),
            _ => None,
        };
        if let Some(command) = command {
            if matches!(command, "move" | "size_frame") {
                self.keyboard_frame = Some((l.child, command == "size_frame"));
                return Action::None;
            }
            return self.command(command);
        }
        self.system = Some(popup);
        Action::None
    }

    pub(super) fn key_frame(&mut self, l: &Layout, e: Event) {
        let (base, resize) = self.keyboard_frame.unwrap();
        match e {
            Event::Key(Key::Escape, _) => {
                self.normal = base;
                self.keyboard_frame = None;
            }
            Event::Key(Key::Enter, _) | Event::Blur | Event::Down(..) => self.keyboard_frame = None,
            Event::Key(key, m) => {
                let step = if m.ctrl { 1 } else { 8 };
                let (x, y) = match key {
                    Key::Left => (-step, 0),
                    Key::Right => (step, 0),
                    Key::Down => (0, step),
                    Key::Up => (0, -step),
                    _ => return,
                };
                let hit = if resize {
                    chrome::Hit::Size(1, 1)
                } else {
                    chrome::Hit::Caption
                };
                self.drag = Some(Drag::Frame {
                    origin: (0, 0),
                    frame: l.child,
                    hit,
                });
                self.drag_to(l, x, y);
                self.drag = None;
            }
            _ => {}
        }
    }

    pub(super) fn mouse_cursor(&self, x: i32, y: i32) -> Cursor {
        if let Some(dlg) = &self.operation {
            return dlg.cursor(x, y);
        }
        if let Some(dlg) = &self.select {
            return dlg.cursor(x, y);
        }
        if self.pending.is_some() {
            return Cursor::Wait;
        }
        if self.system.is_some() || self.state == State::Minimized {
            return Cursor::Arrow;
        }
        let l = Layout::new(self, self.client.get());
        if matches!(self.drag, Some(Drag::Split)) || l.divider.contains(x, y) {
            return Cursor::SizeWE;
        }
        let hit = if let Some(Drag::Frame { hit, .. }) = self.drag {
            hit
        } else if self.state == State::Normal {
            self.frame(l.child).hit(x, y)
        } else {
            return Cursor::Arrow;
        };
        match hit {
            chrome::Hit::Size(0, _) => Cursor::SizeNS,
            chrome::Hit::Size(_, 0) => Cursor::SizeWE,
            chrome::Hit::Size(a, b) if a == b => Cursor::SizeNWSE,
            chrome::Hit::Size(_, _) => Cursor::SizeNESW,
            chrome::Hit::Caption if self.drag.is_some() => Cursor::Move,
            _ => Cursor::Arrow,
        }
    }
}
