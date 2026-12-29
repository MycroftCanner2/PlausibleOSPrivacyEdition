//! WMMOVE.C TrackMove, WMFRAME.C DrawDragRect, WMALIGN.C CheckByteAlign.
//! The preview is an XOR over the fully painted desktop. We never warp the
//! system cursor during a keyboard move or make it leave the native window.
use super::*;

#[derive(Debug, Copy, Clone)]
pub(super) struct Track {
    pub id: Handle,
    hit: Hit,
    rect: Rect,
    origin: Option<(i32, i32)>,
    icon: bool,
    thick: bool,
    virtual_pointer: Option<(i32, i32)>,
}
impl Track {
    fn offset(&mut self, dx: i32, dy: i32, (mw, mh): (i32, i32), (w, h): (i32, i32)) {
        let r = self.rect;
        let mut next = r;
        if let Hit::Size(ax, ay) = self.hit {
            if ax < 0 {
                next.x = (r.x + dx).clamp(0, r.right() - mw);
                next.w = r.right() - next.x
            }
            if ax > 0 {
                next.w = (r.w + dx).clamp(mw, w + 8)
            }
            if ay < 0 {
                next.y = (r.y + dy).clamp(0, r.bottom() - mh);
                next.h = r.bottom() - next.y
            }
            if ay > 0 {
                next.h = (r.h + dy).clamp(mh, h + 8)
            }
        } else {
            // Keep at least the caption visible when the outline crosses
            // the display edge. Commit fits the normal rect to the desktop.
            next.x = (r.x + dx).clamp(1 - r.w, w - 1);
            next.y = (r.y + dy).clamp(0, h - 19);
        }
        self.rect = next;
    }
    pub fn draw(&self, c: &mut Canvas) {
        const GRAY_BRUSH: [Color; 64] = {
            let mut pattern = [BLACK; 64];
            let mut i = 0;
            while i < 64 {
                if (i ^ (i >> 3)) & 1 != 0 {
                    pattern[i] = WHITE;
                }
                i += 1;
            }
            pattern
        };
        let r = self.rect;
        let b = if self.thick { 3 } else { 1 };
        for edge in [
            Rect::new(r.x, r.y, r.w, b),
            Rect::new(r.x, r.bottom() - b, r.w, b),
            Rect::new(r.x, r.y + b, b, r.h - 2 * b),
            Rect::new(r.right() - b, r.y + b, b, r.h - 2 * b),
        ] {
            c.pattern_blt(edge, &GRAY_BRUSH, (0, 0), Rop3::PATINVERT);
        }
        if let Some((x, y)) = self.virtual_pointer {
            crate::pointer::draw_cursor(c, x, y, self.shape());
        }
    }
    pub fn cursor(self) -> Cursor {
        if self.virtual_pointer.is_some() {
            return Cursor::Hidden;
        }
        self.shape()
    }
    fn shape(self) -> Cursor {
        match self.hit {
            Hit::Size(0, 0) => Cursor::Move,
            Hit::Size(0, _) => Cursor::SizeNS,
            Hit::Size(_, 0) => Cursor::SizeWE,
            Hit::Size(a, b) if a == b => Cursor::SizeNWSE,
            Hit::Size(..) => Cursor::SizeNESW,
            _ => Cursor::Arrow,
        }
    }
}
impl Desktop {
    pub(super) fn track(&mut self, id: Handle, hit: Hit, origin: Option<(i32, i32)>) {
        let win = self.win(id);
        if win.maxed && win.icon.is_none() {
            return;
        }
        let frame = self.frame(id);
        let rect = win.icon.unwrap_or(frame.r);
        let virtual_pointer = if origin.is_none() {
            Some((
                rect.x + rect.w / 2,
                rect.y + if hit == Hit::Caption { 13 } else { rect.h / 2 },
            ))
        } else {
            None
        };
        let tracker = Track {
            id,
            hit,
            rect,
            origin,
            virtual_pointer,
            icon: win.icon.is_some(),
            thick: frame.thick && win.icon.is_none(),
        };
        self.capture = None;
        self.tracker = Some(tracker);
    }
    pub(super) fn track_input(&mut self, e: &Input) {
        let Some(mut t) = self.tracker.take() else {
            return;
        };
        let Some(win) = self.windows.get(t.id) else {
            return;
        };
        let (w, h) = self.bounds();
        let limits = win.min_size;
        let mut commit = false;
        match *e {
            Input::Key(Key::Escape, _) | Input::Blur => return,
            Input::Key(Key::Enter, _) => commit = true,
            Input::Down(_, _, Mouse::Left, _) if t.origin.is_none() => commit = true,
            Input::Up(_, _, Mouse::Left, _) => commit = true,
            Input::Key(k @ (Key::Left | Key::Right | Key::Up | Key::Down), m) => {
                let step = if m.ctrl {
                    1
                } else {
                    9.max(crate::control::grid_granularity())
                };
                let (mut dx, mut dy) = match k {
                    Key::Left => (-step, 0),
                    Key::Right => (step, 0),
                    Key::Up => (0, -step),
                    _ => (0, step),
                };
                if let Hit::Size(ref mut ax, ref mut ay) = t.hit {
                    if *ax == 0 && dx != 0 {
                        *ax = dx.signum();
                        dx = 0
                    }
                    if *ay == 0 && dy != 0 {
                        *ay = dy.signum();
                        dy = 0
                    }
                }
                t.offset(dx, dy, limits, (w, h));
                if let Some((x, y)) = t.virtual_pointer {
                    let r = t.rect;
                    let (u, v) = match t.hit {
                        Hit::Size(a, b) => (
                            if a < 0 {
                                r.x
                            } else if a > 0 {
                                r.right()
                            } else {
                                x
                            },
                            if b < 0 {
                                r.y
                            } else if b > 0 {
                                r.bottom()
                            } else {
                                y
                            },
                        ),
                        _ => (r.x + r.w / 2, r.y + 13),
                    };
                    // TrackMove leaves the cursor at the last in-bounds
                    // point while the frame moves off the desktop.
                    if (0..w).contains(&u) && (0..h).contains(&v) {
                        t.virtual_pointer = Some((u, v))
                    }
                }
            }
            Input::Move(x, y, _) => {
                t.virtual_pointer = None;
                let (start_x, start_y) = t.origin.unwrap_or((x, y));
                let grid = crate::control::grid_granularity().max(1);
                let snap = |v: i32| (v + v.signum() * (grid / 2)) / grid * grid;
                let (dx, dy) = (snap(x - start_x), snap(y - start_y));
                t.origin = Some((start_x + dx, start_y + dy));
                t.offset(dx, dy, limits, (w, h));
            }
            _ => {}
        }
        if !commit {
            self.tracker = Some(t);
            return;
        }
        let win = self.win_mut(t.id);
        if t.icon {
            t.rect.x = t.rect.x.clamp(0, w - t.rect.w);
            t.rect.y = t.rect.y.clamp(0, h - t.rect.h);
            win.icon = Some(t.rect);
            return;
        }
        if win.aligned() {
            let border = if t.thick { 4 } else { 1 };
            t.rect.x = ((t.rect.x + border + 4) & !7) - border;
        }
        win.normal = t.rect;
        win.clamp(w, h);
        win.app.save_placement(win.normal, win.maxed);
    }
}
