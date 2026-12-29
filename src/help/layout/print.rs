//! WinHelp WINAPP/PRINT.C. The print environment owns a separate layout
//! and bitmap cache. Each native PDF page replaces a NEWFRAME escape.
use super::{Output, Page, Topic};
use crate::{
    gdi::{Canvas, Rect},
    printing::{DPI, PAGE_H, PAGE_W, PrintJob, blank},
};

// PrintHde sets one inch of margin on each side in device pixels.
const BODY: Rect = Rect::new(DPI, DPI, PAGE_W - 2 * DPI, PAGE_H - 2 * DPI);

impl Page {
    pub(in crate::help) fn print_topic(topic: &'static Topic) -> Result<PrintJob, String> {
        // NAV/HDESET.C HdeCreate(dePrint) and WINAPP/PRINT.C PrintHde.
        // Start at the first run, independent of the viewer's cache, current
        // scroll offset and focus. Bundled topics have a single flow.
        let page = Self::build(topic, BODY.w);
        let mut job = PrintJob::new(&topic.title);
        let Some(end) = page.frames.iter().map(|f| f.area.bottom()).max() else {
            return Err("There is nothing to print in this topic.".into());
        };
        let mut offset = 0;
        while offset < end {
            let mut paper = blank();
            offset += page.print_band(&mut paper, offset);
            job.push(&paper)?;
        }
        Ok(job)
    }

    // FRAME/FREXTERN.C DyCleanLayoutHeight. The Rust layout stores absolute
    // topic coordinates, so no enclosing frame group offset is needed.
    fn clean_layout_height(&self, offset: i32, height: i32) -> i32 {
        let bottom = offset + height;
        self.frames
            .iter()
            .filter(|f| f.area.y < bottom && f.area.bottom() > bottom)
            .map(|f| f.area.y - offset)
            .min()
            .unwrap_or(height)
    }

    // DyPrintLayoutHde (fPrintRegular) backs up to a complete line. If an
    // oversized frame would leave under half a page, print a full slice and
    // continue that frame on the next page. Clip exactly to avoid repeats.
    fn print_band(&self, paper: &mut Canvas, offset: i32) -> i32 {
        let mut body = BODY;
        let height = self.clean_layout_height(offset, body.h);
        if height >= body.h / 2 {
            body.h = height;
        }
        self.draw_frames(paper, body, offset, Output::Printer);
        body.h
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        gdi::{BLACK, WHITE},
        help::{
            layout::{JUMP, ORIGIN},
            topics::{Paragraph, Run, Target},
        },
    };
    use std::sync::LazyLock;

    // Force a definition across the first sheet boundary. The final
    // paragraph has enough trailing whitespace to fill an extra sheet.
    static SAMPLE: LazyLock<Topic> = LazyLock::new(|| Topic {
        title: "Print Topic".into(),
        paragraphs: vec![
            Paragraph {
                rule: true,
                ..Paragraph::default()
            },
            Paragraph {
                before: BODY.h - 10,
                after: BODY.h,
                runs: vec![Run {
                    text: "Definition".into(),
                    link: Some(Target {
                        book: "glossary".into(),
                        topic: 0,
                        popup: true,
                    }),
                    ..Run::default()
                }],
                ..Paragraph::default()
            },
        ],
        ..Topic::default()
    });

    #[test]
    fn full_lines_one_inch_margins_and_solid_definition_underline() {
        let page = Page::build(&SAMPLE, BODY.w);
        let mut first = blank();
        let used = page.print_band(&mut first, 0);
        // The heading rule advances five pixels including its padding.
        assert_eq!(used, BODY.h - 5);
        let x = BODY.x + ORIGIN;
        assert_eq!(first.get_pixel(x + 2, BODY.y + 3), Some(BLACK));
        assert_eq!(first.get_pixel(BODY.right() - 2, BODY.y + 3), Some(BLACK));
        assert_eq!(first.get_pixel(BODY.right(), BODY.y + 3), Some(WHITE));
        assert_eq!(
            first.pixels.iter().filter(|&&p| p != WHITE).count(),
            (BODY.w - ORIGIN - 3) as usize
        );

        let mut second = blank();
        page.print_band(&mut second, used);
        let mut screen = blank();
        page.paint(&mut screen, BODY, used, None);
        let y = BODY.y + crate::gdi::Font::Sans10.ascent() + 1;
        assert_eq!(screen.get_pixel(x + 2, y), Some(WHITE));
        for col in x..x + page.bounds(0).unwrap().w {
            assert_eq!(second.get_pixel(col, y), Some(JUMP));
        }
        assert_eq!(Page::print_topic(&SAMPLE).unwrap().len(), 2);
    }

    #[test]
    fn half_page_cutoff_prevents_stalling_on_oversized_objects() {
        let mut page = Page::build(&SAMPLE, BODY.w);
        page.frames.truncate(1);
        let mut paper = blank();
        for (top, bottom, expected) in [
            (0, BODY.h, BODY.h),
            (BODY.h, BODY.h + 10, BODY.h),
            (BODY.h / 2, BODY.h + 1, BODY.h / 2),
            (BODY.h / 2 - 1, BODY.h + 1, BODY.h),
            (-10, BODY.h + 1, BODY.h),
        ] {
            page.frames[0].area = Rect::new(0, top + 100, 1, bottom - top);
            assert_eq!(page.print_band(&mut paper, 100), expected);
        }
    }

    #[test]
    fn bundled_topics_fit_whole_frames_on_each_sheet() {
        let mut multiple = 0;
        for book in crate::help::topics::books() {
            for topic in &book.topics {
                let page = Page::build(topic, BODY.w);
                let end = page.frames.iter().map(|f| f.area.bottom()).max().unwrap();
                let mut offset = 0;
                let mut sheets = 0;
                while offset < end {
                    let advance = page.clean_layout_height(offset, BODY.h);
                    assert!(
                        advance >= BODY.h / 2,
                        "Unexpected oversized object in {} {}",
                        book.id,
                        topic.id
                    );
                    offset += advance;
                    assert!(
                        page.frames
                            .iter()
                            .all(|f| f.area.y >= offset || f.area.bottom() <= offset),
                        "Split frame in {} {} at {offset}",
                        book.id,
                        topic.id
                    );
                    sheets += 1;
                }
                assert!((1..=crate::printing::MAX_PAGES).contains(&sheets));
                multiple += usize::from(sheets > 1);
            }
        }
        assert!(multiple > 0);
    }
}
