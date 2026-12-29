//! WIN31/CORE/SHELL/PROGMAN/PMGROUP.C, with offsets and rectangles in
//! client coordinates. Vec index zero corresponds to pGroup->pItems.
//! Selection therefore survives both sorting by position and overlapping icons.

use super::*;

// PMINIT.C, VGA. One border pixel, with two on each side of each icon.
pub(super) const STEP_X: i32 = 75;
pub(super) const STEP_Y: i32 = 72;
pub(super) const INSET: i32 = 2;
pub(super) const ICON: i32 = 32 + INSET * 2;
const FIRST: i32 = (STEP_X - ICON) / 2 + INSET;
const SB: i32 = 16;

#[derive(Clone, Debug)]
pub(super) struct Shortcut {
    pub kind: Kind,
    pub name: String,
    pub icon_kind: Option<Kind>,
    pub working_dir: String,
    pub hotkey: Option<HotKey>,
    pub x: i32,
    pub y: i32,
    pub minimized: bool,
}

impl Shortcut {
    pub fn new(kind: Kind, slot: i32, cols: i32) -> Self {
        let (x, y) = grid(slot, cols);
        Self {
            kind,
            name: program(kind).name.into(),
            icon_kind: None,
            working_dir: String::new(),
            hotkey: None,
            x,
            y,
            minimized: false,
        }
    }
    pub fn icon(&self) -> Rect {
        Rect::new(self.x, self.y, ICON, ICON)
    }

    // ComputeIconPosition and PMWPROCS.C's title recalculation. The original
    // wraps at the icon pitch less two margins, counting 1px above/below.
    pub fn caption(&self) -> Caption<'_> {
        Caption::new(&self.name, self.x + ICON / 2, self.y + ICON - 1)
    }

    fn hit(&self, x: i32, y: i32) -> bool {
        self.icon().contains(x, y) || self.caption().rect.contains(x, y)
    }

    pub fn execute(&self) -> Action {
        if self.minimized {
            Action::LaunchMinimized(self.kind)
        } else {
            Action::Launch(self.kind)
        }
    }
}

fn grid(index: i32, cols: i32) -> (i32, i32) {
    (index % cols * STEP_X + FIRST, index / cols * STEP_Y)
}

pub(super) struct Caption<'a> {
    pub rect: Rect,
    lines: Vec<&'a str>,
}

impl<'a> Caption<'a> {
    pub fn new(name: &'a str, cx: i32, y: i32) -> Self {
        let mut lines = Vec::new();
        let mut start = 0;
        let mut width = 0;
        for (end, _) in name
            .match_indices(' ')
            .chain(std::iter::once((name.len(), "")))
        {
            let span = &name[start..end];
            if Font::Normal.width(span) > STEP_X - 2 * INSET
                && let Some(break_at) = span.rfind(' ')
            {
                // USER/CTLMGR.C SkipWord keeps the final space when centering.
                lines.push(&span[..=break_at]);
                width = width.max(Font::Normal.width(&span[..=break_at]));
                start += break_at + 1;
            }
        }
        lines.push(&name[start..]);
        width = width.max(Font::Normal.width(&name[start..])) + 2 * INSET;
        let height = Font::Normal.height() * lines.len() as i32 + 2;
        Self {
            rect: Rect::new(cx - width / 2, y, width, height),
            lines,
        }
    }

    pub fn paint(&self, c: &mut Canvas, dx: i32, dy: i32, selected: bool) {
        let r = self.rect.offset(dx, dy);
        if selected {
            c.fill(r, sys(13));
        }
        for (i, line) in self.lines.iter().enumerate() {
            let x = r.x + (r.w - Font::Normal.width(line)) / 2;
            c.text(
                x,
                r.y + i as i32 * Font::Normal.height(),
                line,
                Font::Normal,
                sys(if selected { 14 } else { 8 }),
            );
        }
    }
}

#[derive(Debug)]
pub(super) struct Group {
    pub name: String,
    pub file: String,
    pub items: Vec<Shortcut>,
    pub frame: Option<Rect>,
    pub minimized: bool,
    pub icon_slot: usize,
    pub scroll: [i32; 2],
}

impl Group {
    pub fn new(name: &str, entries: &[(i32, Kind)]) -> Self {
        Self {
            name: name.into(),
            file: String::new(),
            items: entries
                .iter()
                .map(|&(slot, k)| Shortcut::new(k, slot, 6))
                .collect(),
            frame: None,
            minimized: false,
            icon_slot: 0,
            scroll: [0, 0],
        }
    }

    // PMGSEG.C StartupGroup walks the leftmost remaining icon within a
    // half-pitch of this row's top. A simple coordinate sort changes the
    // order of staggered items and launches stacked icons multiple times.
    // The host receives registered kinds instead of WinExec command lines.
    pub fn startup_items(&self) -> Vec<(Kind, bool)> {
        const LOW: i32 = -32767;
        const HIGH: i32 = 32767;
        let mut out = Vec::new();
        let (mut x_last, mut y_last) = (LOW, LOW);
        loop {
            let (mut x_best, mut y_best) = (HIGH, HIGH);
            let mut next = None;
            for t in &self.items {
                if t.y >= y_last && t.y <= y_last + STEP_Y / 2 && t.x < x_best && t.x > x_last {
                    x_best = t.x;
                    next = Some(t);
                } else if t.y > y_last + STEP_Y / 2 && t.y < y_best {
                    y_best = t.y;
                }
            }
            if let Some(t) = next {
                x_last = x_best;
                out.push((t.kind, t.minimized));
            } else if y_best != HIGH {
                x_last = LOW;
                y_last = y_best;
            } else {
                break;
            }
        }
        out
    }

    // CalcGroupScrolls: each bar may force the other, so compute a fixed
    // point. Titles matter vertically but their horizontal overhang is ignored.
    pub fn view(&self, window: Rect) -> View {
        let mut area = chrome::client(window, false);
        let mut extent = [0, 0];
        for t in &self.items {
            extent[0] = extent[0].max(t.icon().right());
            extent[1] = extent[1].max(t.caption().rect.bottom());
        }
        let mut h = false;
        let mut v = false;
        loop {
            if !h && extent[0] > area.w {
                h = true;
                area.h = (area.h - SB).max(0);
                continue;
            }
            if !v && extent[1] > area.h {
                v = true;
                area.w = (area.w - SB).max(0);
                continue;
            }
            break;
        }
        let max = [(extent[0] - area.w).max(0), (extent[1] - area.h).max(0)];
        let pos = [
            self.scroll[0].clamp(0, max[0]),
            self.scroll[1].clamp(0, max[1]),
        ];
        View { area, max, pos }
    }

    // PaintGroup reverses the list to draw the top item last. The GDI canvas
    // already clips to the update region, so a second bitmap is unnecessary.
    pub fn paint(
        &self,
        c: &mut Canvas,
        window: Rect,
        active: bool,
        maximized: bool,
        dragging: bool,
    ) {
        chrome::window(c, window, &self.name, active, maximized, true);
        let view = self.view(window);
        c.fill(chrome::client(window, false), sys(5));
        view.paint_bars(c);
        c.push_clip(view.area);
        let (dx, dy) = view.origin();
        let items = &self.items[usize::from(dragging && !self.items.is_empty())..];
        for t in items.iter().rev() {
            icons::draw(
                c,
                dx + t.x + INSET,
                dy + t.y + INSET,
                t.icon_kind.unwrap_or(t.kind),
            );
        }
        for (i, t) in items.iter().enumerate().rev() {
            t.caption().paint(c, dx, dy, active && !dragging && i == 0);
        }
        c.pop_clip();
    }

    pub fn hit(&self, view: View, x: i32, y: i32) -> Option<usize> {
        let (dx, dy) = view.origin();
        self.items.iter().position(|t| t.hit(x - dx, y - dy))
    }

    // BringItemToTop followed by ViewActiveItem. Move only enough to expose
    // the entire icon and the bottom of its title, just like PMGROUP.C.
    pub fn select(&mut self, index: usize, window: Rect) {
        if index >= self.items.len() {
            return;
        }
        self.items[..=index].rotate_right(1);
        let v = self.view(window);
        let item = &self.items[0];
        let lx = [item.x, item.y];
        let hx = [item.icon().right(), item.caption().rect.bottom()];
        for (axis, len) in [v.area.w, v.area.h].into_iter().enumerate() {
            self.scroll[axis] = if lx[axis] < v.pos[axis] {
                lx[axis]
            } else if hx[axis] > v.pos[axis] + len {
                hx[axis] - len
            } else {
                v.pos[axis]
            };
        }
    }

    // KeyWindow searches a 90-degree cone using L1 distance. Ties prefer the
    // last encountered item. This still works after arbitrary icon dragging.
    pub fn step(&mut self, key: Key, window: Rect) {
        let Some(origin) = self.items.first() else {
            return;
        };
        let mut nearest = None;
        let mut distance = i32::MAX;
        for (index, t) in self.items.iter().enumerate().skip(1) {
            let dx = t.x - origin.x;
            let dy = t.y - origin.y;
            let allowed = match key {
                Key::Left => dx < 0 && -dx >= dy.abs(),
                Key::Right => dx > 0 && dx >= dy.abs(),
                Key::Up => dy < 0 && -dy >= dx.abs(),
                Key::Down => dy > 0 && dy >= dx.abs(),
                _ => false,
            };
            if allowed && dx.abs() + dy.abs() <= distance {
                distance = dx.abs() + dy.abs();
                nearest = Some(index);
            }
        }
        if let Some(n) = nearest {
            self.select(n, window)
        }
    }

    // CharWindow + MakeFirstItemLast. Hitting C repeatedly cycles Control
    // Panel and Clipboard Viewer instead of sticking on the same entry.
    pub fn type_select(&mut self, ch: char, window: Rect) {
        if let Some((n, _)) = self.items.iter().enumerate().skip(1).find(|(_, t)| {
            t.name
                .chars()
                .next()
                .is_some_and(|s| s.eq_ignore_ascii_case(&ch))
        }) {
            self.items.rotate_left(1);
            self.select(n - 1, window);
        }
    }

    // ArrangeItems. Sort a list of positions, preserving paint/selection order.
    pub fn arrange(&mut self, window: Rect) {
        let cols = (chrome::client(window, false).w / STEP_X).max(1);
        let mut indices: Vec<_> = (0..self.items.len()).collect();
        indices.sort_by_key(|&i| {
            let item = &self.items[i];
            ((item.y + STEP_Y / 2) / STEP_Y, item.x)
        });
        for (n, i) in indices.into_iter().enumerate() {
            (self.items[i].x, self.items[i].y) = grid(n as i32, cols);
        }
        self.scroll = [0, 0];
        self.select(0, window);
    }

    // ComputeIconPosition's -1 sentinel requests the first free OfficialRect.
    pub fn vacant(&self, window: Rect) -> (i32, i32) {
        let cols = (self.view(window).area.w / STEP_X).max(1);
        for n in 0.. {
            let (x, y) = grid(n, cols);
            if self
                .items
                .iter()
                .all(|t| (t.x - x).abs() >= STEP_X - 1 || (t.y - y).abs() >= STEP_Y - 1)
            {
                return (x, y);
            }
        }
        unreachable!()
    }
}

#[derive(Clone, Copy)]
pub(super) struct View {
    pub area: Rect,
    pub pos: [i32; 2],
    pub max: [i32; 2],
}

impl View {
    pub fn origin(self) -> (i32, i32) {
        (self.area.x - self.pos[0], self.area.y - self.pos[1])
    }
    pub fn bar(self, axis: usize) -> Option<Bar> {
        (self.max[axis] > 0).then(|| Bar {
            axis,
            pos: self.pos[axis],
            max: self.max[axis],
            rect: if axis == 0 {
                Rect::new(self.area.x, self.area.bottom(), self.area.w, SB)
            } else {
                Rect::new(self.area.right(), self.area.y, SB, self.area.h)
            },
        })
    }
    fn paint_bars(self, c: &mut Canvas) {
        for axis in 0..2 {
            if let Some(b) = self.bar(axis) {
                b.paint(c)
            }
        }
        if self.max[0] > 0 && self.max[1] > 0 {
            let corner = Rect::new(self.area.right(), self.area.bottom(), SB, SB);
            c.fill(corner, BLACK);
            c.fill(Rect::new(corner.x + 1, corner.y + 1, SB - 1, SB - 1), GRAY);
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Bar {
    pub axis: usize,
    pub rect: Rect,
    pub pos: i32,
    pub max: i32,
}

impl Bar {
    fn len(self) -> i32 {
        if self.axis == 0 {
            self.rect.w
        } else {
            self.rect.h
        }
    }
    fn travel(self) -> i32 {
        (self.len() - 3 * SB).max(0)
    }
    fn thumb(self) -> i32 {
        SB + (self.travel() * self.pos + self.max / 2) / self.max
    }
    pub fn offset(self, x: i32, y: i32) -> i32 {
        if self.axis == 0 {
            x - self.rect.x
        } else {
            y - self.rect.y
        }
    }
    pub fn drag(self, delta: i32) -> i32 {
        let range = self.travel().max(1);
        (self.pos + delta.clamp(-range, range) * self.max / range).clamp(0, self.max)
    }
    // WM_HSCROLL / WM_VSCROLL, ScrollMessage. None identifies the thumb.
    pub fn press(self, x: i32, y: i32) -> Option<i32> {
        let t = self.offset(x, y);
        let delta = if t < SB {
            -ICON
        } else if t >= self.len() - SB {
            ICON
        } else if t < self.thumb() {
            -self.len() / 2
        } else if t >= self.thumb() + SB {
            self.len() / 2
        } else {
            return None;
        };
        Some((self.pos + delta).clamp(0, self.max))
    }
    pub(super) fn paint(self, c: &mut Canvas) {
        let r = self.rect;
        let horizontal = self.axis == 0;
        let point = |u, v| {
            if horizontal {
                (r.x + u, r.y + v)
            } else {
                (r.x + v, r.y + u)
            }
        };
        let line = |c: &mut Canvas, u, v, l, m, color| {
            let (x, y) = point(u, v);
            let (x2, y2) = point(l, m);
            c.line(x, y, x2, y2, color);
        };
        c.push_clip(r);
        c.fill(r, GRAY);
        line(c, 0, 0, self.len() - 1, 0, BLACK);
        for (pos, direction) in [(0, -1), (self.len() - 15, 1), (self.thumb(), 0)] {
            if direction == 0 && self.travel() == 0 {
                continue;
            }
            let (x, y) = point(pos, 1);
            let b = Rect::new(x, y, 15, 15);
            c.fill(b, GRAY);
            c.line(x, y, x + 13, y, WHITE);
            c.line(x, y, x, y + 13, WHITE);
            c.line(x + 14, y, x + 14, y + 14, DARK);
            c.line(x, y + 14, x + 14, y + 14, DARK);
            c.line(x + 13, y + 1, x + 13, y + 13, DARK);
            c.line(x + 1, y + 13, x + 13, y + 13, DARK);
            line(c, pos - 1, 1, pos - 1, 15, BLACK);
            line(c, pos + 15, 1, pos + 15, 15, BLACK);
            if direction != 0 {
                for d in -3i32..=3 {
                    let z = pos + 7;
                    let end = if d.abs() <= 1 { 3 } else { 0 };
                    line(
                        c,
                        z + direction * (3 - d.abs()),
                        8 + d,
                        z - direction * end,
                        8 + d,
                        BLACK,
                    );
                }
            }
        }
        c.pop_clip();
    }
}
