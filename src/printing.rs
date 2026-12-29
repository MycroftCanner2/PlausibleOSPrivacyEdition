//! WIN31/CORE/GDI/PRNTCTL.C. The Mac PDF backend replaces OEMControl.
//! GDI printer device for a 96 dpi, U.S. Letter page. The app renders into
//! a fresh device canvas per page, just as it would between StartPage and
//! EndPage. Compress each raster immediately and retain only the resulting
//! PDF. No shell, temporary document, print queue or spool file is involved.
use crate::gdi::{Canvas, WHITE};
use flate2::{Compression, write::ZlibEncoder};
use std::io::Write;

pub const DPI: i32 = 96;
pub const PAGE_W: i32 = DPI * 17 / 2;
pub const PAGE_H: i32 = DPI * 11;
pub const MAX_PAGES: usize = 256;
const MAX_BYTES: usize = 64 * 1024 * 1024;

pub fn blank() -> Canvas {
    let mut page = Canvas::new(PAGE_W, PAGE_H);
    page.clear(WHITE);
    page
}

#[derive(Clone, Debug)]
pub struct PrintDocument {
    pub title: String,
    pub pdf: Vec<u8>,
}

#[derive(Debug)]
pub struct PrintJob {
    doc: PrintDocument,
    offsets: Vec<usize>,
    aborted: Option<String>,
}

impl PrintJob {
    pub fn new(title: impl Into<String>) -> Self {
        let title: String = title
            .into()
            .chars()
            .filter(|c| !c.is_control())
            .take(255)
            .collect();
        Self {
            doc: PrintDocument {
                title: if title.trim().is_empty() {
                    "Untitled".into()
                } else {
                    title
                },
                pdf: b"%PDF-1.4\n%\xD0\xD4\xC5\xD8\n".to_vec(),
            },
            // Reserve 1 for the catalog and 2 for the page tree. Each
            // subsequent group is a page, content stream, and RGB image.
            offsets: vec![0; 3],
            aborted: None,
        }
    }

    pub fn len(&self) -> usize {
        (self.offsets.len() - 3) / 3
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn object(&mut self, id: usize) {
        if id == self.offsets.len() {
            self.offsets.push(self.doc.pdf.len());
        } else {
            self.offsets[id] = self.doc.pdf.len();
        }
        writeln!(self.doc.pdf, "{id} 0 obj").unwrap();
    }

    fn stream(&mut self, data: &[u8]) {
        writeln!(self.doc.pdf, "/Length {} >>\nstream", data.len()).unwrap();
        self.doc.pdf.extend_from_slice(data);
        self.doc.pdf.extend_from_slice(b"\nendstream\nendobj\n");
    }

    /// A failed page aborts the entire job, including completed pages.
    pub fn push(&mut self, page: &Canvas) -> Result<(), String> {
        if let Some(error) = &self.aborted {
            return Err(error.clone());
        }
        if let Err(error) = self.end_page(page) {
            self.abort_document(error.clone());
            return Err(error);
        }
        Ok(())
    }

    fn abort_document(&mut self, error: String) {
        self.doc.pdf = Vec::new();
        self.offsets.truncate(3);
        self.aborted = Some(error);
    }

    fn end_page(&mut self, page: &Canvas) -> Result<(), String> {
        if self.len() >= MAX_PAGES {
            return Err(format!(
                "Please print fewer than {} pages at once.",
                MAX_PAGES + 1
            ));
        }
        if (page.w, page.h) != (PAGE_W, PAGE_H) || page.pixels.len() != (PAGE_W * PAGE_H) as usize {
            return Err("The page does not match the paper size.".into());
        }
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::fast());
        let mut row = [0_u8; PAGE_W as usize * 3];
        for pixels in page.pixels.chunks_exact(PAGE_W as usize) {
            for (dst, p) in row.chunks_exact_mut(3).zip(pixels) {
                dst.copy_from_slice(&p.to_be_bytes()[1..]);
            }
            encoder.write_all(&row).map_err(|e| e.to_string())?;
        }
        let image = encoder.finish().map_err(|e| e.to_string())?;
        if self.doc.pdf.len() + image.len() > MAX_BYTES {
            return Err("This print job exceeds 64 MB. Print a smaller document.".into());
        }
        let id = self.offsets.len();
        self.object(id);
        writeln!(self.doc.pdf,
            "<< /Type /Page /Parent 2 0 R /Resources << /XObject << /Raster {} 0 R >> >> /Contents {} 0 R >>\nendobj",
            id+2,id+1).unwrap();
        self.object(id + 1);
        self.doc.pdf.extend_from_slice(b"<< ");
        self.stream(b"q 612 0 0 792 0 0 cm /Raster Do Q");
        self.object(id + 2);
        write!(self.doc.pdf, "<< /Type /XObject /Subtype /Image /Width {PAGE_W} /Height {PAGE_H} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Interpolate false /Filter /FlateDecode ").unwrap();
        self.stream(&image);
        Ok(())
    }

    pub fn finish(mut self) -> Result<PrintDocument, String> {
        if let Some(error) = self.aborted {
            return Err(error);
        }
        let count = self.len();
        if count == 0 {
            return Err("There is nothing to print.".into());
        }
        self.object(1);
        self.doc
            .pdf
            .extend_from_slice(b"<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");
        self.object(2);
        let pdf = &mut self.doc.pdf;
        write!(
            pdf,
            "<< /Type /Pages /MediaBox [0 0 612 792] /Count {count} /Kids ["
        )
        .unwrap();
        for id in (3..self.offsets.len()).step_by(3) {
            write!(pdf, " {id} 0 R").unwrap();
        }
        pdf.extend_from_slice(b" ] >>\nendobj\n");
        let start = pdf.len();
        let size = self.offsets.len();
        writeln!(pdf, "xref\n0 {size}\n0000000000 65535 f ").unwrap();
        for offset in &self.offsets[1..] {
            writeln!(pdf, "{offset:010} 00000 n ").unwrap();
        }
        writeln!(
            pdf,
            "trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{start}\n%%EOF"
        )
        .unwrap();
        if self.doc.pdf.len() > MAX_BYTES {
            return Err("This print job exceeds 64 MB. Print a smaller document.".into());
        }
        Ok(self.doc)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::read::ZlibDecoder;
    use std::io::Read;

    fn at(data: &[u8], marker: &[u8]) -> usize {
        data.windows(marker.len())
            .position(|window| window == marker)
            .expect("PDF marker")
    }

    #[test]
    fn page_tree_and_xref_point_to_complete_rgb_rasters() {
        let mut job = PrintJob::new("Résumé \0\n (private)");
        assert!(job.is_empty());
        let mut page = blank();
        for color in [0x00127ac5, 0x00ffee22] {
            page.pixels[0] = color;
            *page.pixels.last_mut().unwrap() = color ^ 0xffffff;
            job.push(&page).unwrap();
        }
        assert_eq!(job.len(), 2);
        let document = job.finish().unwrap();
        let pdf = &document.pdf;
        assert!(pdf.starts_with(b"%PDF-1.4"));
        assert!(pdf.ends_with(b"%%EOF\n"));
        assert!(!document.title.contains(['\0', '\n']));
        assert!(!pdf.windows(7).any(|w| w == b"private"));
        let offset = at(pdf, b"startxref\n") + 10;
        let xref: usize = std::str::from_utf8(&pdf[offset..])
            .unwrap()
            .lines()
            .next()
            .unwrap()
            .parse()
            .unwrap();
        let mut lines = std::str::from_utf8(&pdf[xref..]).unwrap().lines();
        assert_eq!(lines.next(), Some("xref"));
        assert_eq!(lines.next(), Some("0 9"));
        assert_eq!(lines.next(), Some("0000000000 65535 f "));
        let mut objects = Vec::new();
        for id in 1..9 {
            let line = lines.next().unwrap();
            let pos: usize = line[..10].parse().unwrap();
            assert_eq!(&line[10..], " 00000 n ");
            let body = &pdf[pos..];
            assert!(body.starts_with(format!("{id} 0 obj\n").as_bytes()));
            objects.push(body);
        }
        assert!(objects[1].starts_with(
            b"2 0 obj\n<< /Type /Pages /MediaBox [0 0 612 792] /Count 2 /Kids [ 3 0 R 6 0 R ]"
        ));
        for (object, color) in [
            (objects[4], [0x12, 0x7a, 0xc5]),
            (objects[7], [0xff, 0xee, 0x22]),
        ] {
            let start = at(object, b"stream\n") + 7;
            let end = at(object, b"\nendstream");
            let header = std::str::from_utf8(&object[..start]).unwrap();
            assert!(header.contains(&format!("/Length {} >>", end - start)));
            let mut flat = Vec::new();
            ZlibDecoder::new(&object[start..end])
                .read_to_end(&mut flat)
                .unwrap();
            assert_eq!(flat.len(), (PAGE_W * PAGE_H * 3) as usize);
            assert_eq!(&flat[..3], &color);
            assert!(flat[3..flat.len() - 3].iter().all(|&p| p == 255));
            assert_eq!(&flat[flat.len() - 3..], &color.map(|p| p ^ 255));
        }
    }

    #[test]
    fn no_empty_or_partial_jobs_and_no_duplicate_objects_after_an_error() {
        let mut job = PrintJob::new("");
        assert!(job.push(&Canvas::new(16, 16)).is_err());
        assert!(job.finish().is_err());
        let mut job = PrintJob::new("Untitled");
        let mut page = blank();
        job.push(&page).unwrap();
        assert_eq!(job.len(), 1);
        page.pixels.pop();
        assert!(job.push(&page).is_err());
        assert_eq!(job.len(), 0);
        assert!(job.push(&blank()).is_err());
        assert!(job.finish().is_err());
        let mut job = PrintJob::new("Limits");
        job.offsets.resize(3 + 3 * MAX_PAGES, 0);
        assert!(job.push(&blank()).is_err());
    }
}
