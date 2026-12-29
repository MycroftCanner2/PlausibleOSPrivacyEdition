//! WIN31/APPS/NOTEPAD/NPPRINT.C on the shared 96 dpi printer device.
//! Preserve edit-control line breaks, fixed-cell margins and page fields.
//! UTF-8 grapheme boundaries replace the original byte and DBCS branches.
use super::{
    Notepad, date_time_parts,
    layout::{advance, edit_rows},
};
use crate::{
    api::App,
    gdi::{BLACK, Canvas, Font},
    printing::{DPI, MAX_PAGES, PAGE_H, PAGE_W, PrintJob, blank},
};
use time::OffsetDateTime;
use unicode_segmentation::UnicodeSegmentation;

const FACE: Font = Font::Fixed;
const PITCH: i32 = FACE.height() + FACE.external_leading();
const HEADER_Y: i32 = DPI / 4 - PITCH;
const FOOTER_Y: i32 = PAGE_H - PITCH - DPI / 4;

// atopix reads at most two fractional digits, padding tenths with a zero.
// The US Page Setup permits empty margins and an omitted integer part.
fn atopix(value: &str) -> Option<i32> {
    let (whole, fraction) = value.split_once('.').unwrap_or((value, ""));
    if !whole
        .bytes()
        .chain(fraction.bytes())
        .all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let inches: i32 = if whole.is_empty() {
        0
    } else {
        whole.parse().ok()?
    };
    let mut digits = fraction.bytes().map(|b| i32::from(b - b'0'));
    let hundredths = digits.next().unwrap_or(0) * 10 + digits.next().unwrap_or(0);
    inches.checked_mul(DPI)?.checked_add(hundredths * DPI / 100)
}

#[derive(Debug)]
pub(super) struct Paper {
    x: i32,
    y: i32,
    columns: usize,
    rows: usize,
}

// CheckMarginNums returns the invalid control, or no specific control for
// conflicting pairs. Use the same geometry for Page Setup and the print job.
pub(super) fn check_margins(settings: &[String; 6]) -> Result<Paper, Option<usize>> {
    let mut margins = [0; 4];
    for (i, margin) in margins.iter_mut().enumerate() {
        let max = if i < 2 { PAGE_W } else { PAGE_H };
        *margin = atopix(&settings[i + 2])
            .filter(|&px| px < max)
            .ok_or(Some(i + 2))?;
    }
    let [left, right, top, bottom] = margins;
    let space = FACE.advance(' ');
    if left + right > PAGE_W - space || top + bottom > PAGE_H - PITCH {
        return Err(None);
    }
    // NpPrint rounds each horizontal margin down to whole spaces
    // independently and measures the vertical body in complete lines.
    let columns = PAGE_W / space - left / space - right / space;
    let rows = (PAGE_H - top - bottom) / PITCH;
    // The virtual sheet includes its hardware edges. Guard only the
    // cases where dyTop - yPrintChar or a fractional space at the
    // right edge would clip text or overwrite a page field.
    let first = if settings[0].is_empty() {
        0
    } else {
        HEADER_Y + PITCH
    };
    let last = if settings[1].is_empty() {
        PAGE_H
    } else {
        FOOTER_Y
    };
    let y = (top - PITCH).max(first);
    let rows = rows.min((last - y) / PITCH);
    if rows < 1 {
        return Err(None);
    }
    Ok(Paper {
        x: left,
        y,
        columns: columns.min((PAGE_W - left) / space) as usize,
        rows: rows as usize,
    })
}

// ExpandTabs flushes at the paper width *before* consuming another
// character. A tab reaching the edge never spills spaces onto the next
// line. Stream the output instead of copying into the old 4 KiB buffer.
fn expand_tabs(line: &str, columns: usize) -> impl Iterator<Item = String> + '_ {
    let mut cells = line.graphemes(true).peekable();
    let mut first = true;
    std::iter::from_fn(move || {
        if !first && cells.peek().is_none() {
            return None;
        }
        first = false;
        let mut text = String::new();
        let mut col = 0;
        while col < columns {
            let Some(g) = cells.next() else { break };
            let next = advance(col, g).min(columns);
            if g.starts_with(char::is_control) {
                text.extend(std::iter::repeat_n(' ', next - col));
            } else {
                text.push_str(g);
            }
            col = next;
        }
        Some(text)
    })
}

struct Fields {
    name: String,
    time: String,
    date: String,
}

impl Fields {
    fn new(name: String, now: OffsetDateTime) -> Self {
        let (time, date) = date_time_parts(now);
        Self { name, time, date }
    }

    // TranslateString, IDS_LETTERS in MESSAGES/USA/NOTEPAD.RC. The C code
    // adds the digits following &p+ to the one-based current page number.
    fn translate_string(&self, format: &str, number: usize, columns: usize) -> String {
        let mut parts: [String; 3] = Default::default();
        let mut align = 1;
        let mut chars = format.chars().peekable();
        while let Some(ch) = chars.next() {
            if ch != '&' {
                parts[align].push(ch);
                continue;
            }
            let Some(code) = chars.next() else { break };
            match code.to_ascii_lowercase() {
                'l' => align = 0,
                'c' => align = 1,
                'r' => align = 2,
                '&' => parts[align].push('&'),
                'f' => parts[align].push_str(&self.name),
                'd' => parts[align].push_str(&self.date),
                't' => parts[align].push_str(&self.time),
                'p' => {
                    let mut offset = 0usize;
                    if chars.next_if_eq(&'+').is_some() {
                        while let Some(digit) = chars.next_if(char::is_ascii_digit) {
                            offset = offset
                                .saturating_mul(10)
                                .saturating_add(digit as usize - '0' as usize);
                        }
                    }
                    parts[align].push_str(&number.saturating_add(offset).to_string());
                }
                _ => {}
            }
        }

        // Overlay left, center, right in that order. Clip long fields
        // against the paper instead of indexing outside the output array.
        let mut cells = vec![" "; columns];
        for (i, part) in parts.iter().enumerate() {
            let free = columns as isize - part.graphemes(true).count() as isize;
            let start = [0, free / 2, free][i];
            let visible = part.graphemes(true).skip((-start).max(0) as usize);
            for (slot, g) in cells.iter_mut().skip(start.max(0) as usize).zip(visible) {
                *slot = g;
            }
        }
        cells.concat()
    }

    // PrintHeaderFooter. Header and footer are placed a quarter inch
    // from the device edges, independently of the body margins.
    fn print_header_footer(
        &self,
        page: &mut Canvas,
        paper: &Paper,
        settings: &[String; 6],
        number: usize,
    ) {
        for (template, y) in [(&settings[0], HEADER_Y), (&settings[1], FOOTER_Y)] {
            if !template.is_empty() {
                let line = self.translate_string(template, number, paper.columns);
                if let Some(text) = expand_tabs(&line, paper.columns).next() {
                    page.text(paper.x, y, &text, FACE, BLACK);
                }
            }
        }
    }
}

impl Notepad {
    // NpPrint. The edit control's soft wraps are visible to EM_LINEINDEX.
    // If no screen has been drawn yet, use the printer width for wrapping.
    fn print_lines(&self, paper: &Paper) -> Result<Vec<String>, String> {
        if self.ed.text.is_empty() {
            return Err("There is no text to print.".into());
        }
        let width = self.text_area.get().w;
        let wrap = self.wrap.then_some(if width > 0 {
            (width / super::layout::COL).max(1) as usize
        } else {
            paper.columns
        });
        let limit = paper.rows * MAX_PAGES;
        let lines: Vec<_> = edit_rows(&self.ed.text, wrap)
            .flat_map(|row| expand_tabs(&self.ed.text[row.start..row.end], paper.columns))
            .take(limit + 1)
            .collect();
        if lines.len() > limit {
            return Err(format!(
                "Notepad can print at most {MAX_PAGES} pages at a time. Try smaller margins or a shorter document."
            ));
        }
        Ok(lines)
    }

    pub(super) fn np_print(&self, now: OffsetDateTime) -> Result<PrintJob, String> {
        let settings = self.setup.page_settings();
        let paper =
            check_margins(&settings).map_err(|_| "Please check the margins in Page Setup.")?;
        // Finish pagination before rasterizing to reject oversize jobs early.
        let lines = self.print_lines(&paper)?;
        let fields = Fields::new(self.display_name(), now);
        let mut job = PrintJob::new(self.title());
        for rows in lines.chunks(paper.rows) {
            let mut page = blank();
            fields.print_header_footer(&mut page, &paper, &settings, job.len() + 1);
            for (i, text) in rows.iter().enumerate() {
                page.text(paper.x, paper.y + i as i32 * PITCH, text, FACE, BLACK);
            }
            job.push(&page)?;
        }
        Ok(job)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        api::{Action, Event, Key, Mods},
        gdi::Rect,
        notepad::document::Editor,
    };
    use std::io::Read;
    use time::macros::datetime;

    const NOW: OffsetDateTime = datetime!(1992-04-06 15:04 UTC);

    fn note(text: impl Into<String>) -> Notepad {
        Notepad {
            ed: Editor::from_text(text.into()),
            ..Notepad::default()
        }
    }

    #[test]
    fn atopix_truncates_hundredths_and_checks_device_bounds() {
        for (value, px) in [
            ("", 0),
            (".", 0),
            ("1.", 96),
            (".75", 72),
            ("1.5", 144),
            ("2.759", 264),
            (".099", 8),
            (".01", 0),
        ] {
            assert_eq!(atopix(value), Some(px), "{value}");
        }
        for invalid in [
            "-1",
            "1.4.0",
            "1a",
            "+1",
            "2147483647",
            "99999999999999999999999",
        ] {
            assert!(atopix(invalid).is_none());
        }
        let mut s = Notepad::default().setup.page_settings();
        let paper = check_margins(&s).unwrap();
        assert_eq!(
            (paper.x, paper.y, paper.columns, paper.rows),
            (72, 81, 84, 57)
        );
        s[2] = "8.5".into();
        assert_eq!(check_margins(&s).unwrap_err(), Some(2));
        s[2] = "8".into();
        assert_eq!(check_margins(&s).unwrap_err(), None);
        s[2] = ".75".into();
        s[5] = "11".into();
        assert_eq!(check_margins(&s).unwrap_err(), Some(5));
        s[5] = "9.9".into();
        assert_eq!(check_margins(&s).unwrap_err(), None);
    }

    #[test]
    fn narrow_margins_keep_body_on_sheet_and_clear_of_page_fields() {
        let mut s = ["&f", "&p", ".08", "0", "0", "0"].map(str::to_owned);
        let paper = check_margins(&s).unwrap();
        assert_eq!(paper.y, 24);
        assert!(paper.y + paper.rows as i32 * PITCH <= FOOTER_Y);
        assert_eq!((paper.x, paper.columns), (7, 101));
        s[0].clear();
        s[1].clear();
        let paper = check_margins(&s).unwrap();
        assert_eq!((paper.y, paper.rows), (0, 70));
        s[4] = "10.80".into();
        s[1] = "&p".into();
        assert_eq!(check_margins(&s).unwrap_err(), None);
    }

    #[test]
    fn expand_tabs_resets_after_each_physical_row() {
        let rows = |line: &str, w| expand_tabs(line, w).collect::<Vec<_>>();
        assert_eq!(rows("", 10), [""]);
        assert_eq!(rows("A\tB\tC\tD", 10), ["A       B ", "C       D"]);
        assert_eq!(rows("abcdefgh\tX", 8), ["abcdefgh", "        ", "X"]);
        assert_eq!(rows("abc\t", 4), ["abc "]);
        assert_eq!(rows("x\u{301}🤝🏾y", 2), ["x\u{301}🤝🏾", "y"]);
        assert_eq!(rows("\t\t", 1), [" ", " "]);
        assert_eq!(rows(&"A".repeat(8193), 64).len(), 129);
    }

    #[test]
    fn translate_string_uses_original_us_escapes_and_overlay_order() {
        let f = Fields::new("TEST.TXT".into(), NOW);
        let translate = |format, width| f.translate_string(format, 3, width);
        assert_eq!(translate("Page &p", 11), "  Page 3   ");
        assert_eq!(translate("&l&F&c&&&R&P+12!", 19), "TEST.TXT &      15!");
        assert_eq!(translate("&L&D&r&t", 16), "4/6/92    3:04PM");
        assert_eq!(translate("&l123456&Cxyz&rAB", 6), "1xyzAB");
        assert_eq!(translate("&lH&Q!&", 4), "H!  ");
        assert_eq!(translate("&l&f", 3), "TES");
        assert_eq!(translate("&r&f", 3), "TXT");
        assert_eq!(translate("&cé😀", 4), " é😀 ");
        assert_eq!(
            translate("&p+999999999999999999999999999999999", 2).len(),
            2
        );
    }

    #[test]
    fn print_lines_preserve_edit_rows_and_do_not_change_the_selection() {
        let mut np = note("one two threeee\r\n\r\nend\r");
        let paper = check_margins(&np.setup.page_settings()).unwrap();
        np.ed.select_all();
        np.wrap = true;
        np.text_area.set(Rect::new(0, 0, 40, 180));
        assert_eq!(
            np.print_lines(&paper).unwrap(),
            ["one ", "two ", "three", "ee", "", "end", ""]
        );
        np.wrap = false;
        assert_eq!(
            np.print_lines(&paper).unwrap(),
            ["one two threeee", "", "end", ""]
        );
        assert_eq!(np.ed.selected(), np.ed.text);
        assert!(!np.dirty());
    }

    #[test]
    fn page_setup_commits_only_valid_values_and_prints_with_saved_margins() {
        let mut np = note("a".repeat(83));
        let send = |np: &mut Notepad, e| np.event(e, 600, 340);
        let key = |np: &mut Notepad, k| send(np, Event::Key(k, Mods::default()));
        let open = |np: &mut Notepad| {
            send(np, Event::Command("page_setup"));
            key(np, Key::Tab);
            key(np, Key::Tab);
        };
        open(&mut np);
        send(&mut np, Event::Text("9".into()));
        assert!(matches!(key(&mut np, Key::Enter), Action::Message(..)));
        assert_eq!(np.setup.page_settings()[2], ".75");
        send(&mut np, Event::Text("1".into()));
        key(&mut np, Key::Enter);
        open(&mut np);
        send(&mut np, Event::Text("2".into()));
        key(&mut np, Key::Escape);
        let settings = np.setup.page_settings();
        assert_eq!(settings[2], "1");
        let paper = check_margins(&settings).unwrap();
        assert_eq!(paper.columns, 81);
        assert_eq!(
            np.print_lines(&paper).unwrap(),
            ["a".repeat(81), "aa".into()]
        );
    }

    #[test]
    fn reject_empty_and_oversized_jobs_before_rasterizing() {
        assert!(note("").print_job().is_err());
        let paper = check_margins(&Notepad::default().setup.page_settings()).unwrap();
        let last = MAX_PAGES * paper.rows;
        let np = note("\n".repeat(last - 1));
        assert_eq!(np.print_lines(&paper).unwrap().len(), last);
        let err = note("\n".repeat(last)).print_job().unwrap_err();
        assert!(err.contains(&MAX_PAGES.to_string()));
        assert!(
            note("x".repeat(last * paper.columns + 1))
                .print_job()
                .is_err()
        );
    }

    // Verify actual page bytes after the shared PrintJob compressor. No
    // host print panel, printer connection or filesystem output is needed.
    fn check_raster(pdf: &[u8], index: usize, expected: &Canvas) {
        let image = b"/Filter /FlateDecode";
        let start = pdf
            .windows(image.len())
            .enumerate()
            .filter(|(_, bytes)| *bytes == image)
            .nth(index)
            .unwrap()
            .0;
        let stream = b"\nstream\n";
        let offset = pdf[start..]
            .windows(stream.len())
            .position(|v| v == stream)
            .unwrap()
            + stream.len();
        let mut rgb = Vec::new();
        flate2::read::ZlibDecoder::new(&pdf[start + offset..])
            .read_to_end(&mut rgb)
            .unwrap();
        assert_eq!(rgb.len(), expected.pixels.len() * 3);
        for (i, (&color, pixel)) in expected.pixels.iter().zip(rgb.chunks_exact(3)).enumerate() {
            assert_eq!(pixel, &color.to_be_bytes()[1..], "page {index}, pixel {i}");
        }
    }

    #[test]
    fn np_print_exact_page_break_and_continued_long_line() {
        let mut np = note(format!("{}{}", "\r\n".repeat(56), "x".repeat(84)));
        np.file = Some("/Documents/path/to/File.txt".into());
        assert_eq!(np.print_job().unwrap().len(), 1);
        np.ed.text.push_str("A\tB");
        let job = np.np_print(NOW).unwrap();
        assert_eq!(job.len(), 2);
        let doc = job.finish().unwrap();
        assert_eq!(doc.title, "Notepad - FILE.TXT");
        for (i, footer) in ["Page 1", "Page 2"].into_iter().enumerate() {
            let mut page = blank();
            page.text(376, 9, "FILE.TXT", Font::Fixed, BLACK);
            page.text(384, 1017, footer, Font::Fixed, BLACK);
            if i == 0 {
                page.text(72, 921, &"x".repeat(84), Font::Fixed, BLACK);
            } else {
                page.text(72, 81, "A       B", Font::Fixed, BLACK);
            }
            check_raster(&doc.pdf, i, &page);
        }
    }
}
