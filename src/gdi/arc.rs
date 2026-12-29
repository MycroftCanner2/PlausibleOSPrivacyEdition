//! CORE/GDI/ARC.ASM DrawArc, ARCDDA1.C GenerateFull, ARCDDA2.ASM
//! SetupEllipse, and WIDELINE.C WideArc. Work in integer pixel positions.
//! The outside rectangle is exclusive. The polygon vertices are inclusive.

use super::{Canvas, Color, Rect};

type Point = (i32, i32);

/// ARCDDA2.ASM AddPoint coalesces consecutive horizontal, vertical and
/// diagonal steps. The quarter trace always moves towards the upper left.
fn add_point(points: &mut Vec<Point>, x: i32, y: i32) {
    let n = points.len();
    if n >= 2 {
        let (px, py) = points[n - 1];
        let (qx, qy) = points[n - 2];
        if (px == x) == (qx == px) && (py == y) == (qy == py) {
            points[n - 1] = (x, y);
            return;
        }
    }
    points.push((x, y));
}

/// The Win16 code represents signed double longs as four words. Native
/// i64 implements the same arithmetic shifts and midpoint decisions.
fn setup_ellipse(b: i32, a: i32) -> Vec<Point> {
    let aa = i64::from(a).pow(2);
    let bb = i64::from(b).pow(2);
    let mut x = b;
    let mut y = 0;
    let mut dx = 0;
    let mut dy = 2 * aa * i64::from(b);
    let mut d = aa / 4 + bb - aa * i64::from(b);
    let mut points = Vec::new();
    loop {
        add_point(&mut points, x, y);
        if d >= 0 {
            x -= 1;
            dy -= 2 * aa;
            d -= dy;
        }
        y += 1;
        dx += 2 * bb;
        d += dx + bb;
        if dx >= dy {
            break;
        }
    }
    let transition = (aa - bb) + ((aa - bb) >> 1);
    d += (transition - dx - dy) >> 1;
    // Avoid repeating a point at the 45-degree transition.
    let mut skip = d >= 0 && points.last().is_some_and(|p| p.0 == x);
    while x >= 0 {
        if !skip {
            add_point(&mut points, x, y);
            if d < 0 {
                y += 1;
                dx += 2 * bb;
                d += dx;
            }
        }
        skip = false;
        x -= 1;
        dy -= 2 * aa;
        d += aa - dy;
    }
    points
}

/// GenerateFull mirrors one quadrant, suppressing duplicate endpoints on
/// integer centers. A RoundRect adds the straight lengths to each offset.
fn generate(r: Rect, width: i32, height: i32) -> Vec<Point> {
    if r.w < 2 || r.h < 2 {
        return Vec::new();
    }
    let cx = width / 2;
    let cy = height / 2;
    let left = r.x + cx;
    let right = r.right() - 1 - cx;
    let top = r.y + cy;
    let bottom = r.bottom() - 1 - cy;
    if cx == 0 || cy == 0 {
        return corners(r, 1);
    }
    let mut points = if cx >= cy {
        setup_ellipse(cx, cy)
    } else {
        let mut quarter = setup_ellipse(cy, cx);
        quarter.reverse();
        for point in &mut quarter {
            *point = (point.1, point.0);
        }
        quarter
    };
    for (x, y) in &mut points {
        *x += right;
        *y = top - *y;
    }
    for i in (0..points.len() - usize::from(left == right)).rev() {
        let (x, y) = points[i];
        points.push((left - (x - right), y));
    }
    let skip = usize::from(top == bottom);
    for i in (skip..points.len() - skip).rev() {
        let (x, y) = points[i];
        points.push((x, bottom + (top - y)));
    }
    points
}

fn corners(r: Rect, inset: i32) -> Vec<Point> {
    let right = r.right() - inset;
    let bottom = r.bottom() - inset;
    vec![(right, r.y), (r.x, r.y), (r.x, bottom), (right, bottom)]
}

/// WIDELINE.C MessWithEllipse compensates for the scan converter excluding
/// right and bottom endpoints when an inside-frame pen becomes two polygons.
fn inside_frame(points: &mut Vec<Point>) {
    let n = points.len();
    if n < 4 {
        return;
    }
    let mut i = 1;
    points[0].0 += 1;
    while i < n && points[i].1 <= points[i - 1].1 {
        points[i].0 += 1;
        i += 1;
    }
    points[i - 1].0 -= 1;
    while i < n && points[i].0 <= points[i - 1].0 {
        i += 1;
    }
    i -= 1;
    // Very narrow ellipses can lack a horizontal segment here. Win16
    // compared the final Y against a word beyond the generated table,
    // making the result depend on the previous allocation. Treat the
    // missing segment as end-of-table deterministically.
    while i < n && (i + 1 == n || points[i].1 != points[i + 1].1) {
        i += 1;
    }
    let sixth = i;
    let eighth = (n + n / 2).saturating_sub(sixth).min(n);
    points.resize(n + 2, (0, 0));
    points.copy_within(eighth - 1..n, eighth + 1);
    if eighth > sixth {
        points.copy_within(sixth..eighth, sixth + 1);
    }
    i = sixth + 1;
    while i < eighth && points[i].1 <= points[i + 1].1 {
        points[i].1 += 1;
        points[i].0 += 1;
        i += 1;
    }
    for (j, (x, y)) in points.iter_mut().enumerate().skip(i) {
        if j < eighth {
            *y += 1;
        } else {
            *x += 1;
        }
    }
}

impl Canvas {
    /// Win16 Ellipse using a PS_INSIDEFRAME pen or a null pen.
    pub fn ellipse(&mut self, area: Rect, pen: Option<(Color, i32)>, brush: Option<Color>) {
        let r = area.ordered();
        self.draw_arc_shape(r, r.w - 1, r.h - 1, pen, brush);
    }

    pub fn round_rect(
        &mut self,
        area: Rect,
        cw: i32,
        ch: i32,
        pen: Option<(Color, i32)>,
        brush: Option<Color>,
    ) {
        let r = area.ordered();
        let width = cw.saturating_abs().min(r.w - 1);
        let height = ch.saturating_abs().min(r.h - 1);
        if r.intersect(self.clip).is_empty() {
            return;
        }
        if (r.w == 1 || r.h == 1) && cw != 0 && ch != 0 {
            if let Some((color, n)) = pen
                && n <= 1
                && (r.w > 1 || r.h > 1)
            {
                self.fill(r, color);
            }
            return;
        }
        if width == 0 || height == 0 {
            let count = pen.map_or(0, |(_, w)| w.max(1));
            if let Some(ink) = brush {
                self.fill(r.inset(count), ink);
            }
            if let Some((ink, _)) = pen {
                let x = count.min(r.w);
                let y = count.min(r.h);
                self.fill(Rect::new(r.x, r.y, r.w, y), ink);
                self.fill(Rect::new(r.x, r.bottom() - y, r.w, y), ink);
                self.fill(Rect::new(r.x, r.y, x, r.h), ink);
                self.fill(Rect::new(r.right() - x, r.y, x, r.h), ink);
            }
            return;
        }
        self.draw_arc_shape(r, width, height, pen, brush);
    }

    fn draw_arc_shape(
        &mut self,
        r: Rect,
        width: i32,
        height: i32,
        pen: Option<(Color, i32)>,
        brush: Option<Color>,
    ) {
        if r.intersect(self.clip).is_empty() || (brush.is_none() && pen.is_none()) {
            return;
        }
        // The Win16 point table and DDA use signed 16-bit device extents.
        if width > i32::from(i16::MAX) || height > i32::from(i16::MAX) {
            return;
        }
        let mut outside = generate(r, width, height);
        if outside.is_empty() {
            return;
        }
        if let Some((ink, size)) = pen
            && size > 1
        {
            let inside = r.inset(size);
            let mut hole = if inside.is_empty() {
                Vec::new()
            } else if width / 2 < size || height / 2 < size {
                corners(inside, 0)
            } else {
                let mut p = generate(inside, width - size * 2, height - size * 2);
                inside_frame(&mut p);
                p
            };
            inside_frame(&mut outside);
            if let Some(color) = brush {
                self.fill_polygon(&hole, color);
            }
            if !hole.is_empty() {
                hole.push(hole[0]);
                outside.push(outside[0]);
                outside.extend(hole);
            }
            self.fill_polygon(&outside, ink);
        } else {
            if let Some(color) = brush {
                self.fill_polygon(&outside, color);
            }
            if let Some((color, _)) = pen {
                outside.push(outside[0]);
                self.polyline(&outside, color);
            }
        }
    }
}
