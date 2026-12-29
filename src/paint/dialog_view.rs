//! USA PBRUSH.DLG, converted with the 7x13 MS Sans Serif dialog base units.
//! Coordinates in these resource templates are not pixel positions.
use super::*;

use crate::notepad::{dialogs, scroll::Bar};

pub(super) fn dlu(r: Rect, x: i32, y: i32, w: i32, h: i32) -> Rect {
    Rect::new(
        r.x + 5 + (7 * x + 2) / 4,
        r.y + 24 + (13 * y + 4) / 8,
        (7 * w + 2) / 4,
        (13 * h + 4) / 8,
    )
}

impl Dialog {
    pub(super) fn size(&self) -> Pt {
        match self.panel {
            Panel::Brush => (304, 148),
            Panel::Colors(_) => (367, 161),
            Panel::Attributes => (325, 221),
            Panel::Page => (334, 219),
            Panel::Fonts => (472, 240),
        }
    }

    pub(super) fn field(&self, r: Rect, i: usize) -> Rect {
        match self.panel {
            Panel::Brush => dlu(r, 12 + 24 * i as i32, 12, 24, 24),
            Panel::Attributes => dlu(r, 35, 21 + 22 * i as i32, 32, 12),
            Panel::Colors(_) => dlu(r, 157, 7 + 18 * i as i32, 18, 12),
            Panel::Page => dlu(
                r,
                [26, 93, 26, 93, 38, 38][i],
                [68, 68, 90, 89, 10, 31][i],
                if i < 4 { 32 } else { 50 },
                12,
            ),
            Panel::Fonts => dlu(r, [6, 108, 179][i], 13, [94, 64, 32][i], 12),
        }
    }

    pub(super) fn button(&self, r: Rect, i: usize) -> Rect {
        match self.panel {
            Panel::Brush => dlu(r, if i == 0 { 13 } else { 75 }, 50, 46, 16),
            Panel::Colors(_) => dlu(r, 23 + 55 * i as i32, 61, 46, 16),
            Panel::Page => dlu(r, 134, 5 + 20 * i as i32, 46, 16),
            Panel::Attributes => dlu(r, 128, [3, 25, 57][i], 46, 16),
            Panel::Fonts => dlu(r, 218, 6 + 17 * i as i32, 40, 14),
        }
    }

    pub(super) fn radio(r: Rect, i: usize) -> Rect {
        if i < 3 {
            dlu(r, 87, [20, 33, 49][i], 28, 12)
        } else {
            dlu(r, 17, [82, 96][i - 3], 99, 12)
        }
    }

    pub(super) fn slider(&self, r: Rect, i: usize) -> Bar {
        Bar {
            rect: dlu(r, 28, 7 + 18 * i as i32, 126, 12),
            vertical: false,
            position: self.number(i).clamp(0, 255) as usize,
            max: 255,
        }
    }

    pub(super) fn button_count(&self) -> usize {
        if matches!(self.panel, Panel::Attributes | Panel::Colors(_)) {
            3
        } else {
            2
        }
    }

    pub(in crate::paint) fn draw(&self, c: &mut Canvas, client: Rect, now: u64) {
        let (dw, dh) = self.size();
        let mut pos = self.position.borrow_mut();
        if pos.rect().is_empty() {
            if self.panel == Panel::Fonts {
                pos.open(Rect::new(22, 64, dw, dh));
            } else {
                pos.open(Rect::new(
                    (c.w - dw) / 2 - client.x,
                    (c.h - dh) / 2 - client.y,
                    dw,
                    dh,
                ));
            }
        }
        let r = pos.place(c, client);
        dialogs::frame(c, r, self.title, true);
        for i in 0..self.len() {
            let f = self.field(r, i);
            let selected = i == self.active;
            match self.panel {
                Panel::Brush => brush_button(c, f, i, selected),
                _ => {
                    let label = match self.panel {
                        Panel::Colors(_) => dlu(r, 4, [7, 25, 42][i], 24, 9),
                        Panel::Attributes => dlu(r, [6, 5][i], [21, 45][i], 24, 9),
                        Panel::Page => dlu(
                            r,
                            [7, 62, 7, 62, 4, 4][i],
                            [70, 70, 93, 93, 12, 32][i],
                            24,
                            10,
                        ),
                        Panel::Fonts => dlu(r, [6, 108, 179][i], 3, 48, 9),
                        Panel::Brush => unreachable!(),
                    };
                    dialogs::label(c, label.x, label.y, self.labels[i]);
                    self.values[i].draw(c, f, selected && self.focus_field, now);
                }
            }
        }
        match self.panel {
            Panel::Fonts => self.font_lists(c, r),
            Panel::Page => group(c, dlu(r, 4, 53, 126, 56), "Margins"),
            Panel::Attributes => {
                group(c, dlu(r, 78, 9, 43, 55), "&Units");
                group(c, dlu(r, 8, 69, 111, 43), "C&olors");
                for (i, s) in ["in", "cm", "pels", "Black and White", "Colors"]
                    .iter()
                    .enumerate()
                {
                    let a = Self::radio(r, i);
                    let checked = if i < 3 {
                        i == self.unit as usize
                    } else {
                        self.mono == (i == 3)
                    };
                    let y = a.y + (a.h - 13) / 2;
                    radio(c, a.x, y, checked);
                    dialogs::label(c, a.x + 18, y + 1, s);
                }
            }
            Panel::Colors(_) => {
                for i in 0..3 {
                    slider(c, self.slider(r, i));
                }
                let swatch = dlu(r, 177, 11, 24, 32);
                c.fill(swatch, vga(self.rgb()));
                c.frame(swatch, BLACK);
            }
            _ => {}
        }
        for i in 0..self.button_count() {
            let text = match i {
                0 => "OK",
                1 => "Cancel",
                _ if self.panel == Panel::Attributes => "&Default",
                _ => "R&eset",
            };
            c.button_with(
                self.button(r, i),
                text,
                ButtonStyle {
                    pressed: self.pressed == Some(i),
                    default: i == 0 && self.panel != Panel::Brush,
                    ..ButtonStyle::default()
                },
            );
        }
        if let Some(error) = self.error {
            let warning = Rect::new(r.x + 12, r.bottom() - 49, r.w - 24, 17);
            c.fill(warning, WHITE);
            c.center(warning, error, Font::NormalBold, 0xaa0055);
        }
    }
}

/// BRUSHDLG.C BrushDlg WM_DRAWITEM. The active tip has a hollow outline.
fn brush_button(c: &mut Canvas, b: Rect, i: usize, selected: bool) {
    if selected {
        c.frame(b, BLACK);
    }
    let (w, h) = (b.w / 3, b.h / 3);
    let (x, y) = (b.x + w, b.y + h);
    match i {
        0 => c.fill(Rect::new(x, y, w, h), BLACK),
        1 => c.ellipse(Rect::new(x, y, w, h), Some((BLACK, 1)), Some(BLACK)),
        2 => c.line(x, y + h / 2, x + w - 1, y + h / 2, BLACK),
        3 => c.line(x + w / 2, y, x + w / 2, y + h - 1, BLACK),
        _ => {
            // LineTo omits the far endpoint. On a tie choose the pixel
            // with the smaller Y coordinate in both directions.
            for dx in 0..w {
                let dy = if i == 4 {
                    h - (dx * h + w / 2) / w
                } else {
                    (dx * h + (w - 1) / 2) / w
                };
                c.pixel(x + dx, y + dy, BLACK);
            }
        }
    }
}

pub(super) fn group(c: &mut Canvas, r: Rect, label: &str) {
    c.frame(Rect::new(r.x, r.y + 6, r.w, r.h - 6), BLACK);
    let width = dialogs::LABEL.width(&label.replace('&', ""));
    c.fill(Rect::new(r.x + 7, r.y, width + 4, 13), WHITE);
    dialogs::label(c, r.x + 9, r.y + 3, label);
}

fn radio(c: &mut Canvas, x: i32, y: i32, selected: bool) {
    for (row, half) in [1, 3, 4, 5, 5, 6, 6, 6, 5, 5, 4, 3, 1]
        .into_iter()
        .enumerate()
    {
        let cx = x + 6;
        let cy = y + row as i32;
        let inner = match row {
            0 | 12 => 0,
            1 | 11 => 2,
            _ => half,
        };
        c.line(cx - half, cy, cx - inner, cy, BLACK);
        c.line(cx + inner, cy, cx + half, cy, BLACK);
        if selected && (3..=9).contains(&row) {
            let radius = [1, 2, 3, 3, 3, 2, 1][row - 3];
            c.line(cx - radius, cy, cx + radius, cy, BLACK);
        }
    }
}

fn slider(c: &mut Canvas, bar: Bar) {
    // A dialog scrollbar is 20 high and the intrinsic OEM buttons 17.
    // Stretch the line-height alone using the original VGA brush masks.
    let mut strip = Canvas::new(bar.rect.w, 17);
    Bar {
        rect: Rect::new(0, 0, bar.rect.w, 17),
        ..bar
    }
    .draw(&mut strip, None);
    for row in 0..bar.rect.h {
        // The arrow buttons are stretched OEM bitmaps. The thumb uses
        // a fixed two-pixel shadow, independent of the scroll bar height.
        let source = (row * 17 + 8) / bar.rect.h;
        let thumb = if row >= bar.rect.h - 3 {
            17 + row - bar.rect.h
        } else {
            source.min(13)
        };
        for (x, w, sy) in [
            (0, 16, source),
            (16, bar.rect.w - 32, thumb),
            (bar.rect.w - 16, 16, source),
        ] {
            let start = (sy * bar.rect.w + x) as usize;
            c.blit(
                bar.rect.x + x,
                bar.rect.y + row,
                w,
                1,
                &strip.pixels[start..],
            );
        }
    }
}
