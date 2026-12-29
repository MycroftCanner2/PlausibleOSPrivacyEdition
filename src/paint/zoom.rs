//! MENUCMD.C MISCzoomIn and MISCzoomOut are distinct drawing modes.
//! ZOOMINDP.C first tracks an outline, then switches to the eightfold
//! editor. ZOOMOTWP.C creates a fitted view for selecting the whole image.
use super::*;
use layout::Layout;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum Zoom {
    #[default]
    Normal,
    Aim,
    Grid(Rect),
    Overview {
        previous: Tool,
        offset: Pt,
    },
}

impl Zoom {
    pub fn overview(self) -> bool {
        matches!(self, Self::Overview { .. })
    }
    pub fn grid(self) -> bool {
        matches!(self, Self::Grid(_))
    }
    pub fn origin(self) -> Pt {
        match self {
            Self::Grid(base) => (8 * base.x, 8 * base.y),
            _ => (0, 0),
        }
    }
}

/// ZOOMOTWP.C ComputeZoomRect chooses the limiting side and rounds its
/// counterpart to the nearest pel before centering in the child window.
pub(super) fn fit(view: Rect, image: &Canvas) -> Rect {
    let (w, h) = (image.w, image.h);
    let (dw, dh) = if view.w * h > view.h * w {
        (((view.h * w + h / 2) / h).max(1), view.h.max(1))
    } else {
        (view.w.max(1), ((view.w * h + w / 2) / w).max(1))
    };
    Rect::new(
        view.x + (view.w - dw) / 2,
        view.y + (view.h - dh) / 2,
        dw,
        dh,
    )
}

/// CALCVIEW.C CalcView rounds image extents up to complete 8-pel cells.
fn zoom_rect(l: &Layout, point: Pt) -> Rect {
    let w = (l.paper.w + 7) / 8;
    let h = (l.paper.h + 7) / 8;
    let (x, y) = l.to_screen(point);
    Rect::new(
        x.min(l.paper.right() - w),
        y.min(l.paper.bottom() - h),
        w,
        h,
    )
}

impl Paint {
    pub(super) fn zoom_command(&mut self, inward: bool, w: i32, h: i32) {
        self.finish();
        self.selection = None;
        self.pick = Pick::Normal;
        self.scroll_drag = None;
        if self.mode != Zoom::Normal {
            self.leave_zoom();
            return;
        }
        if self.zoom != 1 {
            self.zoom = 1;
            self.scroll = (0, 0);
        }
        self.scroll = calc_wnds(self, w, h).offset;
        if inward {
            if self.tool != Tool::Roller {
                self.tool = Tool::Brush;
            }
            self.mode = Zoom::Aim;
        } else {
            self.mode = Zoom::Overview {
                previous: self.tool,
                offset: self.scroll,
            };
            self.tool = Tool::Pick;
        }
    }

    pub(super) fn leave_zoom(&mut self) {
        match self.mode {
            Zoom::Grid(base) => self.scroll = (base.x, base.y),
            Zoom::Overview { previous, offset } => {
                self.scroll = offset;
                self.tool = previous;
                self.selection = None;
            }
            _ => {}
        }
        self.finish();
        self.mode = Zoom::Normal;
        self.zoom = 1;
        self.hover = None;
        self.scroll_drag = None;
    }

    pub(super) fn zoom_event(&mut self, e: &Event, l: &Layout) -> bool {
        match *e {
            Event::Key(Key::Escape, _) => {
                self.leave_zoom();
                true
            }
            Event::Down(x, y, button, ..) if l.paper.contains(x, y) && self.mode == Zoom::Aim => {
                if button == Mouse::Right {
                    self.leave_zoom();
                } else {
                    self.hover = Some(l.point(x, y, &self.doc.page));
                }
                true
            }
            Event::Up(x, y, Mouse::Left, _)
                if self.mode == Zoom::Aim
                    && l.paper.contains(x, y)
                    && self.scroll_drag.is_none() =>
            {
                let r = zoom_rect(l, l.point(x, y, &self.doc.page));
                let base = Rect::new(l.offset.0, l.offset.1, l.paper.w, l.paper.h);
                self.mode = Zoom::Grid(base);
                self.zoom = 8;
                self.scroll = (
                    (base.x + r.x - l.paper.x) * 8,
                    (base.y + r.y - l.paper.y) * 8,
                );
                self.hover = None;
                true
            }
            Event::Down(x, y, ..) if l.tools.contains(x, y) => {
                self.mode == Zoom::Aim
                    || self.mode.overview()
                    || !matches!(l.tool(x, y), Tool::Brush | Tool::Roller)
            }
            Event::Scroll(_, _, _, _, m) if m.shortcut() => {
                self.leave_zoom();
                true
            }
            Event::Scroll(..) if self.mode.overview() => true,
            _ => false,
        }
    }

    pub(super) fn zoom_outline(&self, c: &mut Canvas, l: &Layout) {
        if let Some(pt) = self.hover {
            let r = zoom_rect(l, pt);
            c.invert(r);
            if r.w > 2 && r.h > 2 {
                c.invert(r.inset(1));
            }
        }
    }

    /// ZOOMINWP.C WM_PAINT paints the ordinary-size thumbnail first,
    /// excludes it, and stretches the image through a one-pel grid.
    pub(super) fn draw_grid(&self, c: &mut Canvas, l: &Layout) {
        let area = l.paper;
        let (w, h) = ((area.w + 7) / 8, (area.h + 7) / 8);
        for x in (7..area.w).step_by(8) {
            c.fill(Rect::new(area.x + x, area.y, 1, area.h), BLACK);
        }
        for y in (7..area.h).step_by(8) {
            c.fill(Rect::new(area.x, area.y + y, area.w, 1), BLACK);
        }
        let (tw, th) = (w + 8 - w % 8, h + 8 - h % 8);
        let (left, top) = (area.x + (tw - w) / 2, area.y + (th - h) / 2);
        c.fill(Rect::new(area.x, area.y, tw, th), BLACK);
        let page = &self.doc.page;
        for y in 0..h.min(page.h - l.offset.1 / 8) {
            for x in 0..w.min(page.w - l.offset.0 / 8) {
                let pt = (l.offset.0 / 8 + x, l.offset.1 / 8 + y);
                c.pixel(
                    left + x,
                    top + y,
                    self.doc
                        .display_pixel(raster::color_at(page, pt), pt.0, pt.1),
                );
            }
        }
    }

    pub(super) fn draw_overview(&self, c: &mut Canvas, l: &Layout) {
        let page = &self.doc.page;
        for row in 0..l.paper.h {
            for col in 0..l.paper.w {
                let (sx, sy) = view::stretch_point(page, l.paper, col, row);
                let color = self
                    .doc
                    .display_pixel(raster::color_at(page, (sx, sy)), sx, sy);
                c.pixel(l.paper.x + col, l.paper.y + row, color);
            }
        }
        c.frame(l.paper, BLACK);
    }
}
