//! Integer raster operations for Paintbrush. All pixel coordinates are in the
//! image, independent of scroll position, backing scale and magnification.
use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Tip {
    Square,
    Round,
    Slash,
    Backslash,
    Horizontal,
    Vertical,
}

#[derive(Clone, Copy)]
pub(super) struct Pen {
    pub ink: Color,
    pub paper: Color,
    pub width: i32,
    pub tip: Tip,
}

pub(super) fn bounds(a: Pt, b: Pt) -> Rect {
    Rect::new(
        a.0.min(b.0),
        a.1.min(b.1),
        (b.0 - a.0).abs() + 1,
        (b.1 - a.1).abs() + 1,
    )
}

pub(super) fn color_at(c: &Canvas, p: Pt) -> Color {
    c.pixels[(p.1 * c.w + p.0) as usize]
}

fn through(a: Pt, b: Pt, mut visit: impl FnMut(Pt)) {
    let (mut x, mut y) = a;
    let dx = (b.0 - x).abs();
    let dy = -(b.1 - y).abs();
    let mut e = dx + dy;
    while {
        visit((x, y));
        (x, y) != b
    } {
        let twice = 2 * e;
        if twice >= dy {
            e += dy;
            x += (b.0 - x).signum();
        }
        if twice <= dx {
            e += dx;
            y += (b.1 - y).signum();
        }
    }
}

fn stamp(c: &mut Canvas, p: Pt, pen: Pen) {
    let w = pen.width;
    let x = p.0 - w / 2;
    let y = p.1 - w / 2;
    match pen.tip {
        Tip::Square => c.fill(Rect::new(x, y, w, w), pen.ink),
        Tip::Round => c.ellipse(Rect::new(x, y, w, w), None, Some(pen.ink)),
        Tip::Horizontal => c.fill(Rect::new(x, y, w, 1), pen.ink),
        Tip::Vertical => c.fill(Rect::new(x, y, 1, w), pen.ink),
        Tip::Slash => c.line(x, y + w - 1, x + w - 1, y, pen.ink),
        Tip::Backslash => c.line(x, y, x + w - 1, y + w - 1, pen.ink),
    }
}

fn line(c: &mut Canvas, a: Pt, b: Pt, pen: Pen) {
    if pen.width == 1 {
        c.line(a.0, a.1, b.0, b.1, pen.ink);
    } else {
        through(a, b, |p| stamp(c, p, pen));
    }
}

/// PTOOLS.C ConstrainBrush holds the direction of the first unequal
/// movement until SHIFT is released (ties leave the direction unlocked).
pub(super) fn constrain_brush(a: Pt, mut b: Pt, shift: bool, axis: &mut Option<bool>) -> Pt {
    if !shift {
        *axis = None;
        return b;
    }
    let dx = (b.0 - a.0).abs();
    let dy = (b.1 - a.1).abs();
    if axis.is_none() && dx != dy {
        *axis = Some(dx > dy);
    }
    match axis {
        Some(true) => b.1 = a.1,
        Some(false) => b.0 = a.0,
        None => {}
    }
    b
}

/// LINEDP.C DrawLine, POLYDP.C DrawPoly and PTOOLS.C ConstrainRect
/// specialized to the square pixels of the VGA display.
pub(super) fn constrain(a: Pt, b: Pt, shift: bool, is_line: bool) -> Pt {
    if !shift {
        return b;
    }
    let dx = (b.0 - a.0).abs();
    let dy = (b.1 - a.1).abs();
    if is_line && 2 * dy < dx {
        return (b.0, a.1);
    }
    if is_line && 2 * dx < dy {
        return (a.0, b.1);
    }
    if dy < dx {
        (b.0, a.1 + if b.1 < a.1 { -dx } else { dx })
    } else {
        (a.0 + if b.0 < a.0 { -dy } else { dy }, b.1)
    }
}

/// POLYTO.C PolyTo sweeps an axis-aligned brush between two points with
/// six vertices. The interchangeable endpoints preserve the winding order.
fn poly_to(c: &mut Canvas, a: Pt, b: Pt, w: i32, h: i32, ink: Color) {
    let (ax, bx, cx, dx) = if b.0 > a.0 {
        (a.0, b.0, b.0 + w, a.0 + w)
    } else {
        (a.0 + w, b.0 + w, b.0, a.0)
    };
    let (ay, by, cy, dy) = if b.1 > a.1 {
        (a.1, a.1 + h, b.1 + h, b.1)
    } else {
        (a.1 + h, a.1, b.1, b.1 + h)
    };
    c.fill_polygon(
        &[(ax, ay), (ax, by), (bx, cy), (cx, cy), (cx, dy), (dx, ay)],
        ink,
    );
}

/// BRUSHDP.C BrushDP, ERASERDP.C EraserDP, COLERADP.C ColEraDP and
/// AIRBRUDP.C AirBruDP. GETASPCT.C returns equal sides on the VGA device.
pub(super) fn freehand(c: &mut Canvas, a: Pt, b: Pt, tool: Tool, pen: Pen) {
    match tool {
        Tool::ColorEraser | Tool::Eraser => {
            let width = (pen.width + 1) * 4;
            let origin = |(x, y): Pt| (x - width / 2, y - width / 2);
            if tool == Tool::Eraser {
                poly_to(c, origin(a), origin(b), width, width, pen.paper);
            } else {
                through(a, b, |p| {
                    let (x, y) = origin(p);
                    let r = Rect::new(x, y, width, width).intersect(Rect::new(0, 0, c.w, c.h));
                    for row in r.y..r.bottom() {
                        for col in r.x..r.right() {
                            let val = &mut c.pixels[(row * c.w + col) as usize];
                            if *val == pen.ink {
                                *val = pen.paper;
                            }
                        }
                    }
                });
            }
        }
        Tool::Airbrush => {
            // GDI's monochrome DKGRAY_BRUSH on an elliptical mask, copied
            // through DSPDxax. The spray pattern is fixed, not random.
            let d = (pen.width + 1) * 3;
            for y in 0..d {
                for x in 0..d {
                    if (y & 1) == 0
                        && (x + y) % 4 == 0
                        && (2 * x + 1 - d).pow(2) + (2 * y + 1 - d).pow(2) <= d * d
                    {
                        c.pixel(b.0 + x - d / 2, b.1 + y - d / 2, pen.ink);
                    }
                }
            }
        }
        _ => match pen.tip {
            Tip::Square => poly_to(c, a, b, pen.width, pen.width, pen.ink),
            Tip::Horizontal => poly_to(c, a, b, pen.width, 1, pen.ink),
            Tip::Vertical => poly_to(c, a, b, 1, pen.width, pen.ink),
            _ => {
                let w = pen.width + 1;
                let center = |(x, y): Pt| (x + w / 2, y + w / 2);
                line(c, center(a), center(b), Pen { width: w, ..pen });
            }
        },
    }
}

/// ROLLERDP.C RollerDP issues PBExtFloodFill in FLOODFILLSURFACE mode.
/// Iterative scan-line fill avoids recursion on large regions. A run is
/// enqueued only at the first matching pixel in each adjacent span.
pub(super) fn flood(c: &mut Canvas, p: Pt, color: Color) {
    let from = color_at(c, p);
    if from == color {
        return;
    }
    let mut seeds = vec![p];
    while let Some((x, y)) = seeds.pop() {
        if color_at(c, (x, y)) != from {
            continue;
        }
        let mut left = x;
        while left > 0 && color_at(c, (left - 1, y)) == from {
            left -= 1;
        }
        let mut right = x;
        while right + 1 < c.w && color_at(c, (right + 1, y)) == from {
            right += 1;
        }
        c.fill(Rect::new(left, y, right - left + 1, 1), color);
        for row in [y - 1, y + 1] {
            if row < 0 || row >= c.h {
                continue;
            }
            let mut in_run = false;
            for col in left..=right {
                let matches = color_at(c, (col, row)) == from;
                if matches && !in_run {
                    seeds.push((col, row));
                }
                in_run = matches;
            }
        }
    }
}

fn oval(c: &mut Canvas, r: Rect, rounded: bool, pen: Pen, filled: bool) {
    let edge = Some((if filled { pen.paper } else { pen.ink }, pen.width));
    let face = filled.then_some(pen.ink);
    if rounded {
        // RNDRCTDP.C DrawRndRct passes GetAspct(-ROUNDmax) directly.
        c.round_rect(r, 30, 30, edge, face);
    } else {
        c.ellipse(r, edge, face);
    }
}

/// RECTDP.C RectDP, RNDRCTDP.C DrawRndRct, OVALDP.C OvalDP use an
/// inside-frame pen and the background as outline for filled objects.
pub(super) fn shape(c: &mut Canvas, a: Pt, b: Pt, tool: Tool, mut pen: Pen) {
    let r = Rect::new(
        a.0.min(b.0),
        a.1.min(b.1),
        (a.0 - b.0).abs().max(1),
        (a.1 - b.1).abs().max(1),
    );
    pen.tip = Tip::Square;
    match tool {
        Tool::Rectangle | Tool::FilledRectangle => {
            let filled = tool == Tool::FilledRectangle;
            let border = if filled { pen.paper } else { pen.ink };
            for inset in 0..pen.width {
                let frame = r.inset(inset);
                if frame.is_empty() {
                    break;
                }
                c.frame(frame, border);
            }
            if filled {
                c.fill(r.inset(pen.width), pen.ink);
            }
        }
        Tool::Rounded | Tool::FilledRounded | Tool::Ellipse | Tool::FilledEllipse => {
            oval(
                c,
                r,
                matches!(tool, Tool::Rounded | Tool::FilledRounded),
                pen,
                matches!(tool, Tool::FilledEllipse | Tool::FilledRounded),
            );
        }
        _ => line(c, a, b, pen),
    }
}

/// CURVEDP.C Curve and DrawCurve. Intermediate control points precede
/// the final endpoint. Preserve the original segment count and integer
/// division, widening products to i64 for large native pictures.
pub(super) fn curve(c: &mut Canvas, knots: &[Pt], mut pen: Pen) {
    pen.tip = Tip::Square;
    if knots.len() == 2 {
        line(c, knots[0], knots[1], pen);
        return;
    }
    let length = knots[..3]
        .windows(2)
        .map(|p| (p[1].0 - p[0].0).abs() + (p[1].1 - p[0].1).abs())
        .sum::<i32>();
    let segs = (length as i64 / 20).max(5);
    let mut prev = knots[0];
    for t in 1..=segs {
        let s = segs - t;
        let coord = |get: fn(Pt) -> i32| {
            let a = |i: usize| get(knots[i]) as i64;
            if knots.len() == 3 {
                ((a(0) * s * s + 2 * a(1) * s * t + a(2) * t * t) / (segs * segs)) as i32
            } else {
                ((a(0) * s * s * s
                    + 3 * a(1) * s * s * t
                    + 3 * a(2) * s * t * t
                    + a(3) * t * t * t)
                    / (segs * segs * segs)) as i32
            }
        };
        let p = (coord(|a| a.0), coord(|a| a.1));
        line(c, prev, p, pen);
        prev = p;
    }
}

/// POLYDP.C PolyDP uses the same inside-frame color roles as RectDP.
pub(super) fn polygon(c: &mut Canvas, points: &[Pt], mut pen: Pen, filled: bool, closed: bool) {
    if points.len() < 2 {
        return;
    }
    pen.tip = Tip::Square;
    if filled && points.len() >= 3 {
        c.fill_polygon(points, pen.ink);
        pen.ink = pen.paper;
    }
    for pair in points.windows(2) {
        line(c, pair[0], pair[1], pen);
    }
    if closed && points.len() >= 3 {
        line(c, *points.last().unwrap(), points[0], pen);
    }
}

#[derive(Clone, Debug)]
pub(super) struct Selection {
    pub area: Rect,
    mask: Option<Vec<bool>>,
}

impl Selection {
    pub fn rectangle(area: Rect) -> Self {
        Self { area, mask: None }
    }

    pub fn lasso(vertices: &[Pt]) -> Option<Self> {
        if vertices.len() < 3 {
            return None;
        }
        let left = vertices.iter().map(|p| p.0).min()?;
        let top = vertices.iter().map(|p| p.1).min()?;
        let right = vertices.iter().map(|p| p.0).max()?;
        let bottom = vertices.iter().map(|p| p.1).max()?;
        let area = bounds((left, top), (right, bottom));
        let mut mask = Canvas::new(area.w, area.h);
        let relative: Vec<_> = vertices.iter().map(|p| (p.0 - left, p.1 - top)).collect();
        polygon(
            &mut mask,
            &relative,
            Pen {
                ink: WHITE,
                paper: WHITE,
                width: 1,
                tip: Tip::Square,
            },
            true,
            true,
        );
        Some(Self {
            area,
            mask: Some(mask.pixels.into_iter().map(|c| c == WHITE).collect()),
        })
    }

    pub fn contains(&self, p: Pt) -> bool {
        self.area.contains(p.0, p.1)
            && self
                .mask
                .as_ref()
                .is_none_or(|m| m[((p.1 - self.area.y) * self.area.w + p.0 - self.area.x) as usize])
    }

    pub fn capture(&self, c: &Canvas) -> Canvas {
        let mut out = Canvas::new(self.area.w, self.area.h);
        for y in 0..out.h {
            for x in 0..out.w {
                let p = (self.area.x + x, self.area.y + y);
                out.pixel(
                    x,
                    y,
                    if self.contains(p) {
                        color_at(c, p)
                    } else {
                        TRANSPARENT
                    },
                );
            }
        }
        out
    }

    pub fn transform(&self, c: &mut Canvas, f: impl Fn(Color) -> Color) {
        for row in self.area.y..self.area.bottom() {
            for col in self.area.x..self.area.right() {
                if self.contains((col, row)) {
                    let index = (row * c.w + col) as usize;
                    c.pixels[index] = f(c.pixels[index]);
                }
            }
        }
    }

    pub fn from_stamp(stamp: &Canvas, x: i32, y: i32, w: i32, h: i32) -> Self {
        let area = Rect::new(x, y, stamp.w, stamp.h).intersect(Rect::new(0, 0, w, h));
        let mut mask = None;
        if stamp.pixels.contains(&TRANSPARENT) {
            let mut values = Vec::new();
            for row in 0..area.h {
                for col in 0..area.w {
                    values.push(color_at(stamp, (col, row)) != TRANSPARENT);
                }
            }
            mask = Some(values);
        }
        Self { area, mask }
    }
}
