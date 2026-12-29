//! WIN31/APPS/WRITE/PRINT.C, PRINTDLG.C, PRINT2.C and PRINT3.C.
//! Rebuild print line descriptors independently of the display and the
//! serialized page cache. The host printer has one full-paper device band.
use super::*;
use crate::printing::{DPI, MAX_PAGES, PAGE_H, PAGE_W, PrintJob, blank};

// FORM1.C uses the device metrics to convert twips. The display and printer
// in this port share one set of hinted strikes at fifteen twips per pixel.
const _: () = assert!(DPI * 15 == 1440);
const BAND: Rect = Rect::new(0, 0, PAGE_W, PAGE_H);

struct RunningPrint {
    doc: Doc,
    first: bool,
    footer: bool,
    anchor: i32,
}

impl RunningPrint {
    // PRINTDLG.C FInitHeaderFooter. Use the current edit buffer when
    // the modeless running-head window is open, without committing an edit.
    fn init_header_footer(app: &Write, body: &Doc, footer: bool) -> Result<Option<Self>, String> {
        let (units, paras, source, first, distance) =
            if let Some(edit) = app.running.as_ref().filter(|r| r.footer == footer) {
                let doc = &app.state.doc;
                (&doc.units, &doc.paras, doc, edit.first, edit.offset()?)
            } else if let Some(head) = body.head(footer) {
                (
                    &head.units,
                    &head.paras,
                    body,
                    head.first_page(),
                    body.head_distance(footer),
                )
            } else {
                return Ok(None);
            };
        // cpldReal omits trailing empty lines, including the terminating
        // CR/LF that Write keeps hidden from the header editor.
        let Some(last) = units.iter().rposition(|u| !u.ch.is_whitespace()) else {
            return Ok(None);
        };
        if last >= 255 * PAGE_H as usize {
            return Err("The header or footer is too long to print.".into());
        }
        let count = paras.partition_point(|p| p.start <= last);
        let doc = Doc {
            units: units[..=last].to_vec(),
            paras: paras[..count].to_vec(),
            fonts: source.fonts.clone(),
            pictures: source.pictures.clone(),
            width: body.width,
            ..Doc::default()
        };
        let anchor = px(if footer {
            body.paper_size().1 - distance
        } else {
            distance
        });
        Ok(Some(Self {
            doc,
            first,
            footer,
            anchor,
        }))
    }

    fn print_running_head(
        &self,
        page: &mut Canvas,
        left: i32,
        ordinal: usize,
        number: i32,
    ) -> Result<(), String> {
        if ordinal == 0 && !self.first {
            return Ok(());
        }
        // FORMAT2.C CchExpPgn. Reformat the field at each page number
        // so right and center alignment survive a change in digit count.
        let field = number.to_string();
        let mut lines = Vec::new();
        let (mut cp, mut height) = (0, 0);
        while cp < self.doc.len() {
            let mut line = format_line(&self.doc, cp, &field);
            line.top = height;
            cp = line.end;
            height += line.h;
            if height > PAGE_H {
                return Err("The header or footer is taller than the paper.".into());
            }
            lines.push(line)
        }
        let y = if self.footer {
            self.anchor - height
        } else {
            self.anchor
        };
        if y < 0 || y + height > PAGE_H {
            return Err("The header or footer falls outside the printed page.".into());
        }
        print_band(page, &self.doc, &lines, left, y, &field);
        Ok(())
    }
}

struct Printer<'a> {
    body: &'a Doc,
    left: i32,
    top: i32,
    bottom: i32,
    header: Option<RunningPrint>,
    footer: Option<RunningPrint>,
}

impl<'a> Printer<'a> {
    fn new(app: &'a Write, body: &'a Doc) -> Result<Self, String> {
        if body.len() == 0 {
            return Err("There is nothing to print.".into());
        }
        let (left, top, bottom) = (px(body.left), px(body.top), px(body.top + body.height));
        if left < 0
            || top < 0
            || bottom <= top
            || bottom > PAGE_H
            || px(body.width) <= 0
            || px(body.left + body.width) > PAGE_W
        {
            return Err("The document margins do not fit on Letter paper. Adjust Page Layout before printing.".into());
        }
        Ok(Self {
            body,
            left,
            top,
            bottom,
            header: RunningPrint::init_header_footer(app, body, false)?,
            footer: RunningPrint::init_header_footer(app, body, true)?,
        })
    }

    // PRINT.C PrintDoc, the descriptor loop. At least one line must
    // advance even if a single picture exceeds the text area.
    fn page_descriptors(&self) -> impl Iterator<Item = (usize, Vec<Line>)> + '_ {
        let mut cp = 0;
        std::iter::from_fn(move || {
            if cp >= self.body.len() {
                return None;
            }
            let first = cp;
            let mut lines: Vec<Line> = Vec::new();
            let mut y = self.top;
            while cp < self.body.len() {
                // FORM1.C chSect at the beginning of a line yields fSplat.
                // It consumes one CP and bypasses both pagination rules.
                if self.body.units[cp].ch == '\x0c' {
                    cp += 1;
                    break;
                }
                let mut line = format_line(self.body, cp, "*");
                let forced = self.body.units[line.end - 1].ch == '\x0c';
                if y + line.h > self.bottom && !lines.is_empty() {
                    let para = self.body.para_range(cp);
                    if lines.len() > 1 && cp != para.start && line.end == para.end {
                        cp = lines.pop().unwrap().start;
                    }
                    if lines.len() > 1 {
                        let prev = lines.last().unwrap();
                        let para = self.body.para_range(prev.start);
                        if prev.start == para.start && prev.end != para.end {
                            cp = lines.pop().unwrap().start;
                        }
                    }
                    break;
                }
                line.top = y;
                y += line.h;
                cp = line.end;
                lines.push(line);
                if forced {
                    break;
                }
            }
            Some((first, lines))
        })
    }

    fn paginate(&self) -> Result<Vec<Vec<Line>>, String> {
        let mut pages = Vec::new();
        for (_, lines) in self.page_descriptors() {
            if pages.len() == MAX_PAGES {
                return Err(format!("Write can print up to {MAX_PAGES} pages at once."));
            }
            pages.push(lines);
        }
        Ok(pages)
    }

    fn page(&self, lines: &[Line], ordinal: usize) -> Result<Canvas, String> {
        let mut page = blank();
        let number = self.body.page_start() + ordinal as i32;
        if let Some(h) = &self.header {
            h.print_running_head(&mut page, self.left, ordinal, number)?;
        }
        print_band(&mut page, self.body, lines, self.left, 0, "*");
        if let Some(f) = &self.footer {
            f.print_running_head(&mut page, self.left, ordinal, number)?;
        }
        Ok(page)
    }
}

// PRINT2.C FPrintBand. Draw only descriptors that intersect the device.
fn print_band(page: &mut Canvas, doc: &Doc, lines: &[Line], left: i32, y: i32, field: &str) {
    for line in lines {
        let top = y + line.top;
        let x = left + line.screen_x(line.start);
        if top >= PAGE_H || top + line.h <= 0 || x >= PAGE_W || left + line.screen_x(line.end) <= 0
        {
            continue;
        }
        if let Some(pic) = doc.picture(doc.units[line.start]) {
            // PRINT3.C PrintGraphics, MM_BITMAP path.
            pic.draw(page, BAND, x, top);
        } else {
            print_fli(page, doc, line, left, top, field);
        }
    }
}

// PRINT2.C PrintFli. Draw through ichReal with the same baseline,
// character spacing, scripts and justification as the measured runs.
fn print_fli(page: &mut Canvas, doc: &Doc, line: &Line, left: i32, top: i32, field: &str) {
    let baseline = top + line.h - line.descent;
    let mut end = line.end;
    while end > line.start && doc.units[end - 1].ch.is_whitespace() {
        end -= 1;
    }
    for cp in line.start..end {
        let x = line.screen_x(cp);
        doc.units[cp].draw_glyph(
            page,
            doc,
            left + x,
            baseline,
            line.screen_x(cp + 1) - x,
            field,
        )
    }
}

impl Write {
    // PrintDoc(docCur, FALSE) produces just the page table. Reuse the
    // very same breaks for Repaginate, without the host print-job limit.
    pub(super) fn repaginate(&self) -> Result<Vec<(u16, usize)>, String> {
        let body = &self.state.doc;
        if body.len() == 0 {
            return Ok(vec![(body.page_start() as u16, 0)]);
        }
        let printer = Printer::new(self, body)?;
        printer
            .page_descriptors()
            .enumerate()
            .map(|(i, (cp, _))| {
                let number = u16::try_from(body.page_start() + i as i32)
                    .map_err(|_| "Too many pages.".to_owned())?;
                Ok((number, cp))
            })
            .collect()
    }

    pub(super) fn print_doc(&self) -> Result<PrintJob, String> {
        let main = self.running.as_ref().map_or(self, |r| &r.main);
        let printer = Printer::new(self, &main.state.doc)?;
        let mut job = PrintJob::new(main.title());
        // Reject oversized jobs before creating or compressing any rasters.
        for lines in printer.paginate()? {
            job.push(&printer.page(&lines, job.len())?)?;
        }
        Ok(job)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::sample_picture;
    use super::*;

    fn printer(app: &Write) -> Printer<'_> {
        Printer::new(app, &app.state.doc).unwrap()
    }

    #[test]
    fn printed_bitmap_uses_section_margins_and_no_selection_or_screen_chrome() {
        let mut doc = sample_picture();
        doc.set_page(7, 720, 1440, 1080, 720);
        let mut app = Write::from_doc(doc, "bitmap.wri".into());
        app.select(0, 1);
        let p = printer(&app);
        let pages = p.paginate().unwrap();
        assert_eq!(pages.len(), 1);
        let page = p.page(&pages[0], 0).unwrap();
        assert_eq!(page.get_pixel(48, 72), Some(BLACK));
        assert_eq!(page.get_pixel(49, 72), Some(WHITE));
        assert_eq!(page.get_pixel(48, 73), Some(WHITE));
        assert_eq!(page.get_pixel(49, 73), Some(BLACK));
        assert!(
            page.pixels[..(PAGE_W * 72) as usize]
                .iter()
                .all(|&x| x == WHITE)
        );
        assert_eq!(app.selection(), 0..1);
    }

    #[test]
    fn manual_breaks_advance_through_blank_pages_and_ignore_cached_pages() {
        let mut app = Write::document("sheets.wri", "A\x0c\x0cB\x0c");
        app.state.doc.pages = vec![(8, 0), (9, 1)];
        let p = printer(&app);
        let pages = p.paginate().unwrap();
        assert_eq!(pages.iter().map(Vec::len).collect::<Vec<_>>(), [1, 0, 1]);
        assert_eq!(pages[2][0].start, 3);
        assert!(
            p.page(&pages[1], 1)
                .unwrap()
                .pixels
                .into_iter()
                .all(|x| x == WHITE)
        );
        let job = app.print_job().unwrap();
        assert_eq!(job.len(), 3);
        assert_eq!(app.state.doc.pages, [(8, 0), (9, 1)]);
        app.command("repaginate");
        assert_eq!(app.state.doc.pages, [(1, 0), (2, 2), (3, 3)]);
        assert_eq!(
            wri::open(&wri::save(&app.state.doc).unwrap()).unwrap(),
            app.state.doc
        );
    }

    #[test]
    fn widow_orphan_rules_keep_paragraphs_together_but_always_advance() {
        for (body, capacity, expected) in [
            ("a\nb\nc\x0bd\x0be", 3, vec![2, 3]),
            ("a\x0bb\x0bc\x0bd", 3, vec![2, 2]),
            ("a\nb\x0bc\x0bd", 3, vec![1, 3]),
            ("a\nb\nc", 0, vec![1, 1, 1]),
        ] {
            let mut app = Write::document("flow", body);
            app.state.doc.height = (capacity * app.layout.lines[0].h * 15).max(15);
            let pages = printer(&app).paginate().unwrap();
            assert_eq!(pages.iter().map(Vec::len).collect::<Vec<_>>(), expected);
            let ranges = pages.iter().flatten().flat_map(|l| l.start..l.end);
            assert!(ranges.eq(0..app.state.doc.len()));
        }
    }

    #[test]
    fn running_heads_expand_actual_page_numbers_and_align_the_last_footer_line() {
        let mut a = Write::document("pages", "\x0c\x0c");
        a.state.doc.set_page(9, 1800, 1800, 1440, 1440);
        a.start_running(false);
        a.insert("\x01", true);
        a.state.doc.units[0].style.0[3] |= 64;
        a.state.doc.paras[0].pap.apply(ParaLook::Align(2));
        a.running.as_mut().unwrap().first = true;
        a.finish_running(false).unwrap();
        a.start_running(true);
        a.insert("F\n\n", true);
        let main = &a.running.as_ref().unwrap().main;
        let p = Printer::new(&a, &main.state.doc).unwrap();
        let pages = p.paginate().unwrap();
        assert_eq!(pages.len(), 2);
        for (index, field) in ["9", "10"].into_iter().enumerate() {
            let page = p.page(&pages[index], index).unwrap();
            let font = Font::Arial13;
            let mut expected = blank();
            let width = field.chars().map(|ch| font.advance(ch)).sum::<i32>();
            expected.text(696 - width, 72, field, font, BLACK);
            if index == 1 {
                expected.text(120, 984 - font.height(), "F", font, BLACK);
            }
            assert!(page.pixels == expected.pixels, "printed page {field}");
        }
        let job = a.print_job().unwrap();
        assert_eq!(job.len(), 2);
        assert_eq!(job.finish().unwrap().title, "Write - pages");
        assert_eq!(a.title(), "FOOTER");
        assert!(
            a.running
                .as_ref()
                .unwrap()
                .main
                .state
                .doc
                .head(true)
                .is_none()
        );
    }

    #[test]
    fn reject_empty_out_of_bounds_and_oversized_jobs_before_rasterizing() {
        assert!(
            Write::default()
                .print_job()
                .unwrap_err()
                .contains("nothing")
        );
        let mut app = Write::document("bad", "xyz");
        app.state.doc.height = PAGE_H * 15;
        assert!(app.print_job().unwrap_err().contains("margins"));
        let app = Write::document("large", &"\x0c".repeat(MAX_PAGES + 1));
        assert!(
            app.print_job()
                .unwrap_err()
                .contains(&MAX_PAGES.to_string())
        );
    }
}
