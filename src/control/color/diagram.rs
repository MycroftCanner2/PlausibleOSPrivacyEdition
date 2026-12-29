//! CPCOLOR.C SetupScreenDiagram, PaintElement, ElementFromPt.
//! At 640x480 the dialog uses a 242x182 sample with an 18-pixel title
//! and menu, 17-pixel scrollbar, and 5-pixel sizing border.
use crate::{gdi::*, notepad::scroll::Bar};

const SAMPLE: Rect = Rect::new(12, 102, 242, 182);
const BACK: Rect = Rect::new(21, 111, 215, 157);
const FRONT: Rect = Rect::new(30, 136, 215, 141);
const ACTIVE: Rect = Rect::new(36, 143, 202, 18);
const INACTIVE: Rect = Rect::new(27, 118, 202, 18);
const MENU: Rect = Rect::new(36, 162, 202, 18);
const SPACE: Rect = Rect::new(36, 181, 186, 89);
const WINDOW: Rect = Rect::new(134, 186, 83, 79);
const PULL: Rect = Rect::new(35, 180, 89, 34);
const BUTTON: Rect = Rect::new(146, 230, 59, 29);
const SCROLL: Rect = Rect::new(222, 180, 17, 91);

pub(super) fn draw(c: &mut Canvas, r: Rect, colors: &[Color; 21]) {
    let at = |rc: Rect| rc.offset(r.x, r.y);
    let solid = |idx: usize| nearest_color(colors[idx]);
    let brush = |c: &mut Canvas, rc, idx: usize| {
        c.pattern_blt(
            at(rc),
            &color_dither(colors[idx]),
            (r.x + 5, r.y + 24),
            Rop3::PATCOPY,
        );
    };
    let frame = solid(6);
    let centered = |c: &mut Canvas, rc: Rect, title: &str, idx| {
        let x = rc.x + (rc.w >> 1) - (Font::System.width(title) >> 1);
        c.text(x + r.x, rc.y + r.y, title, Font::System, solid(idx));
    };
    brush(c, SAMPLE, 1);
    for (window, bar, caption, captext, border, title) in [
        (BACK, INACTIVE, 3, 19, 11, "Inactive"),
        (FRONT, ACTIVE, 2, 9, 10, "Active"),
    ] {
        brush(c, window, border);
        c.frame(at(window), frame);
        let inner = Rect::new(window.x + 5, window.y + 6, window.w - 11, window.h - 12);
        brush(c, inner, 12);
        c.frame(at(inner), frame);
        brush(c, bar, caption);
        centered(c, bar, title, captext);
        let menu = bar.offset(0, 19);
        c.fill(at(menu), solid(4));
        for y in [menu.y - 1, menu.bottom()] {
            c.fill(at(Rect::new(menu.x, y, menu.w, 1)), frame);
        }
        for y in [window.y + 1, window.bottom() - 6] {
            if window == BACK {
                continue;
            }
            for x in [inner.x + 18, inner.right() - 20] {
                c.fill(at(Rect::new(x, y, 1, 5)), frame);
            }
        }
        for y in [bar.bottom(), inner.bottom() - 20] {
            c.fill(at(Rect::new(window.x + 1, y, 4, 1)), frame);
            c.fill(at(Rect::new(inner.right(), y, 5, 1)), frame);
        }
    }
    c.text(r.x + 40, r.y + 162, "File  Edit", Font::System, solid(7));
    c.fill(at(PULL), solid(4));
    c.frame(at(PULL), frame);
    c.fill(at(Rect::new(36, 197, 87, 16)), solid(13));
    c.text(r.x + 36, r.y + 181, "Disabled", Font::System, solid(17));
    c.text(r.x + 36, r.y + 197, "Highlighted", Font::System, solid(14));
    c.fill(at(WINDOW), solid(5));
    c.frame(at(WINDOW), frame);
    centered(c, Rect::new(135, 187, 81, 16), "Window ", 8);
    centered(c, Rect::new(135, 203, 81, 16), "Text", 8);
    // DrawPushButton with the four staged component colors, before
    // SetSysColors changes other windows.
    let b = at(BUTTON);
    c.fill(Rect::new(b.x + 1, b.y, b.w - 2, b.h), frame);
    c.fill(Rect::new(b.x, b.y + 1, b.w, b.h - 2), frame);
    brush(c, BUTTON.inset(1), 15);
    for n in [1, 2] {
        let edge = b.inset(n);
        c.fill(Rect::new(edge.x, edge.y, edge.w - 1, 1), solid(20));
        c.fill(Rect::new(edge.x, edge.y, 1, edge.h - 1), solid(20));
        c.fill(Rect::new(edge.right() - 1, edge.y, 1, edge.h), solid(16));
        c.fill(Rect::new(edge.x, edge.bottom() - 1, edge.w, 1), solid(16));
    }
    c.center(b, "OK", Font::System, solid(18));
    let bar = Bar {
        rect: at(SCROLL),
        vertical: true,
        position: 0,
        max: 1,
    };
    bar.draw(c, None);
    // PaintElement uses the pending COLOR_WINDOWFRAME on the sample.
    c.frame(bar.rect, frame);
    brush(c, Rect::new(223, 198, 15, 55), 0);
    c.fill(at(Rect::new(223, 197, 15, 1)), frame);
    c.fill(at(Rect::new(223, 253, 15, 1)), frame);
}

// Cycle through the four button constituents and the two highlight colors
// on repeated clicks at the same place. Indices are COLOR_* numbers.
pub(super) fn element_from_pt(x: i32, y: i32, current: usize) -> Option<usize> {
    let hit = |r: Rect| r.contains(x, y);
    Some(if !hit(SAMPLE) {
        return None;
    } else if hit(BUTTON) {
        match current {
            15 => 16,
            16 => 18,
            18 => 20,
            _ => 15,
        }
    } else if hit(WINDOW.inset(1)) {
        if y < 219 { 8 } else { 5 }
    } else if hit(PULL.inset(1)) {
        if y < 197 {
            17
        } else if current == 13 {
            14
        } else {
            13
        }
    } else if hit(WINDOW) || hit(PULL) {
        6
    } else if hit(SPACE) {
        12
    } else if hit(MENU) {
        if x < 100 { 7 } else { 4 }
    } else if hit(ACTIVE) {
        if (115..159).contains(&x) { 9 } else { 2 }
    } else if hit(INACTIVE) {
        if (99..157).contains(&x) { 19 } else { 3 }
    } else if hit(SCROLL) {
        if (198..254).contains(&y) { 0 } else { current }
    } else if hit(FRONT.inset(1)) {
        10
    } else if hit(BACK.inset(1)) {
        11
    } else if hit(FRONT) || hit(BACK) {
        6
    } else {
        1
    })
}
