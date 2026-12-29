//! APPS/CLIPBRD/CLIPBRD.H, CLIPFILE.C and CLIPBRD.C::RenderFormat.
//! Win16 used -Zp (one-byte packing), so each entry is 2 + 4 + 4 + 79.
//! Keep unsupported formats as opaque bytes on Save As. Never ask the
//! host to register an external clipboard owner or execute a metafile.

use crate::gdi::{BLACK, Canvas, Color, PALETTE, WHITE};
use image::{DynamicImage, ImageDecoder, codecs::bmp::BmpDecoder};
use std::ops::Range;

const ID: u16 = 0xc350;
const HEADER: usize = 4;
const RECORD: usize = 89;
pub(super) const MAX_BYTES: usize = 48 * 1024 * 1024;
const MAX_TEXT_BYTES: usize = 16 * 1024 * 1024;
const MAX_PIXELS: usize = 12 * 1024 * 1024;
const INVALID: &str =
    "The selected file is not in the correct format for use with Clipboard Viewer.";

#[derive(Default)]
pub(super) struct Clip {
    pub bytes: Vec<u8>,
    formats: Vec<(u16, Range<usize>)>,
}

pub(super) enum Content {
    Empty,
    Text(String),
    Image(Canvas),
    Palette(Vec<Color>),
    Unsupported(&'static str),
}

pub(super) const TEXT: u16 = 1;
pub(super) const BITMAP: u16 = 2;
pub(super) const SYLK: u16 = 4;
pub(super) const DIF: u16 = 5;
pub(super) const TIFF: u16 = 6;
pub(super) const OEM_TEXT: u16 = 7;
pub(super) const DIB: u16 = 8;
pub(super) const CF_PALETTE: u16 = 9;
pub(super) const PENDATA: u16 = 10;
pub(super) const RIFF: u16 = 11;
pub(super) const WAVE: u16 = 12;
pub(super) const UNICODE: u16 = 13;
pub(super) const DSP_TEXT: u16 = 0x81;
pub(super) const DSP_BITMAP: u16 = 0x82;

impl Clip {
    // CLIPFILE.C ReadClipboardFromFile. Validate the directory and every
    // data range before changing the active viewer document.
    pub fn parse(bytes: Vec<u8>) -> Result<Self, String> {
        if bytes.len() < HEADER || bytes.len() > MAX_BYTES || word(&bytes, 0) != ID {
            return Err(INVALID.into());
        }
        let count = word(&bytes, 2) as usize;
        let end = HEADER + RECORD * count;
        if count > 100 || end > bytes.len() {
            return Err(INVALID.into());
        }
        let mut formats = Vec::with_capacity(count);
        for record in bytes[HEADER..end].chunks_exact(RECORD) {
            let id = word(record, 0);
            let n = long(record, 2);
            let start = long(record, 6);
            let stop = start.checked_add(n).ok_or(INVALID)?;
            if start < end
                || stop > bytes.len()
                || (matches!(id, TEXT | DSP_TEXT | OEM_TEXT | UNICODE) && n > MAX_TEXT_BYTES)
            {
                return Err(INVALID.into());
            }
            formats.push((id, start..stop));
        }
        Ok(Self { bytes, formats })
    }

    // SaveClipboardData + WriteFormatBlock + WriteDataBlock. Old applications
    // expect Windows line endings and an ANSI text block terminated with NUL.
    // A second Unicode block preserves characters CP1252 cannot represent.
    pub fn from_text(text: &str) -> Result<Self, String> {
        if text.is_empty() {
            return Ok(Self::default());
        }
        if text.len() > MAX_TEXT_BYTES {
            return Err("Clipboard text is too large.".into());
        }
        if text.contains('\0') {
            return Err("The clipboard text contains a nul character.".into());
        }
        let mut ansi = Vec::with_capacity(text.len() + 1);
        let mut loss = false;
        let mut prev = None;
        for c in text.chars() {
            if c == '\n' && prev != Some('\r') {
                ansi.push(b'\r');
            }
            prev = Some(c);
            ansi.push(encode_byte(c).unwrap_or_else(|| {
                loss = true;
                b'?'
            }));
        }
        ansi.push(0);
        let mut formats = vec![(TEXT, "&Text", ansi)];
        if loss {
            if text.encode_utf16().count() * 2 + 2 + formats[0].2.len() + HEADER + RECORD * 2
                > MAX_BYTES
            {
                return Err("Clipboard text is too large.".into());
            }
            let utf16 = text
                .encode_utf16()
                .chain([0])
                .flat_map(u16::to_le_bytes)
                .collect::<Vec<_>>();
            formats.push((UNICODE, "Unicode Text", utf16));
        }
        Self::pack(formats)
    }

    // CF_DIB holds a BITMAPINFOHEADER immediately followed by BGR data.
    // Keep truecolor intact on macOS round trips. DIB scanlines are
    // bottom-up, including zero padding to the next DWORD boundary.
    pub fn from_bitmap(c: &Canvas) -> Result<Self, String> {
        if !(1..=8192).contains(&c.w)
            || !(1..=8192).contains(&c.h)
            || c.pixels.len() > MAX_PIXELS
            || c.pixels.len() != (c.w * c.h) as usize
        {
            return Err("Invalid clipboard bitmap dimensions.".into());
        }
        let stride = (c.w as usize * 3 + 3) & !3;
        let size = stride * c.h as usize;
        let mut dib = vec![0; 40 + size];
        dib[..4].copy_from_slice(&40_u32.to_le_bytes());
        dib[4..8].copy_from_slice(&c.w.to_le_bytes());
        dib[8..12].copy_from_slice(&c.h.to_le_bytes());
        dib[12..14].copy_from_slice(&1_u16.to_le_bytes());
        dib[14..16].copy_from_slice(&24_u16.to_le_bytes());
        dib[20..24].copy_from_slice(&(size as u32).to_le_bytes());
        for (src, dst) in c
            .pixels
            .chunks_exact(c.w as usize)
            .rev()
            .zip(dib[40..].chunks_exact_mut(stride))
        {
            for (color, pixel) in src.iter().zip(dst.chunks_exact_mut(3)) {
                pixel.copy_from_slice(&color.to_le_bytes()[..3]);
            }
        }
        Self::pack(vec![(DIB, "&DIB Bitmap", dib)])
    }

    fn pack(formats: Vec<(u16, &str, Vec<u8>)>) -> Result<Self, String> {
        let mut bytes = vec![0; HEADER + RECORD * formats.len()];
        bytes[..2].copy_from_slice(&ID.to_le_bytes());
        bytes[2..4].copy_from_slice(&(formats.len() as u16).to_le_bytes());
        for (idx, (id, name, data)) in formats.into_iter().enumerate() {
            let offset = bytes.len() as u32;
            let start = HEADER + idx * RECORD;
            let header = &mut bytes[start..start + RECORD];
            header[..2].copy_from_slice(&id.to_le_bytes());
            header[2..6].copy_from_slice(&(data.len() as u32).to_le_bytes());
            header[6..10].copy_from_slice(&offset.to_le_bytes());
            header[10..10 + name.len()].copy_from_slice(name.as_bytes());
            bytes.extend_from_slice(&data);
        }
        Self::parse(bytes)
    }

    pub fn is_empty(&self) -> bool {
        self.formats.is_empty()
    }
    pub fn has(&self, format: u16) -> bool {
        self.formats.iter().any(|(id, _)| *id == format)
    }

    // GetBestFormat: DSPTEXT precedes CF_TEXT and CF_OEMTEXT. Modern
    // Unicode takes precedence over the lossy ANSI fallback if present.
    pub fn display(&self, format: Option<u16>) -> Content {
        if self.is_empty() {
            return Content::Empty;
        }
        let fmt = format.or_else(|| {
            [
                DSP_TEXT, DSP_BITMAP, UNICODE, TEXT, OEM_TEXT, BITMAP, DIB, CF_PALETTE, RIFF, WAVE,
                PENDATA, SYLK, DIF, TIFF,
            ]
            .into_iter()
            .find(|&id| self.has(id))
        });
        let Some((id, span)) = self.formats.iter().find(|(id, _)| Some(*id) == fmt) else {
            return Content::Unsupported(
                "<Cannot display. Data in Clipboard is in an unknown format.>",
            );
        };
        let bytes = &self.bytes[span.clone()];
        let invalid = Content::Unsupported("<Cannot display. Data in Clipboard not valid.>");
        match *id {
            TEXT | DSP_TEXT | OEM_TEXT => Content::Text(
                bytes
                    .iter()
                    .copied()
                    .take_while(|&b| b != 0)
                    .map(|b| {
                        if *id == OEM_TEXT && b >= 128 {
                            OEM_HIGH[b as usize - 128]
                        } else {
                            ansi_byte(b)
                        }
                    })
                    .collect(),
            ),
            UNICODE => {
                let words = bytes
                    .chunks_exact(2)
                    .map(|b| word(b, 0))
                    .take_while(|&u| u != 0);
                char::decode_utf16(words)
                    .collect::<Result<String, _>>()
                    .map_or(invalid, Content::Text)
            }
            DIB => decode_dib(bytes).unwrap_or(invalid),
            BITMAP | DSP_BITMAP => decode_bitmap(bytes).unwrap_or_else(|| {
                if format.is_none() && self.has(DIB) {
                    self.display(Some(DIB))
                } else {
                    invalid
                }
            }),
            CF_PALETTE => decode_palette(bytes).unwrap_or(invalid),
            RIFF | WAVE | PENDATA | SYLK | DIF | TIFF => {
                Content::Unsupported("<Cannot display. Data in Clipboard is in binary format.>")
            }
            _ => invalid,
        }
    }
}

fn word(data: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([data[i], data[i + 1]])
}
fn long(data: &[u8], i: usize) -> usize {
    u32::from_le_bytes(data[i..i + 4].try_into().unwrap()) as usize
}

// CLIPFILE.C WriteDataBlock and CLIPBRD.C RenderFormat write/read the
// 14-byte WIN16 BITMAP. Ignore the stale four-byte segmented bmBits pointer.
// CORE/GDI/OBJMAN.ASM CBitmapIndirect30 and GDIINQ1.ASM BitmapBits50/200
// use different layouts on either side of the 64 KiB segment boundary.
fn decode_bitmap(bytes: &[u8]) -> Option<Content> {
    let bits = bytes.get(14..)?;
    let (w, h) = (usize::from(word(bytes, 2)), usize::from(word(bytes, 4)));
    let stride = usize::from(word(bytes, 6));
    let planes = usize::from(bytes[8]);
    if word(bytes, 0) != 0
        || !(1..=8192).contains(&w)
        || !(1..=8192).contains(&h)
        || w * h > MAX_PIXELS
        || bytes[9] != 1
        || !matches!(planes, 1 | 4)
        || stride != w.div_ceil(16) * 2
        || bits.len() != stride * h * planes
    {
        return None;
    }
    let mut bitmap = Canvas::new(w as i32, h as i32);
    let huge = bits.len() > 0x10000;
    for (y, row) in bitmap.pixels.chunks_exact_mut(w).enumerate() {
        for (x, px) in row.iter_mut().enumerate() {
            let mut index = 0;
            for plane in 0..planes {
                let line = if huge {
                    plane * h + y
                } else {
                    y * planes + plane
                };
                if bits[line * stride + x / 8] & (0x80 >> (x & 7)) != 0 {
                    index |= 1 << plane;
                }
            }
            *px = if planes == 1 {
                [BLACK, WHITE][index]
            } else {
                PALETTE[index]
            };
        }
    }
    Some(Content::Image(bitmap))
}

fn decode_palette(bytes: &[u8]) -> Option<Content> {
    let entries = bytes.get(4..)?;
    let n = usize::from(word(bytes, 2));
    if word(bytes, 0) != 0x300 || n == 0 || entries.len() != n * 4 {
        return None;
    }
    let colors = entries
        .chunks_exact(4)
        .map(|p| Color::from_be_bytes([0, p[0], p[1], p[2]]))
        .collect();
    Some(Content::Palette(colors))
}

// FShowDIBitmap. The DIB starts at BITMAPINFO, without a file header.
// Validate dimensions before allocating output, even when compressed.
fn decode_dib(bytes: &[u8]) -> Option<Content> {
    let decoder = BmpDecoder::new_without_file_header(std::io::Cursor::new(bytes)).ok()?;
    let (w, h) = decoder.dimensions();
    if w == 0 || h == 0 || w > 8192 || h > 8192 || w * h > MAX_PIXELS as u32 {
        return None;
    }
    let rgb = DynamicImage::from_decoder(decoder).ok()?.into_rgb8();
    let mut c = Canvas::new(w as i32, h as i32);
    for (p, color) in rgb.pixels().zip(&mut c.pixels) {
        *color = u32::from_be_bytes([0, p[0], p[1], p[2]]);
    }
    Some(Content::Image(c))
}

const ANSI_HIGH: [char; 32] = [
    '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}',
    '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
];
fn ansi_byte(b: u8) -> char {
    if (0x80..0xa0).contains(&b) {
        ANSI_HIGH[(b - 128) as usize]
    } else {
        char::from(b)
    }
}
fn encode_byte(ch: char) -> Option<u8> {
    match ch {
        '\0'..='\u{7f}' | '\u{a0}'..='ÿ' => Some(ch as u8),
        _ => ANSI_HIGH
            .iter()
            .position(|&v| v == ch)
            .map(|i| 128 + i as u8),
    }
}

const OEM_HIGH: [char; 128] = [
    'Ç', 'ü', 'é', 'â', 'ä', 'à', 'å', 'ç', 'ê', 'ë', 'è', 'ï', 'î', 'ì', 'Ä', 'Å', 'É', 'æ', 'Æ',
    'ô', 'ö', 'ò', 'û', 'ù', 'ÿ', 'Ö', 'Ü', '¢', '£', '¥', '₧', 'ƒ', 'á', 'í', 'ó', 'ú', 'ñ', 'Ñ',
    'ª', 'º', '¿', '⌐', '¬', '½', '¼', '¡', '«', '»', '░', '▒', '▓', '│', '┤', '╡', '╢', '╖', '╕',
    '╣', '║', '╗', '╝', '╜', '╛', '┐', '└', '┴', '┬', '├', '─', '┼', '╞', '╟', '╚', '╔', '╩', '╦',
    '╠', '═', '╬', '╧', '╨', '╤', '╥', '╙', '╘', '╒', '╓', '╫', '╪', '┘', '┌', '█', '▄', '▌', '▐',
    '▀', 'α', 'ß', 'Γ', 'π', 'Σ', 'σ', 'µ', 'τ', 'Φ', 'Θ', 'Ω', 'δ', '∞', 'φ', 'ε', '∩', '≡', '±',
    '≥', '≤', '⌠', '⌡', '÷', '≈', '°', '∙', '·', '√', 'ⁿ', '²', '■', '\u{a0}',
];

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn word_aligned_monochrome_bitmap_and_invalid_layouts() {
        let mut bytes = vec![
            0, 0, 3, 0, 2, 0, 2, 0, 1, 1, 0xaa, 0xbb, 0xcc, 0xdd, 0xa0, 0xff, 0x40, 0xff,
        ];
        let Some(Content::Image(c)) = decode_bitmap(&bytes) else {
            panic!()
        };
        assert_eq!(c.pixels, [WHITE, BLACK, WHITE, BLACK, WHITE, BLACK]);
        for n in 0..bytes.len() {
            assert!(decode_bitmap(&bytes[..n]).is_none());
        }
        bytes[6] = 1;
        assert!(decode_bitmap(&bytes).is_none());
        bytes[6] = 2;
        bytes[8] = 0;
        assert!(decode_bitmap(&bytes).is_none());
    }
    #[test]
    fn windows_31_packed_directory_and_text() {
        let clip = Clip::from_text("Café\n€").unwrap();
        assert_eq!(
            &clip.bytes[..14],
            &[80, 195, 1, 0, 1, 0, 8, 0, 0, 0, 93, 0, 0, 0]
        );
        assert_eq!(&clip.bytes[93..], b"Caf\xe9\r\n\x80\0");
        assert!(matches!(clip.display(None),Content::Text(s) if s=="Café\r\n€"));
        for b in 0..=255 {
            assert_eq!(encode_byte(ansi_byte(b)), Some(b));
        }
    }
    #[test]
    fn unicode_fallback_and_opaque_roundtrip() {
        let bytes = Clip::from_text("Rust 🦀").unwrap().bytes;
        let clip = Clip::parse(bytes.clone()).unwrap();
        assert!(matches!(clip.display(None),Content::Text(s) if s=="Rust 🦀"));
        assert!(matches!(clip.display(Some(TEXT)),Content::Text(s) if s=="Rust ?"));
        let mut other = bytes;
        other[4..6].copy_from_slice(&0xc001u16.to_le_bytes());
        assert_eq!(Clip::parse(other.clone()).unwrap().bytes, other);
    }
    #[test]
    fn invalid_directory_or_data_range_is_rejected() {
        let bytes = Clip::from_text("hello").unwrap().bytes;
        for i in 0..bytes.len() {
            assert!(Clip::parse(bytes[..i].to_vec()).is_err());
        }
        for offset in [0u32, 92, 94, u32::MAX] {
            let mut damaged = bytes.clone();
            damaged[10..14].copy_from_slice(&offset.to_le_bytes());
            assert!(Clip::parse(damaged).is_err());
        }
        for (i, b) in [(0, 12), (2, 101), (6, 255)] {
            let mut damaged = bytes.clone();
            damaged[i] = b;
            assert!(Clip::parse(damaged).is_err());
        }
    }
    #[test]
    fn decodes_dib_without_file_header() {
        let image = image::RgbImage::from_pixel(2, 1, image::Rgb([255, 0, 0]));
        let mut cursor = std::io::Cursor::new(Vec::new());
        image
            .write_to(&mut cursor, image::ImageFormat::Bmp)
            .unwrap();
        assert!(
            matches!(decode_dib(&cursor.get_ref()[14..]),Some(Content::Image(c)) if c.w==2 && c.h==1 && c.pixels==[0xff0000,0xff0000])
        );
    }

    #[test]
    fn dib_round_trip_preserves_padding_orientation_and_truecolor() {
        let mut c = Canvas::new(3, 2);
        c.pixels = vec![0x800000, 0x112233, 0xabcdef, 0xffff00, 0xffffff, 0x221133];
        let clip = Clip::from_bitmap(&c).unwrap();
        assert_eq!(
            &clip.bytes[93 + 40..93 + 52],
            &[0, 255, 255, 255, 255, 255, 0x33, 0x11, 0x22, 0, 0, 0]
        );
        assert!(
            matches!(clip.display(None),Content::Image(new) if new.w==3 && new.h==2 && new.pixels==c.pixels)
        );
        assert!(Clip::from_bitmap(&Canvas::new(0, 1)).is_err());
    }
}
