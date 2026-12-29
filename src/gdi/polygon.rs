//! CORE/GDI/POLYHELP.C SetupDDA and POLYSCAN.ASM PolyScanConvert.
//! Each nonhorizontal wall contributes an X at the current scanline.
//! The alternate fill rule pairs consecutive intersections.

use super::{Canvas, Color};

struct Wall {
    x: i32,
    top: i32,
    bottom: i32,
    dx: i64,
}

impl Wall {
    /// Closed form of the two integer error recurrences in DoTheDDAThing.
    /// Evaluation at the clipped row preserves the original error phase.
    fn x_at(&self, y: i32) -> i32 {
        let dy = i128::from(self.bottom) - i128::from(self.top);
        let dx = i128::from(self.dx.abs());
        let n = i128::from(y) - i128::from(self.top);
        let offset = if dx <= dy {
            (2 * n * dx + dy - i128::from(self.dx < 0)) / (2 * dy)
        } else if n == 0 {
            0
        } else {
            ((2 * n + 1) * dx - 1) / (2 * dy)
        };
        (i128::from(self.x) + offset * i128::from(self.dx.signum())) as i32
    }
}

impl Canvas {
    pub fn fill_polygon(&mut self, points: &[(i32, i32)], color: Color) {
        let clip = self.clip;
        if points.len() < 3 || clip.is_empty() {
            return;
        }
        let mut walls = Vec::new();
        for (&a, &b) in points.iter().zip(points.iter().cycle().skip(1)) {
            let ((x, top), (end, bottom)) = if a.1 <= b.1 { (a, b) } else { (b, a) };
            if top < bottom && bottom > clip.y && top < clip.bottom() {
                walls.push(Wall {
                    x,
                    top,
                    bottom,
                    dx: i64::from(end) - i64::from(x),
                });
            }
        }
        if walls.is_empty() {
            return;
        }
        walls.sort_unstable_by_key(|w| w.top);
        let mut pending = walls.as_slice();
        let mut y = clip.y.max(pending[0].top);
        let mut active = Vec::<&Wall>::new();
        let mut xs = Vec::new();
        while y < clip.bottom() {
            active.retain(|w| w.bottom > y);
            if active.is_empty() {
                let Some(next) = pending.first() else {
                    break;
                };
                y = y.max(next.top);
            }
            while let Some(wall) = pending.first()
                && wall.top <= y
            {
                active.push(wall);
                pending = &pending[1..];
            }
            xs.clear();
            xs.extend(active.iter().map(|w| w.x_at(y)));
            xs.sort_unstable();
            for pair in xs.chunks_exact(2) {
                let left = pair[0].max(clip.x);
                let right = pair[1].min(clip.right());
                if left < right {
                    let start = self.index(left, y);
                    self.pixels[start..start + (right - left) as usize].fill(color);
                }
            }
            y += 1;
        }
    }
}
