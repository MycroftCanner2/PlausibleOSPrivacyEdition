//! NEWPICK.C, SHRGRODP.C, TILTDP.C and TILTBLT.C.
//! Shrink + Grow and Tilt replace the active drawing procedure until the
//! command is unchecked. Their source is the current rectangular or masked pick.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Pick {
    Normal,
    Scale,
    Tilt,
}

impl Pick {
    /// NEWPICK.C DrawShrGroRect uses the longer side of the original
    /// pick to preserve the aspect ratio while the user holds Shift.
    pub fn edge(self, a: Pt, b: Pt, source: Rect, shift: bool) -> Pt {
        if self == Self::Tilt {
            return (b.0, a.1 + source.h - 1);
        }
        if !shift {
            return b;
        }
        let (mut dx, mut dy) = ((b.0 - a.0).abs(), (b.1 - a.1).abs());
        if source.h < source.w {
            dy = dx * source.h / source.w;
        } else {
            dx = dy * source.w / source.h;
        }
        (a.0 + dx, a.1 + dy)
    }
}

impl Paint {
    pub(super) fn draw_pick_target(&self, c: &mut Canvas, l: &layout::Layout) {
        let (Some(s), Gesture::Stretch { anchor, edge }) = (&self.selection, &self.gesture) else {
            return;
        };
        let a = l.to_screen(*anchor);
        let b = l.to_screen(*edge);
        if self.pick == Pick::Scale {
            c.dotted(raster::bounds(a, b), BLACK);
        } else {
            // TILTDP.C DrawDotParal keeps the width and height constant.
            let dx = (s.area.w - 1) * l.zoom;
            for i in (0..=dx).step_by(2) {
                c.invert(Rect::new(a.0 + i, a.1, 1, 1));
                c.invert(Rect::new(b.0 + i, b.1, 1, 1));
            }
            let h = (b.1 - a.1).max(1);
            for y in (2..h).step_by(2) {
                let x = a.0 + (b.0 - a.0) * y / h;
                c.invert(Rect::new(x, a.1 + y, 1, 1));
                c.invert(Rect::new(x + dx, a.1 + y, 1, 1));
            }
        }
    }

    pub(super) fn stretch_pick(&mut self, a: Pt, b: Pt) {
        let Some(sel) = &self.selection else {
            return;
        };
        let target = match self.pick {
            Pick::Normal => return,
            Pick::Scale => Rect::new(
                a.0.min(b.0),
                a.1.min(b.1),
                (a.0 - b.0).abs(),
                (a.1 - b.1).abs(),
            ),
            Pick::Tilt => Rect::new(a.0, a.1, sel.area.w, sel.area.h),
        };
        if target.is_empty() {
            return;
        }
        self.doc.begin();
        let page = &mut self.doc.page;
        let source = sel.capture(page);
        if self.clear_pick {
            sel.transform(page, |_| self.bg);
        }
        // TILTBLT.C TiltBlt calls MaskBlt once for each DDA scan. Draw
        // directly from the immutable copy so overlapping picks are safe.
        let span = (target.h - 1).max(1);
        for y in 0..target.h.min(page.h - target.y) {
            let shift = if self.pick == Pick::Tilt {
                let dx = b.0 - a.0;
                dx.signum() * (dx.abs() * y + span / 2) / span
            } else {
                0
            };
            let left = target.x + shift;
            for x in 0..target.w.min(page.w - left) {
                let from = view::stretch_point(&source, target, x, y);
                let color = raster::color_at(&source, from);
                if color != TRANSPARENT {
                    page.pixel(left + x, target.y + y, color);
                }
            }
        }
        self.doc.commit();
    }
}
