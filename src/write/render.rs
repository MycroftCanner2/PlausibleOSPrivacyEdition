//! DISP.C DisplayFli, ToggleSel, DrawInsertLine, PAGEINFO.C and
//! MMW.C window geometry. The USER scrollbar renderer is shared with
//! Notepad. Write reserves the leading 1.25 inches for the page number.
use super::*;
use crate::notepad::scroll::Bar;
impl Write {
    pub(super) fn pad(&self) -> i32 {
        if self.ruler { RULER + 1 } else { TOP }
    }
    pub(super) fn view(&self, r: Rect) -> Rect {
        let pad = self.pad();
        Rect::new(
            r.x + SEL,
            r.y + pad,
            (r.w - SEL - SB).max(1),
            (r.h - pad - SB).max(1),
        )
    }
    pub(super) fn bars(&self, r: Rect) -> [Bar; 2] {
        let v = self.view(r);
        let w = px(1800);
        let max_y = (self.layout.height - v.h).max(0) as usize;
        let max_x = (self.layout.width - (r.w - SB)).max(0) as usize;
        [
            Bar {
                rect: Rect::new(r.right() - SB, r.y - 1, SB + 1, r.h - SB + 2),
                vertical: true,
                position: (self.y as usize).min(max_y),
                max: max_y,
            },
            Bar {
                rect: Rect::new(r.x + w, r.bottom() - SB, r.w - SB - w + 1, SB + 1),
                vertical: false,
                position: (self.x as usize).min(max_x),
                max: max_x,
            },
        ]
    }
    pub(super) fn paint(&self, c: &mut Canvas, r: Rect, active: bool, now: u64) {
        c.fill(r, WHITE);
        let [vert, horiz] = self.bars(r);
        let view = self.view(r);
        let corner = Rect::new(r.right() - SB, r.bottom() - SB, SB, SB);
        c.fill(corner, GRAY);
        c.fill(Rect::new(r.x, r.bottom() - SB, px(1800), SB), BLACK);
        let y = self.y.min(vert.max as i32);
        let x = self.x.min(horiz.max as i32);
        let first = self.layout.at(y);
        let page = format!("Page {}", first.page);
        c.text(r.x + 6, r.bottom() - SB - 1, &page, Font::System, WHITE);
        for bar in [vert, horiz] {
            let pressed = match self.drag {
                Some(Drag::Scroll(v, part)) if bar.vertical == v => Some(part),
                _ => None,
            };
            bar.draw(c, pressed);
        }
        if self.ruler {
            self.draw_ruler(c, r, x)
        }
        let selection = self.selection();
        let start_index = self.layout.index(first.start);
        let doc = &self.state.doc;
        let caret = self.caret_index();
        for (index, line) in self.layout.lines.iter().enumerate().skip(start_index) {
            let top = view.y + line.top - y;
            if top >= view.bottom() {
                break;
            }
            let baseline = top + line.h - line.descent;
            // DISP.C CachePage shows chStatPage on the first line of
            // each cached PGD, including the first running-free body CP.
            if !doc.pages.is_empty()
                && top >= view.y
                && line.start != line.end
                && (index == 0 || self.layout.lines[index - 1].page != line.page)
            {
                c.text(r.x, baseline - 13, "»", Font::System, BLACK);
            }
            c.push_clip(view);
            let left = view.x - x;
            for cp in line.start..line.end {
                let unit = doc.units[cp];
                let gx = left + line.screen_x(cp) + 1;
                let width = line.screen_x(cp + 1) - line.screen_x(cp);
                if let Some(pic) = doc.picture(unit) {
                    pic.draw(c, view, gx - 1, top);
                    continue;
                }
                unit.draw_glyph(c, doc, gx, baseline, width, PAGE_NUMBER);
            }
            if index + 1 == self.layout.lines.len() {
                let cp = doc.len();
                // FORM1.C chEMark is the stock System currency glyph.
                c.text(
                    left + line.screen_x(cp) + 1,
                    baseline - Font::System.ascent(),
                    "¤",
                    Font::System,
                    BLACK,
                );
            }
            if !selection.is_empty() && selection.start < line.end && selection.end > line.start {
                let a = line.screen_x(selection.start);
                let b = line.screen_x(selection.end);
                let extra = if selection.end >= line.end
                    && line.end > line.start
                    && is_break(doc.units[line.end - 1].ch)
                    && doc.units[line.end - 1].picture == 0
                {
                    4
                } else {
                    0
                };
                c.invert(Rect::new(left + a, top, b - a + extra, line.h));
            }
            if active
                && selection.is_empty()
                && index == caret
                && crate::control::caret_visible(now.saturating_sub(self.blink))
            {
                c.invert(Rect::new(
                    left + line.screen_x(self.state.cp),
                    top,
                    2,
                    line.h,
                ));
            }
            c.pop_clip();
        }
        if let Some(t) = &self.transform {
            t.draw(c, r, view)
        }
    }
}

impl Unit {
    // Shared by DisplayFli and PrintFli. The caller supplies the measured
    // field text and selects screen or paper coordinates.
    pub(super) fn draw_glyph(
        self,
        c: &mut Canvas,
        doc: &Doc,
        gx: i32,
        baseline: i32,
        width: i32,
        field: &str,
    ) {
        let unit = self;
        let strike = Strike::select(doc, unit.style);
        if is_page_number(unit) {
            let mut x = gx;
            for ch in field.chars() {
                strike.draw(c, x, baseline, ch, BLACK);
                x += strike.width(ch)
            }
        } else {
            strike.draw(c, gx, baseline, unit.ch, BLACK)
        }
        if unit.style.underline() && width > 0 {
            let uy = baseline + 1 - 4 * unit.style.script().signum() as i32;
            c.line(gx, uy, gx + width - 1, uy, BLACK);
        }
    }
}

impl Picture {
    // PICTURE.C MM_BITMAP branch. Win16 DDB rows are top to bottom,
    // word aligned, high bit first. A set bit is the background color.
    pub(super) fn draw(&self, c: &mut Canvas, view: Rect, x: i32, y: i32) {
        let r = Rect::new(x, y, self.dx, self.dy).intersect(view);
        for yy in r.y..r.bottom() {
            let ys = mono_span(yy - y, self.height, self.dy, true);
            for xx in r.x..r.right() {
                let xs = mono_span(xx - x, self.width, self.dx, false);
                // BLACKONWHITE combines downsampled source bits with AND.
                let ink = ys.clone().any(|src| {
                    let row = self.bits + self.stride * src as usize;
                    xs.clone()
                        .any(|bit| self.raw[row + bit as usize / 8] & (128 >> (bit & 7)) == 0)
                });
                if ink {
                    c.pixel(xx, yy, BLACK)
                }
            }
        }
    }
}

// CORE/GDI/STRETCHX.ASM MonoStretchBlt. The X DDA starts at error
// zero, increasing by the remainder *after* each slice. The Y DDA
// starts at Major - Minor/2. Express both as source pixel spans to
// skip over clipped rows without having to replay the whole bitmap.
fn mono_span(i: i32, source: i32, dest: i32, vertical: bool) -> Range<i32> {
    if source <= dest {
        let residual = if vertical { source / 2 } else { dest % source };
        let bit = ((i * source + residual) / dest).min(source - 1);
        bit..bit + 1
    } else {
        let residual = if vertical { dest / 2 } else { source % dest };
        let cut = |n: i32| (n * source - residual + dest - 1) / dest;
        cut(i)..cut(i + 1).min(source)
    }
}
