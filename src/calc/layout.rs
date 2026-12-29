//! VGA translation of WIN31/APPS/CALC/SCIMAIN.C (InitSciCalc, keys[]),
//! SCIDRAW.C (DrawTheStupidThing), SCIKEYS.C (GetKey) and CALC.DLG.
//! Original System-font dialog units convert by 8/4 and 16/8 pixels.
//! All rectangles below are client-local until the final draw.

use super::engine::{Button, Button::*, Engine, Op::*};
use crate::gdi::*;

const RED: Color = 0xff0000;
const BLUE: Color = 0x0000ff;
const MAGENTA: Color = 0xff00ff;

const BORDER: i32 = 6;
const SEP: i32 = 4;
const HIGH: i32 = 14;
const YV: i32 = 2;
const X_LEN: i32 = 482; // GetWindowRect width before switching modes
const XS_LEN: i32 = X_LEN * 13 / 24;

#[derive(Clone, Copy)]
struct Keycap {
    button: Button,
    label: &'static str,
    ink: Color,
    edge: Color,
}
const fn cap(button: Button, label: &'static str, ink: Color, edge: Color) -> Keycap {
    Keycap {
        button,
        label,
        ink,
        edge,
    }
}
const fn num(button: Button, label: &'static str) -> Keycap {
    cap(button, label, BLUE, BLUE)
}
const fn oper(button: Button, label: &'static str) -> Keycap {
    cap(button, label, BLACK, RED)
}
const fn fun(button: Button, label: &'static str) -> Keycap {
    cap(button, label, BLACK, TEAL)
}
const fn mem(button: Button, label: &'static str) -> Keycap {
    cap(button, label, MAGENTA, MAGENTA)
}
const fn stat(button: Button, label: &'static str) -> Keycap {
    cap(button, label, BLACK, BLUE)
}

// The key IDs in CALC.RC are ordered by column. The original type flags
// become a pair of fixed column-major arrays with a shared upper row.
const TOP: [Keycap; 3] = [
    cap(Clear, "C", RED, RED),
    cap(ClearEntry, "CE", RED, RED),
    cap(Back, "Back", RED, RED),
];
const MEM: [Keycap; 4] = [
    mem(ClearMemory, "MC"),
    mem(Recall, "MR"),
    mem(Store, "MS"),
    mem(AddMemory, "M+"),
];
const NUM1: [Keycap; 4] = [
    num(Digit(7), "7"),
    num(Digit(4), "4"),
    num(Digit(1), "1"),
    num(Digit(0), "0"),
];
const NUM2: [Keycap; 4] = [
    num(Digit(8), "8"),
    num(Digit(5), "5"),
    num(Digit(2), "2"),
    num(Sign, "+/-"),
];
const NUM3: [Keycap; 4] = [
    num(Digit(9), "9"),
    num(Digit(6), "6"),
    num(Digit(3), "3"),
    num(Point, "."),
];
const OPS: [Keycap; 4] = [
    oper(Binary(Div), "/"),
    oper(Binary(Mul), "*"),
    oper(Binary(Sub), "-"),
    oper(Binary(Add), "+"),
];
const STANDARD: [[Keycap; 4]; 6] = [
    MEM,
    NUM1,
    NUM2,
    NUM3,
    OPS,
    [
        fun(Sqrt, "sqrt"),
        fun(Percent, "%"),
        fun(Reciprocal, "1/x"),
        oper(Equals, "="),
    ],
];
const fn extend(c: [Keycap; 4], last: Keycap) -> [Keycap; 5] {
    [c[0], c[1], c[2], c[3], last]
}
const SCIENTIFIC: [[Keycap; 5]; 11] = [
    [
        stat(Statistics, "Sta"),
        stat(Average, "Ave"),
        stat(Sum, "Sum"),
        stat(Deviation, "s"),
        stat(Data, "Dat"),
    ],
    [
        fun(Exponential, "F-E"),
        fun(Dms, "dms"),
        fun(Sin, "sin"),
        fun(Cos, "cos"),
        fun(Tan, "tan"),
    ],
    [
        cap(Open, "(", BLACK, BLACK),
        fun(Exp, "Exp"),
        fun(Binary(Power), "x^y"),
        fun(Cube, "x^3"),
        fun(Square, "x^2"),
    ],
    [
        cap(Close, ")", BLACK, BLACK),
        fun(Ln, "ln"),
        fun(Log, "log"),
        fun(Factorial, "n!"),
        fun(Reciprocal, "1/x"),
    ],
    extend(MEM, num(Pi, "PI")),
    extend(NUM1, num(Digit(10), "A")),
    extend(NUM2, num(Digit(11), "B")),
    extend(NUM3, num(Digit(12), "C")),
    extend(OPS, num(Digit(13), "D")),
    [
        oper(Binary(Mod), "Mod"),
        oper(Binary(Or), "Or"),
        oper(Binary(Left), "Lsh"),
        oper(Equals, "="),
        num(Digit(14), "E"),
    ],
    [
        oper(Binary(And), "And"),
        oper(Binary(Xor), "Xor"),
        oper(Not, "Not"),
        oper(Int, "Int"),
        num(Digit(15), "F"),
    ],
];

struct Layout {
    width: i32,
    offset: i32,
    top: i32,
    first: i32,
    rows: i32,
    cols: i32,
}
impl Layout {
    // InitSciCalc: derive widths from the *outer* frame, not the client.
    fn new(scientific: bool) -> Self {
        let (cols, rows, len, top, first) = if scientific {
            (11, 5, X_LEN, 38, 54)
        } else {
            (6, 4, XS_LEN, 20, 36)
        };
        let usable = len - 2 * BORDER - (cols - 1) * SEP;
        Self {
            width: usable / cols,
            offset: usable % cols / 2,
            top: top * YV,
            first: first * YV,
            rows,
            cols,
        }
    }
    fn key(&self, col: i32, row: i32) -> (Rect, Keycap) {
        if row < 0 {
            let w = self.width * 4 / 3;
            return (
                Rect::new(BORDER + col * (w + SEP), self.top, w, HIGH * YV),
                TOP[col as usize],
            );
        }
        let item = if self.rows == 5 {
            SCIENTIFIC[col as usize][row as usize]
        } else {
            STANDARD[col as usize][row as usize]
        };
        (
            Rect::new(
                BORDER + self.offset + col * (self.width + SEP),
                self.first + (HIGH + SEP) * YV * row,
                self.width,
                HIGH * YV,
            ),
            item,
        )
    }
    // GetKey tests inclusively on both axes even though GDI's RoundRect
    // leaves right and bottom outside its outline.
    fn hit(&self, x: i32, y: i32) -> Option<Button> {
        let inside = |r: Rect| x >= r.x && x <= r.right() && y >= r.y && y <= r.bottom();
        if (self.top..=self.top + HIGH * YV).contains(&y) {
            for col in 0..3 {
                let (r, k) = self.key(col, -1);
                if inside(r) {
                    return Some(k.button);
                }
            }
            return None;
        }
        if y < self.first || x < BORDER + self.offset {
            return None;
        }
        let col = (x - BORDER - self.offset) / (self.width + SEP);
        let row = (y - self.first) / ((HIGH + SEP) * YV);
        if col >= self.cols || row >= self.rows {
            return None;
        }
        let (r, k) = self.key(col, row);
        inside(r).then_some(k.button)
    }
}

// Original dialog radio controls plus the Inv and Hyp controls, in DLUs.
const SELECTORS: [(Button, i32, i32, i32); 9] = [
    (Base(16), 8, 24, 28),
    (Base(10), 36, 24, 28),
    (Base(8), 64, 24, 28),
    (Base(2), 92, 24, 28),
    (Mode(0), 134, 24, 36),
    (Mode(1), 170, 24, 30),
    (Mode(2), 204, 24, 30),
    (Inverse, 92, 40, 30),
    (Hyperbolic, 130, 40, 30),
];

pub(super) fn hit(scientific: bool, x: i32, y: i32) -> Option<Button> {
    if scientific {
        for (key, u, v, w) in SELECTORS {
            if Rect::new(2 * u, 2 * v, 2 * w, 20).contains(x, y) {
                return Some(key);
            }
        }
    }
    Layout::new(scientific).hit(x, y)
}

// The original Windows 3.1 VGA RoundRect(...,10,20) produces these specific
// scanline insets. Mirror vertically and horizontally to avoid floating-point
// edge differences at this tiny radius.
fn draw_key(c: &mut Canvas, r: Rect, k: Keycap, pressed: bool) {
    let edge = if pressed { k.edge ^ WHITE } else { k.edge };
    let fill = if pressed { BLACK } else { WHITE };
    for y in 0..r.h {
        let inset = match y.min(r.h - 1 - y) {
            0 => 4,
            1 => 3,
            2 => 2,
            3..=5 => 1,
            _ => 0,
        };
        let x0 = r.x + inset;
        let x1 = r.right() - inset - 1;
        if y == 0 || y == r.h - 1 {
            c.line(x0, r.y + y, x1, r.y + y, edge)
        } else {
            c.line(x0 + 1, r.y + y, x1 - 1, r.y + y, fill);
            c.pixel(x0, r.y + y, edge);
            c.pixel(x1, r.y + y, edge);
        }
    }
    c.center(
        r,
        k.label,
        Font::System,
        if pressed { k.ink ^ WHITE } else { k.ink },
    );
}

fn selectors(c: &mut Canvas, r: Rect, e: &Engine) {
    for (key, u, v, _) in SELECTORS {
        let x = r.x + 2 * u;
        let y = r.y + 2 * v;
        let (label, checked) = match key {
            Base(n) => (
                match n {
                    16 => "Hex",
                    10 => "Dec",
                    8 => "Oct",
                    _ => "Bin",
                },
                e.base == n,
            ),
            Mode(n) => (
                if e.base == 10 {
                    ["Deg", "Rad", "Grad"]
                } else {
                    ["Dword", "Word", "Byte"]
                }[n as usize],
                e.mode() == n,
            ),
            Inverse => ("Inv", e.inverse),
            Hyperbolic => ("Hyp", e.hyperbolic),
            _ => continue,
        };
        if matches!(key, Base(_) | Mode(_)) {
            // Standard VGA 13×13 radio bitmap, including the joined
            // two-pixel corner steps and the central seven-dot diameter.
            for (dy, mask) in [
                0x00e0, 0x0318, 0x0404, 0x0802, 0x0802, 0x1001, 0x1001, 0x1001, 0x0802, 0x0802,
                0x0404, 0x0318, 0x00e0,
            ]
            .iter()
            .enumerate()
            {
                let center = if checked {
                    match dy {
                        3 | 9 => 0x00e0,
                        4 | 8 => 0x01f0,
                        5..=7 => 0x03f8,
                        _ => 0,
                    }
                } else {
                    0
                };
                for dx in 0..13 {
                    if (mask | center) & (1 << dx) != 0 {
                        c.pixel(x + dx, y + 3 + dy as i32, BLACK)
                    }
                }
            }
        } else {
            c.frame(Rect::new(x, y + 3, 13, 13), BLACK);
            if checked {
                c.line(x + 1, y + 4, x + 11, y + 14, BLACK);
                c.line(x + 11, y + 4, x + 1, y + 14, BLACK);
            }
        }
        c.text(x + 18, y + 3, label, Font::System, BLACK);
        if e.error.is_some() {
            // EnableToggles(FALSE) paints disabled labels with GrayString.
            for yy in y + 3..y + 19 {
                for xx in x + 18..x + 18 + Font::System.width(label) {
                    if (xx + yy) & 1 == 0 {
                        c.pixel(xx, yy, WHITE)
                    }
                }
            }
        }
    }
}

pub(super) fn draw(c: &mut Canvas, r: Rect, e: &Engine, pressed: Option<Button>) {
    c.fill(r, WHITE);
    let at = |x, y, w, h| Rect::new(r.x + x * 2, r.y + y * 2, w * 2, h * 2);
    let (readout, mem) = if e.scientific {
        for (x, y, w, h) in [
            (130, 22, 105, 14),
            (4, 22, 120, 14),
            (87, 38, 77, 14),
            (168, 38, 19, 14),
            (194, 38, 15, 14),
            (216, 38, 19, 14),
            (94, 4, 141, 13),
        ] {
            c.frame(at(x, y, w, h), BLACK);
        }
        selectors(c, r, e);
        if e.depth() != 0 {
            c.text(
                r.x + 436,
                r.y + 82,
                &format!("(={}", e.depth()),
                Font::System,
                BLACK,
            );
        }
        if e.stats_open {
            c.text(r.x + 340, r.y + 82, "stat", Font::System, BLACK);
        }
        (at(100, 6, 128, 8), at(196, 41, 12, 9))
    } else {
        c.frame(at(96, 21, 20, 13), BLACK);
        c.frame(at(22, 4, 100, 13), BLACK);
        (at(25, 6, 93, 8), at(100, 24, 11, 9))
    };
    if e.memory != 0. {
        c.text(mem.x, mem.y, " M", Font::System, BLACK)
    }
    let text = e.display();
    let font = if Font::System.width(&text) > readout.w {
        Font::Normal
    } else {
        Font::System
    };
    c.push_clip(readout);
    c.text(
        readout.right() - font.width(&text),
        readout.y + (16 - font.height()) / 2,
        &text,
        font,
        BLACK,
    );
    c.pop_clip();
    let layout = Layout::new(e.scientific);
    for row in -1..layout.rows {
        for col in 0..if row < 0 { 3 } else { layout.cols } {
            let (rect, k) = layout.key(col, row);
            draw_key(c, rect.offset(r.x, r.y), k, Some(k.button) == pressed);
        }
    }
}
