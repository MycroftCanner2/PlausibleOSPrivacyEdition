//! Ports of WIN31/APPS/PBRUSH/CALCWNDS.C CalcWnds, SIZEWP.C LocateSize and
//! SCROLIMG.C ScrollImage. The stretch and palette math uses client pixels,
//! just as the VGA executable does, irrespective of the host display's DPI.
use super::*;
use crate::notepad::scroll::{Bar, Part};

pub(super) const SIZES: [i32; 8] = [1, 2, 3, 4, 5, 7, 9, 11];
pub(super) const SIZE_Y: [i32; 8] = [8, 13, 19, 26, 34, 43, 54, 67];

pub(super) struct Layout {
    pub tools: Rect,
    pub sizes: Rect,
    pub colors: Rect,
    pub display: Rect,
    pub paper: Rect,
    pub offset: Pt,
    pub zoom: i32,
    overview: Option<Pt>,
    pub bars: [Option<Bar>; 2],
}

pub(super) fn calc_wnds(p: &Paint, w: i32, h: i32) -> Layout {
    let hx = ((w * 3) >> 10).max(2);
    let hy = ((h * 2) >> 10).max(2);
    let snap = |measured: i32, native: i32| {
        if (46..55).contains(&(50 * measured / native)) {
            native
        } else {
            measured
        }
    };
    let tw = snap(((w * 100) >> 10).max(8), 58);
    let th = snap(((h * 770) >> 10).max(40), 279);
    let tools = if p.show_tools {
        Rect::new(hx, hy, tw - 1, th - 1)
    } else {
        Rect::default()
    };
    let sizes = if p.show_tools {
        Rect::new(hx, th + 2 * hy, tw - 1, (h - th - 3 * hy).max(3) - 1)
    } else {
        Rect::default()
    };
    let left = if p.show_tools { tw + 2 * hx } else { hx };
    let pw = if p.show_tools {
        (w * 900) >> 10
    } else {
        (w * (1024 - 2 * hx)) >> 10
    };
    let ph = if p.show_palette {
        (h * 900) >> 10
    } else {
        (h * (1024 - 4 * hy)) >> 10
    };
    let colors = if p.show_palette {
        Rect::new(
            tw + 2 * hx,
            ph + 2 * hy,
            ((w * 900) >> 10).max(16) - 1,
            ((h * 100) >> 10).max(10) - 1,
        )
    } else {
        Rect::default()
    };
    let (iw, ih) = (p.doc.page.w * p.zoom, p.doc.page.h * p.zoom);
    let mut dw = iw.min(pw) + 2;
    let mut dh = ih.min(ph) + 2;
    let mut horizontal = dw > pw;
    if horizontal {
        dh += 16;
    }
    let vertical = dh > ph;
    if vertical {
        dw += 16;
    }
    horizontal |= dw > pw;
    let display = Rect::new(left, hy, dw.min(pw), dh.min(ph));
    let mut paper = display.inset(1);
    if horizontal {
        paper.h -= 16;
    }
    if vertical {
        paper.w -= 16;
    }
    let mut overview = None;
    if p.mode.overview() {
        horizontal = false;
        paper = zoom::fit(display.inset(1), &p.doc.page);
        overview = Some((iw, ih));
    }
    let (mx, my) = if let Zoom::Grid(base) = p.mode {
        (
            (base.w - (paper.w + 7) / 8).max(0) * 8,
            (base.h - (paper.h + 7) / 8).max(0) * 8,
        )
    } else {
        ((iw - paper.w).max(0), (ih - paper.h).max(0))
    };
    let origin = p.mode.origin();
    let snap = |v: i32| if p.mode.grid() { (v + 4) / 8 * 8 } else { v };
    let offset = (
        snap(p.scroll.0).clamp(origin.0, origin.0 + mx),
        snap(p.scroll.1).clamp(origin.1, origin.1 + my),
    );
    let bars = [
        horizontal.then(|| Bar {
            rect: Rect::new(display.x, paper.bottom(), paper.w + 2, 17),
            vertical: false,
            position: (offset.0 - origin.0) as usize,
            max: mx as usize,
        }),
        (vertical && overview.is_none()).then(|| Bar {
            rect: Rect::new(paper.right(), display.y, 17, paper.h + 2),
            vertical: true,
            position: (offset.1 - origin.1) as usize,
            max: my as usize,
        }),
    ];
    Layout {
        tools,
        sizes,
        colors,
        display,
        paper,
        offset,
        zoom: p.zoom,
        overview,
        bars,
    }
}

impl Layout {
    pub fn point(&self, x: i32, y: i32, page: &Canvas) -> Pt {
        if let Some((w, h)) = self.overview {
            return (
                (x - self.paper.x).clamp(0, self.paper.w - 1) * w / self.paper.w,
                (y - self.paper.y).clamp(0, self.paper.h - 1) * h / self.paper.h,
            );
        }
        let col = ((x - self.paper.x + self.offset.0) / self.zoom).clamp(0, page.w - 1);
        let row = ((y - self.paper.y + self.offset.1) / self.zoom).clamp(0, page.h - 1);
        (col, row)
    }

    pub fn to_screen(&self, point: Pt) -> Pt {
        if let Some((w, h)) = self.overview {
            return (
                self.paper.x + (point.0 * self.paper.w + w - 1) / w,
                self.paper.y + (point.1 * self.paper.h + h - 1) / h,
            );
        }
        (
            self.paper.x + point.0 * self.zoom - self.offset.0,
            self.paper.y + point.1 * self.zoom - self.offset.1,
        )
    }

    pub fn shifted(mut self, x: i32, y: i32) -> Self {
        for r in [
            &mut self.tools,
            &mut self.sizes,
            &mut self.colors,
            &mut self.display,
            &mut self.paper,
        ] {
            *r = r.offset(x, y);
        }
        for bar in self.bars.iter_mut().flatten() {
            bar.rect = bar.rect.offset(x, y);
        }
        self
    }

    // Dispatch exactly as ToolWP: two columns of nine tools, horizontal
    // split rounded up for odd widths. Clamp the shared bottom/right edges.
    pub fn tool(&self, x: i32, y: i32) -> Tool {
        let row = 9 * (y - self.tools.y) / (self.tools.h - 1).max(1);
        let col = (x - self.tools.x) / (1 + (self.tools.w - 1) / 2);
        TOOLS[(2 * row + col).min(17) as usize]
    }

    pub fn size(&self, y: i32) -> usize {
        let height = (self.sizes.h - 1).max(1);
        let v = ((y - self.sizes.y - 1) * 86 + height / 2) / height;
        (0..8).find(|&n| v < SIZE_Y[n] + SIZES[n]).unwrap_or(7)
    }

    pub fn swatch(&self, x: i32, y: i32) -> Option<usize> {
        let col = (x - self.colors.x - 1).div_euclid((self.colors.w / 16).max(1));
        let row = (y - self.colors.y - 1)
            .div_euclid((self.colors.h / 2).max(1))
            .clamp(0, 1);
        (col >= 2).then(|| ((col - 2).min(13) * 2 + row) as usize)
    }

    pub fn scroll_step(&self, bar: Bar, part: Part) -> i32 {
        let (line, page) = if bar.vertical {
            (10, self.paper.h)
        } else {
            (8, 4 * (self.paper.w / 8))
        };
        let delta = match part {
            Part::Previous => -line,
            Part::Next => line,
            Part::PageBack => -page,
            Part::PageForward => page,
            Part::Thumb(_) => 0,
        };
        (bar.position as i32 + delta).clamp(0, bar.max as i32)
    }
}
