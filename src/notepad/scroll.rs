//! VGA scrollbars. A 17-pixel button advances by 16: adjacent buttons
//! share the black edge. The thumb size is fixed, as in USER/WINSB.C.
use super::layout::BAR;
use crate::gdi::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    Previous,
    Next,
    PageBack,
    PageForward,
    Thumb(i32),
}

#[derive(Clone, Copy)]
pub(crate) struct Bar {
    pub rect: Rect,
    pub vertical: bool,
    pub position: usize,
    pub max: usize,
}

impl Bar {
    fn length(self) -> i32 {
        if self.vertical {
            self.rect.h
        } else {
            self.rect.w
        }
    }
    pub fn along(self, x: i32, y: i32) -> i32 {
        if self.vertical {
            y - self.rect.y
        } else {
            x - self.rect.x
        }
    }
    fn travel(self) -> i32 {
        (self.length() - 3 * BAR - 1).max(0)
    }
    fn thumb(self) -> i32 {
        if self.max == 0 {
            return BAR;
        }
        let travel = self.travel() as usize;
        BAR + ((self.position.min(self.max) * travel + self.max / 2) / self.max) as i32
    }
    pub fn drag(self, along: i32, grab: i32) -> usize {
        let travel = self.travel().max(1);
        let delta = (along - grab - BAR).clamp(0, travel) as usize;
        (delta * self.max + travel as usize / 2) / travel as usize
    }
    pub fn hit(self, along: i32) -> Part {
        if along < BAR {
            Part::Previous
        } else if along >= self.length() - BAR - 1 {
            Part::Next
        } else if along < self.thumb() {
            Part::PageBack
        } else if along >= self.thumb() + BAR {
            Part::PageForward
        } else {
            Part::Thumb(along - self.thumb())
        }
    }
    pub fn draw(self, c: &mut Canvas, pressed: Option<Part>) {
        self.render(c, pressed, false);
    }
    pub fn draw_disabled(self, c: &mut Canvas) {
        self.render(c, None, true);
    }
    fn render(self, c: &mut Canvas, pressed: Option<Part>, disabled: bool) {
        if self.rect.is_empty() {
            return;
        }
        c.push_clip(self.rect);
        c.fill(self.rect, if disabled { WHITE } else { GRAY });
        c.frame(self.rect, BLACK);
        let start = self.rect.x;
        let top = self.rect.y;
        let at = |along: i32| {
            if self.vertical {
                Rect::new(start, top + along, BAR + 1, BAR + 1)
            } else {
                Rect::new(start + along, top, BAR + 1, BAR + 1)
            }
        };
        // Port the masks in DISPLAY/4PLANE/RC_HIGH/{UP,DOWN,LEFT,RIGHT}.BMP
        // geometrically rather than shipping four driver bitmap resources.
        for (offset, part, direction) in [
            (0, Part::Previous, 1),
            (self.length() - BAR - 1, Part::Next, -1),
        ] {
            let r = at(offset);
            let down = pressed == Some(part);
            face(c, r, down);
            let x = r.x + 8 + i32::from(down);
            let y = r.y + 8 + i32::from(down);
            let arrow = |c: &mut Canvas, x: i32, y: i32, color: Color| {
                for i in -3i32..=3 {
                    let radius = if i > 0 { 1 } else { 3 + i };
                    if self.vertical {
                        c.line(
                            x - radius,
                            y + i * direction,
                            x + radius,
                            y + i * direction,
                            color,
                        );
                    } else {
                        c.line(
                            x + i * direction,
                            y - radius,
                            x + i * direction,
                            y + radius,
                            color,
                        );
                    }
                }
            };
            if disabled {
                arrow(c, x + 1, y + 1, WHITE);
                arrow(c, x, y, DARK);
                if self.vertical && part == Part::Previous {
                    // UPI.BMP's lower-left highlight is one pixel longer
                    // than a simple offset mask, its lower-right one shorter.
                    c.pixel(r.x + 5, r.y + 9, WHITE);
                    c.pixel(r.x + 10, r.y + 9, GRAY);
                }
            } else {
                arrow(c, x, y, BLACK);
            }
        }
        if !disabled && self.length() > 3 * BAR {
            face(c, at(self.thumb()), false);
        }
        c.pop_clip();
    }
}

fn face(c: &mut Canvas, r: Rect, pressed: bool) {
    c.fill(r, BLACK);
    c.fill(r.inset(1), DARK);
    if pressed {
        c.fill(Rect::new(r.x + 2, r.y + 2, 14, 14), GRAY);
    } else {
        c.fill(Rect::new(r.x + 1, r.y + 1, 14, 1), WHITE);
        c.fill(Rect::new(r.x + 1, r.y + 1, 1, 14), WHITE);
        c.fill(Rect::new(r.x + 2, r.y + 2, 12, 12), GRAY);
    }
}

/// Full VGA scrollbar including one black border on each side. At 96 dpi
/// the cross-axis size is 17 pixels, one pixel shared with the window frame.
pub fn scrollbar(c: &mut Canvas, r: Rect, vertical: bool, pos: usize, max: usize) {
    let bar = Bar {
        rect: r,
        vertical,
        position: pos,
        max,
    };
    if max == 0 {
        bar.draw_disabled(c)
    } else {
        bar.draw(c, None)
    }
}
