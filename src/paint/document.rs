//! Paintbrush works on opaque RGB pixels. Preserve the original file unless the
//! decoded pixels can be saved without flattening or lossy recompression.
use super::*;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, RgbImage};
use std::collections::VecDeque;
use std::io::Cursor;

pub(super) const MAX_SIDE: i32 = 8192;
pub(super) const MAX_PIXELS: i32 = 12 * 1024 * 1024;
const MAX_HISTORY_PIXELS: usize = 24 * 1024 * 1024;
const MAX_HISTORY_STEPS: usize = 64;

pub(super) fn acceptable(w: i32, h: i32) -> bool {
    (1..=MAX_SIDE).contains(&w) && (1..=MAX_SIDE).contains(&h) && w * h <= MAX_PIXELS
}

pub(super) fn blank(w: i32, h: i32, color: Color) -> Canvas {
    let mut page = Canvas::new(w, h);
    page.clear(color);
    page
}

type Snapshot = (u64, bool, Canvas);

pub(super) struct Document {
    pub(super) page: Canvas,
    pub(super) path: Option<PathBuf>,
    pub(super) name: String,
    pub(super) mono: bool,
    pub(super) indexed: bool,
    before: Option<(bool, Canvas)>,
    undo: VecDeque<Snapshot>,
    redo: VecDeque<Snapshot>,
    revision: u64,
    clean_revision: u64,
    next_revision: u64,
}

impl Default for Document {
    fn default() -> Self {
        // INITGLOB.C subtracts the VGA caption and menu heights.
        Self::new(blank(640, 442, WHITE), None, "Untitled.bmp".into())
    }
}

impl Document {
    fn new(page: Canvas, path: Option<PathBuf>, name: String) -> Self {
        Self {
            page,
            path,
            name,
            mono: false,
            indexed: false,
            before: None,
            undo: VecDeque::new(),
            redo: VecDeque::new(),
            revision: 0,
            clean_revision: 0,
            next_revision: 1,
        }
    }

    pub(super) fn dirty(&self) -> bool {
        self.revision != self.clean_revision || self.pending_change()
    }

    fn pending_change(&self) -> bool {
        self.before.as_ref().is_some_and(|(mono, old)| {
            *mono != self.mono
                || old.w != self.page.w
                || old.h != self.page.h
                || old.pixels != self.page.pixels
        })
    }

    pub(super) fn begin(&mut self) {
        debug_assert!(self.before.is_none());
        self.before = Some((self.mono, self.page.clone()));
    }

    /// Preview drawing gestures on the page itself. Always redraw from the
    /// untouched snapshot, even when the source and destination overlap.
    pub(super) fn restore_preview(&mut self) {
        if let Some((_, before)) = &self.before {
            self.page.pixels.copy_from_slice(&before.pixels);
        }
    }

    pub(super) fn cancel(&mut self) {
        if let Some((mono, original)) = self.before.take() {
            self.mono = mono;
            self.page = original;
        }
    }

    pub(super) fn commit(&mut self) {
        if self.mono && self.before.is_some() {
            let width = self.page.w as usize;
            for (i, c) in self.page.pixels.iter_mut().enumerate() {
                *c = mono_pixel(*c, (i % width) as i32, (i / width) as i32);
            }
        }
        if self.pending_change() {
            let (mono, before) = self.before.take().unwrap();
            self.undo.push_back((self.revision, mono, before));
            self.redo.clear();
            self.revision = self.next_revision;
            self.next_revision += 1;
            self.trim();
        } else {
            self.before = None;
        }
    }

    fn trim(&mut self) {
        let mut total: usize = self
            .undo
            .iter()
            .chain(&self.redo)
            .map(|(_, _, c)| c.pixels.len())
            .sum();
        while self.undo.len() + self.redo.len() > MAX_HISTORY_STEPS || total > MAX_HISTORY_PIXELS {
            let stack = if self.undo.len() >= self.redo.len() {
                &mut self.undo
            } else {
                &mut self.redo
            };
            if let Some((_, _, old)) = stack.pop_front() {
                total -= old.pixels.len();
            }
        }
    }

    pub(super) fn can_undo(&self) -> bool {
        self.before.is_some() || !self.undo.is_empty()
    }
    pub(super) fn can_redo(&self) -> bool {
        self.before.is_none() && !self.redo.is_empty()
    }

    pub(super) fn step(&mut self, redo: bool) {
        let (from, to) = if redo {
            (&mut self.redo, &mut self.undo)
        } else {
            (&mut self.undo, &mut self.redo)
        };
        if let Some((revision, mono, canvas)) = from.pop_back() {
            to.push_back((
                self.revision,
                self.mono,
                std::mem::replace(&mut self.page, canvas),
            ));
            self.mono = mono;
            self.revision = revision;
            self.trim();
        }
    }

    pub(super) fn read(path: &Path) -> Result<Self, String> {
        let bytes = crate::kernel::read_file(path, 96 * 1024 * 1024)?;
        // MENUCMD.C identifies PCX/MSP by signature before extension.
        if bytes.first() == Some(&10) {
            let (page, mono) = pcx::decode(&bytes)?;
            return Ok(Self::legacy(path, page, mono, "pcx"));
        }
        if msp::recognizable(&bytes) {
            let page = msp::decode(&bytes)?;
            return Ok(Self::legacy(path, page, true, "msp"));
        }
        let reader = ImageReader::new(Cursor::new(bytes))
            .with_guessed_format()
            .map_err(|e| e.to_string())?;
        let format = match reader.format() {
            Some(f @ (ImageFormat::Bmp | ImageFormat::Png | ImageFormat::Jpeg)) => f,
            _ => return Err("Select a BMP, PNG, JPEG, PCX or MSP picture.".into()),
        };
        let decoder = reader.into_decoder().map_err(|e| e.to_string())?;
        let (w, h) = decoder.dimensions();
        if !acceptable(w as i32, h as i32) {
            return Err(
                "This picture is too large. The limit is 12 megapixels and 8192 pixels per side."
                    .into(),
            );
        }
        let high_depth =
            decoder.color_type().bytes_per_pixel() > decoder.color_type().channel_count();
        let rgba = DynamicImage::from_decoder(decoder)
            .map_err(|e| e.to_string())?
            .into_rgba8();
        let mut page = Canvas::new(w as i32, h as i32);
        let mut export = high_depth || save_format(path).ok() != Some(format);
        for (dst, pixel) in page.pixels.iter_mut().zip(rgba.pixels()) {
            let [r, g, b, a] = pixel.0;
            export |= a < 255;
            let white_matte = |channel: u8| 255 - ((255 - channel as u32) * a as u32 + 127) / 255;
            *dst = (white_matte(r) << 16) | (white_matte(g) << 8) | white_matte(b);
        }
        let name = if export {
            format!(
                "{} - Copy.png",
                path.file_stem().unwrap_or_default().to_string_lossy()
            )
        } else {
            path.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        };
        Ok(Self::new(page, (!export).then(|| path.to_owned()), name))
    }

    fn legacy(path: &Path, page: Canvas, mono: bool, format: &str) -> Self {
        let original = path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case(format));
        let name = if original {
            path.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        } else {
            format!(
                "{} - Copy.bmp",
                path.file_stem().unwrap_or_default().to_string_lossy()
            )
        };
        let mut doc = Self::new(page, original.then(|| path.to_owned()), name);
        doc.mono = mono;
        doc.indexed = format == "pcx";
        doc
    }

    pub(super) fn write(&mut self, path: &Path) -> Result<(), String> {
        write_image(path, &self.page)?;
        self.name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        self.path = Some(path.to_owned());
        self.clean_revision = self.revision;
        Ok(())
    }
}

fn save_format(path: &Path) -> Result<ImageFormat, String> {
    match path
        .extension()
        .and_then(|s| s.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("bmp") => Ok(ImageFormat::Bmp),
        Some("png") => Ok(ImageFormat::Png),
        _ => Err("Use a .bmp, .png, .pcx or .msp filename for this picture.".into()),
    }
}

pub(super) fn write_image(path: &Path, page: &Canvas) -> Result<(), String> {
    if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("pcx"))
    {
        let bytes = pcx::encode(page)?;
        return crate::kernel::write_file(path, &bytes);
    }
    if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("msp"))
    {
        let bytes = msp::encode(page)?;
        return crate::kernel::write_file(path, &bytes);
    }
    let format = save_format(path)?;
    let mut rgb = RgbImage::new(page.w as u32, page.h as u32);
    for (dst, &color) in rgb.pixels_mut().zip(&page.pixels) {
        *dst = image::Rgb([(color >> 16) as u8, (color >> 8) as u8, color as u8]);
    }
    let mut bytes = Cursor::new(Vec::new());
    rgb.write_to(&mut bytes, format)
        .map_err(|err| err.to_string())?;
    crate::kernel::write_file(path, bytes.get_ref())?;
    Ok(())
}

/// SAVECOLR.C SaveColr. COLORhdr is 50 bytes with the makefile's -Zp
/// packing: 'C', Win16 int (28), 47 reserved zeros. DWORD COLORREF is
/// stored as red, green, blue, zero in file byte order.
pub(super) fn save_palette(path: &Path, palette: &[Color; 28]) -> Result<(), String> {
    if !path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("pal"))
    {
        return Err("Use a .pal filename for Paintbrush colors.".into());
    }
    let mut data = [0u8; 162];
    data[0] = b'C';
    data[1] = 28;
    for (dst, &value) in data[50..].chunks_exact_mut(4).zip(palette) {
        dst.copy_from_slice(&[(value >> 16) as u8, (value >> 8) as u8, value as u8, 0]);
    }
    crate::kernel::write_file(path, &data)
}

/// LOADCOLR.C LoadColr validates the complete header and payload before
/// installing any entries, so a short read cannot partially replace colors.
pub(super) fn read_palette(path: &Path) -> Result<[Color; 28], String> {
    let data = crate::kernel::read_file(path, 162)?;
    if data.len() != 162 || data[..3] != [b'C', 28, 0] {
        return Err("This is not a 28-color Windows Paintbrush palette.".into());
    }
    let mut palette = [0; 28];
    for (dst, src) in palette.iter_mut().zip(data[50..].chunks_exact(4)) {
        *dst = (src[0] as Color) << 16 | (src[1] as Color) << 8 | src[2] as Color;
    }
    Ok(palette)
}
