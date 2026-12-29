//! PARENTWP.C WM_KEYDOWN/WM_KEYUP and Move{Tool,Size,Color,Paint}Curs.
//! Win16 used SetCursorPos. A keyboard pointer in client coordinates lets
//! Paintbrush own the same interactions without moving the Mac pointer.
use super::*;
use layout::{Layout, SIZE_Y};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Pane {
    #[default]
    Paper,
    Tools,
    Size,
    Color,
}

impl Pane {
    fn next(self, back: bool) -> Self {
        use Pane::*;
        match (self, back) {
            (Paper, false) | (Size, true) => Tools,
            (Tools, false) | (Color, true) => Size,
            (Size, false) | (Paper, true) => Color,
            _ => Paper,
        }
    }
    fn area(self, l: &Layout) -> Rect {
        match self {
            Self::Paper => l.paper,
            Self::Tools => l.tools,
            Self::Size => l.sizes,
            Self::Color => l.colors,
        }
    }
    fn at(l: &Layout, (x, y): Pt) -> Self {
        [Self::Tools, Self::Size, Self::Color]
            .into_iter()
            .find(|p| p.area(l).contains(x, y))
            .unwrap_or(Self::Paper)
    }
}

#[derive(Default)]
pub(super) struct Pointer {
    pub(super) location: Option<Pt>,
    pub(super) virtual_cursor: bool,
    pub(super) tool_cursor: bool,
    thing: usize,
    held: Option<Key>,
    cancelled: Option<Key>,
    mouse_down: bool,
}

impl Paint {
    pub(super) fn pointer_key(&mut self, key: Key, m: Mods, w: i32, h: i32) -> Action {
        let l = calc_wnds(self, w, h);
        let (x, y) = self
            .pointer
            .location
            .unwrap_or((l.paper.x + l.paper.w / 2, l.paper.y + l.paper.h / 2));
        let mut pane = Pane::at(&l, (x, y));
        let mut n = self.pointer.thing;
        if matches!(key, Key::Insert | Key::Delete) {
            // PARENTWP.C filters the previous-state bit (lParam bit 30)
            // before posting WM_LBUTTONDOWN or WM_RBUTTONDOWN.
            if self.pointer.mouse_down
                || self.pointer.held.is_some()
                || self.pointer.cancelled == Some(key)
            {
                return Action::None;
            }
            let old = self.tool;
            let action = self.event_inner(Event::Down(x, y, key_button(key), m, 1), w, h);
            self.pointer.held = Some(key);
            self.pointer.virtual_cursor = true;
            self.pointer.tool_cursor = old != self.tool && pane == Pane::Tools;
            return action;
        }
        if key == Key::Tab {
            // Tab posts a final button-up to the old child before focus
            // passes to the next visible window.
            if let Some(key) = self.pointer.held {
                self.release_button(key, m, w, h);
                self.pointer.cancelled = Some(key);
            }
            if !matches!(self.gesture, Gesture::Idle) {
                self.finish();
            }
            loop {
                pane = pane.next(m.shift);
                if pane == Pane::Paper || !pane.area(&l).is_empty() {
                    break;
                }
            }
            n = match pane {
                Pane::Tools => self.tool as usize,
                Pane::Size => self.size,
                Pane::Color => self.palette.iter().position(|&v| v == self.fg).unwrap_or(1),
                Pane::Paper => 0,
            };
        } else if !self.pointer.virtual_cursor {
            n = match pane {
                Pane::Tools => l.tool(x, y) as usize,
                Pane::Size => l.size(y),
                Pane::Color => l.swatch(x, y).unwrap_or(1),
                Pane::Paper => 0,
            };
        }
        let (dx, dy) = match key {
            Key::Left => (-1, 0),
            Key::Right => (1, 0),
            Key::Up => (0, -1),
            Key::Down => (0, 1),
            _ => (0, 0),
        };
        let r = pane.area(&l);
        let (u, v) = match pane {
            Pane::Paper => (
                (x + dx).clamp(r.x, r.right().max(r.x + 1) - 1),
                (y + dy).clamp(r.y, r.bottom().max(r.y + 1) - 1),
            ),
            Pane::Tools => {
                n = step(n, dx + dy * 2, TOOLS.len());
                let i = n as i32;
                (
                    r.x + 1 + r.w * ((i % 2) * 2 + 1) / 4,
                    r.y + 1 + r.h * ((i / 2) * 2 + 1) / TOOLS.len() as i32,
                )
            }
            Pane::Size => {
                n = step(n, dy, SIZES.len());
                (
                    r.x + 1 + r.w / 2,
                    r.y + 1 + (SIZE_Y[n] + SIZES[n] / 2) * r.h / 86,
                )
            }
            Pane::Color => {
                n = step(n, dx * 2 + dy, self.palette.len());
                let i = n as i32;
                (
                    r.x + 1 + ((i & !1) + 5) * (r.w / 16) / 2,
                    r.y + 1 + ((i % 2) * 2 + 1) * r.h / 4,
                )
            }
        };
        self.event_inner(Event::Move(u, v, m), w, h);
        self.pointer.virtual_cursor = true;
        self.pointer.thing = n;
        Action::None
    }
    pub(super) fn update_hover(&mut self, w: i32, h: i32) {
        let l = calc_wnds(self, w, h);
        self.hover = self.pointer.location.and_then(|(x, y)| {
            l.paper
                .contains(x, y)
                .then(|| l.point(x, y, &self.doc.page))
        });
    }
}

fn step(n: usize, change: i32, count: usize) -> usize {
    n.checked_add_signed(change as isize)
        .filter(|&i| i < count)
        .unwrap_or(n)
}

impl Paint {
    pub(super) fn draw_pointer(&self, c: &mut Canvas, x: i32, y: i32) {
        // TOOLWP.C PbSetCursor selects the new drawing cursor until the
        // next WM_MOUSEMOVE or WM_INITMENU. XORCSR.C DrawpbCsr draws a
        // 32-pixel cross by complementing each four-plane VGA index.
        if self.pointer.tool_cursor
            && matches!(
                self.tool,
                Tool::Pick
                    | Tool::Lasso
                    | Tool::Airbrush
                    | Tool::Line
                    | Tool::Curve
                    | Tool::Rectangle
                    | Tool::Rounded
                    | Tool::FilledRectangle
                    | Tool::FilledRounded
                    | Tool::Ellipse
                    | Tool::FilledEllipse
                    | Tool::Polygon
                    | Tool::FilledPolygon
            )
        {
            for i in -16..16 {
                for (u, v) in [(x + i, y), (x, y + i)] {
                    if (0..c.w).contains(&u) && (0..c.h).contains(&v) {
                        let old = raster::color_at(c, (u, v));
                        let new = PALETTE
                            .iter()
                            .position(|&p| p == old)
                            .map_or(old ^ WHITE, |n| PALETTE[15 - n]);
                        c.pixel(u, v, new);
                    }
                }
            }
        } else {
            crate::pointer::draw_cursor(c, x, y, self.pointer_shape());
        }
    }
}

fn key_button(key: Key) -> Mouse {
    if key == Key::Insert {
        Mouse::Left
    } else {
        Mouse::Right
    }
}

impl Paint {
    pub(super) fn key_dragging(&self) -> bool {
        self.pointer.held.is_some()
    }

    pub(super) fn release_button(&mut self, key: Key, m: Mods, w: i32, h: i32) -> Action {
        if self.pointer.cancelled == Some(key) {
            self.pointer.cancelled = None;
        }
        if self.pointer.held != Some(key) {
            return Action::None;
        }
        self.pointer.held = None;
        let Some((x, y)) = self.pointer.location else {
            return Action::None;
        };
        let virtual_cursor = self.pointer.virtual_cursor;
        let tool_cursor = self.pointer.tool_cursor;
        let result = self.event_inner(Event::Up(x, y, key_button(key), m), w, h);
        self.pointer.virtual_cursor = virtual_cursor;
        self.pointer.tool_cursor = tool_cursor;
        result
    }

    /// Only physical events enter here. Pointer-generated button messages
    /// go straight to event_inner and cannot compete with a mouse capture.
    pub(super) fn pointer_input(&mut self, e: &Event) -> bool {
        match e {
            Event::Key(k @ (Key::Insert | Key::Delete), _) => {
                if self.pointer.held.is_some() || self.pointer.cancelled == Some(*k) {
                    return true;
                }
            }
            Event::Down(..) => self.pointer.mouse_down = true,
            Event::Up(..) => self.pointer.mouse_down = false,
            _ => {}
        }
        if matches!(
            e,
            Event::Key(Key::Escape, _) | Event::Blur | Event::Command(_) | Event::Down(..)
        ) && let Some(key) = self.pointer.held.take()
        {
            self.pointer.cancelled = Some(key);
            self.scroll_drag = None;
            if !matches!(self.gesture, Gesture::Idle) {
                self.cancel();
                if matches!(e, Event::Key(Key::Escape, _)) {
                    return true;
                }
            }
        }
        false
    }
}
