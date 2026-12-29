//! Single-pixel solid pen paths. CORE/GDI/LINEDDA.ASM InnerLineDDA and
//! DRIVERS/DISPLAY/4PLANE/{CLIP.INC,POLYLINE.ASM} track the same error
//! with different representations. Use widened arithmetic for host coords.

use super::{Canvas, Color};

impl Canvas {
    /// UI convenience for closed intervals. Win16 LineTo omits its last
    /// pixel, so on a closed interval we set that pixel explicitly.
    pub fn line(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, color: Color) {
        self.line_to(x0, y0, x1, y1, color);
        self.pixel(x1, y1, color);
    }

    /// The final pixel belongs to the next segment, including on reversal.
    pub fn line_to(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, color: Color) {
        let clip = self.clip;
        if clip.is_empty() || (x0, y0) == (x1, y1) {
            return;
        }
        // The two special solid runs in POLYLINE.ASM use no DDA.
        if y0 == y1 {
            if y0 < clip.y || y0 >= clip.bottom() {
                return;
            }
            let (a, b) = if x0 < x1 { (x0, x1 - 1) } else { (x1 + 1, x0) };
            let left = a.max(clip.x);
            let right = b.min(clip.right() - 1);
            if left <= right {
                let i = self.index(left, y0);
                self.pixels[i..=i + (right - left) as usize].fill(color);
            }
            return;
        }
        if x0 == x1 {
            if x0 < clip.x || x0 >= clip.right() {
                return;
            }
            let (a, b) = if y0 < y1 { (y0, y1 - 1) } else { (y1 + 1, y0) };
            for y in a.max(clip.y)..=b.min(clip.bottom() - 1) {
                let i = self.index(x0, y);
                self.pixels[i] = color;
            }
            return;
        }
        // CLIP.INC / Clip_Line maps each octant into a left-to-right
        // positive slope. Reflect Y and exchange axes for steep lines.
        let swapped = x0 > x1;
        let ((x, y), (ex, ey)) = if swapped {
            ((x1, y1), (x0, y0))
        } else {
            ((x0, y0), (x1, y1))
        };
        let flipped = ey < y;
        let dx = u64::from(ex.abs_diff(x));
        let dy = u64::from(ey.abs_diff(y));
        let steep = dy > dx;
        let (major, minor) = if steep { (dy, dx) } else { (dx, dy) };
        let x_range = (
            i64::from(clip.x) - i64::from(x),
            i64::from(clip.right()) - i64::from(x),
        );
        let y_range = if flipped {
            // Negating [a,b) on an integer grid produces [1-b,1-a).
            (
                i64::from(y) + 1 - i64::from(clip.bottom()),
                i64::from(y) + 1 - i64::from(clip.y),
            )
        } else {
            (
                i64::from(clip.y) - i64::from(y),
                i64::from(clip.bottom()) - i64::from(y),
            )
        };
        let ((start, end), (low, high)) = if steep {
            (y_range, x_range)
        } else {
            (x_range, y_range)
        };
        if end <= 0 || high <= 0 || low > minor as i64 || start > major as i64 {
            return;
        }
        // Compute the first major-axis pixel whose minor coordinate reaches
        // a clip edge. The one-bit bias resolves exact halves consistently
        // when a segment is drawn in reverse.
        let bias = (major - 1 + u64::from(flipped)) / 2;
        let entry = |edge: i64| -> u64 {
            if edge <= 0 {
                0
            } else if edge > minor as i64 {
                major + 1
            } else {
                (edge as u64 * major - bias).div_ceil(minor)
            }
        };
        let first = (start.max(0) as u64)
            .max(entry(low))
            .max(u64::from(swapped));
        let limit = (end as u64)
            .min(entry(high))
            .min(major + u64::from(swapped));
        if first >= limit {
            return;
        }

        // InnerLineDDA's incremental recurrence starts at the first visible
        // point with the original phase. No stepping through clipped pixels.
        let numerator = first * minor + bias;
        let mut side = numerator / major;
        let mut err = numerator % major;
        for axial in first..limit {
            let (ix, iy) = if steep { (side, axial) } else { (axial, side) };
            let px = (i64::from(x) + ix as i64) as i32;
            let py = (i64::from(y) + if flipped { -(iy as i64) } else { iy as i64 }) as i32;
            debug_assert!(clip.contains(px, py));
            let i = self.index(px, py);
            self.pixels[i] = color;
            err += minor;
            if err >= major {
                side += 1;
                err -= major;
            }
        }
    }

    pub fn polyline(&mut self, points: &[(i32, i32)], color: Color) {
        for segment in points.windows(2) {
            let ((x0, y0), (x1, y1)) = (segment[0], segment[1]);
            self.line_to(x0, y0, x1, y1, color);
        }
    }

    /// CORE/GDI/RECT.C RectangleBody, raster branch for a solid or hollow
    /// brush and a 1px or null pen. The half-open edges place the final
    /// pen path one pixel inside the bottom/right coordinates.
    pub fn rectangle(&mut self, area: super::Rect, pen: Option<Color>, brush: Option<Color>) {
        let r = area.ordered();
        if r.intersect(self.clip).is_empty() {
            return;
        }
        if let Some(color) = brush {
            self.fill(r.inset(i32::from(pen.is_some())), color);
        }
        if let Some(color) = pen {
            if r.w == 1 || r.h == 1 {
                self.fill(r, color);
                return;
            }
            let (right, bottom) = (r.right() - 1, r.bottom() - 1);
            self.polyline(
                &[
                    (r.x, r.y),
                    (right, r.y),
                    (right, bottom),
                    (r.x, bottom),
                    (r.x, r.y),
                ],
                color,
            );
        }
    }
}
