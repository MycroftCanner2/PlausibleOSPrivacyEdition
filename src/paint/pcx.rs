//! WIN31/APPS/PBRUSH PCX pipeline. DHDR is exactly 128 bytes on disk.
//! Color indices are assembled from high-bit-first scan lines, with the
//! first plane providing the least significant bit of a planar index.
use super::*;
use std::collections::HashMap;

const HEADER: usize = 128;
const BAD_HEADER: &str = "Invalid Paintbrush PCX header or dimensions.";
const BAD_DATA: &str = "Invalid or incomplete PCX scan line.";
const BAD_PALETTE: &str = "Missing or incomplete PCX color table.";
const MAX_SCAN_STORAGE: usize = 64 * 1024 * 1024;

// LOADIMG.C DefColors is an array of RGBQUADs in B,G,R,0 order.
const VGA: [Color; 16] = [
    BLACK, 0x000080, 0x008000, 0x008080, 0x800000, 0x800080, 0x808000, 0x808080, 0xc0c0c0,
    0x0000ff, 0x00ff00, 0x00ffff, 0xff0000, 0xff00ff, 0xffff00, WHITE,
];

struct Header {
    width: usize,
    height: usize,
    bits: usize,
    planes: usize,
    stride: usize,
    version: u8,
}

impl Header {
    /// VALIDHDR.C ValidHdr checks the manufacturer and encoding. The Rust
    /// reader also guards reversed bounds, unsupported layouts and enormous
    /// per-plane padding before allocating any image memory.
    fn read(b: &[u8]) -> Result<Self, &'static str> {
        if b.len() < HEADER || b[0] != 10 || b[2] != 1 || !matches!(b[1], 0 | 2 | 3 | 5) {
            return Err(BAD_HEADER);
        }
        let word = |p: usize| u16::from_le_bytes([b[p], b[p + 1]]) as usize;
        let width = (word(8) + 1).checked_sub(word(4)).ok_or(BAD_HEADER)?;
        let height = (word(10) + 1).checked_sub(word(6)).ok_or(BAD_HEADER)?;
        if !document::acceptable(width as i32, height as i32) {
            return Err(BAD_HEADER);
        }
        let (bits, planes, stride) = (b[3] as usize, b[65] as usize, word(66));
        if !matches!((bits, planes), (1, 1..=4) | (2 | 4 | 8, 1)) {
            // LOADIMG.C LoadImg explicitly excludes three 8-bit planes.
            return Err("Use a monochrome or indexed PCX with at most 256 colors.");
        }
        if stride < (width * bits).div_ceil(8) || stride * planes * height > MAX_SCAN_STORAGE {
            return Err(BAD_HEADER);
        }
        Ok(Self {
            width,
            height,
            bits,
            planes,
            stride,
            version: b[1],
        })
    }

    /// LOADIMG.C BuildPalette, including the original 3-plane intensity
    /// correction and version-specific palette placement.
    fn palette(&self, bytes: &[u8]) -> Result<([Color; 256], usize), &'static str> {
        let mut colors = [BLACK; 256];
        let depth = self.bits * self.planes;
        let mut image_end = bytes.len();
        if matches!(self.version, 0 | 3) || (self.version == 2 && depth == 1) {
            if depth == 1 {
                colors[1] = WHITE;
            } else if depth < 8 {
                colors[..16].copy_from_slice(&VGA);
                if self.planes == 3 {
                    colors[8] = BLACK;
                }
            } else {
                for (i, c) in colors.iter_mut().enumerate() {
                    *c = def256_color(i as Color);
                }
            }
        } else {
            let rgb = if depth == 8 {
                image_end = bytes.len().checked_sub(769).ok_or(BAD_PALETTE)?;
                if self.version != 5 || image_end < HEADER || bytes[image_end] != 12 {
                    return Err(BAD_PALETTE);
                }
                &bytes[image_end + 1..]
            } else {
                &bytes[16..64]
            };
            for (c, triple) in colors.iter_mut().zip(rgb.chunks_exact(3)) {
                *c = u32::from_be_bytes([0, triple[0], triple[1], triple[2]]);
            }
        }
        Ok((colors, image_end))
    }
}

/// Compact equivalent of LOADIMG.C Def256Colors. Its blue component was
/// the table index, even in the final reserved block.
fn def256_color(i: Color) -> Color {
    let (r, g) = match i {
        0..=214 => ((i / 6 % 6) * 51, (i / 36) * 51),
        215..=224 => {
            let gray = [238, 221, 187, 170, 136, 119, 85, 68, 34, 17][(i - 215) as usize];
            (gray, gray)
        }
        225..=233 => (251, 255),
        234 => (160, 160),
        235 => (128, 128),
        _ => (0, 0),
    };
    r << 16 | g << 8 | i
}

/// UNPKBUFF.C UnpkBuff. A run may continue across plane boundaries of
/// one scan line. A zero length or a run beyond that line is malformed.
fn unpk_buff<'a>(mut src: &'a [u8], mut out: &mut [u8]) -> Result<&'a [u8], &'static str> {
    while !out.is_empty() {
        let (&code, remaining) = src.split_first().ok_or(BAD_DATA)?;
        let (count, value) = if code & 0xc0 == 0xc0 {
            let n = usize::from(code & 0x3f);
            if n == 0 {
                return Err(BAD_DATA);
            }
            let (&value, tail) = remaining.split_first().ok_or(BAD_DATA)?;
            src = tail;
            (n, value)
        } else {
            src = remaining;
            (1, code)
        };
        let (run, tail) = out.split_at_mut_checked(count).ok_or(BAD_DATA)?;
        run.fill(value);
        out = tail;
    }
    Ok(src)
}

pub(super) fn decode(bytes: &[u8]) -> Result<(Canvas, bool), &'static str> {
    let hdr = Header::read(bytes)?;
    let (colors, end) = hdr.palette(bytes)?;
    let mut data = &bytes[HEADER..end];
    let scan_size = hdr.stride * hdr.planes;
    if data.len() * 63 < scan_size * hdr.height {
        return Err(BAD_DATA);
    }
    let mut scan = vec![0; scan_size];
    let mut image = Canvas::new(hdr.width as i32, hdr.height as i32);
    for row in image.pixels.chunks_exact_mut(hdr.width) {
        data = unpk_buff(data, &mut scan)?;
        for (x, pixel) in row.iter_mut().enumerate() {
            let index = if hdr.planes == 1 {
                let bit = x * hdr.bits;
                (usize::from(scan[bit / 8]) >> (8 - hdr.bits - bit % 8)) & ((1 << hdr.bits) - 1)
            } else {
                // LOADIMG.C PlanarToChunky gives missing intensity bits
                // a value of one when the file contains only three planes.
                let mut idx = if hdr.planes == 3 { 8 } else { 0 };
                for p in 0..hdr.planes {
                    idx |= usize::from((scan[p * hdr.stride + x / 8] >> (7 - x % 8)) & 1) << p;
                }
                idx
            };
            *pixel = colors[index];
        }
    }
    if !data.is_empty() && data != [0x1a] {
        return Err(BAD_DATA);
    }
    let mono =
        hdr.bits == 1 && hdr.planes == 1 && colors[..2].iter().all(|&c| matches!(c, BLACK | WHITE));
    Ok((image, mono))
}

/// PACKBUFF.C PackBuff emits a literal for single low bytes and escapes
/// values 0xC0..0xFF. Longer runs are split at PBRUSH.H MAXcount (63).
fn pack_buff(mut scan: &[u8], out: &mut Vec<u8>) {
    while let Some(&first) = scan.first() {
        let n = scan
            .iter()
            .take(63)
            .take_while(|&&next| next == first)
            .count();
        if n >= 2 || first >= 0xc0 {
            out.push(0xc0 | n as u8);
        }
        out.push(first);
        scan = &scan[n..];
    }
}

/// SAVEIMG.C SaveImg + ChunkyToPlanar. The native working surface is RGB,
/// so derive an exact palette first. Use v5 with declared RGB triples. The
/// red/blue swap in ChunkyToPlanar and PlaneIndex in PackBuff cancel for v5.
pub(super) fn encode(page: &Canvas) -> Result<Vec<u8>, &'static str> {
    let (w, h) = (page.w as usize, page.h as usize);
    let mut indices = HashMap::new();
    let mut palette = Vec::new();
    let mut pixels = Vec::with_capacity(w * h);
    for &pixel in &page.pixels {
        let next = palette.len();
        let index = *indices.entry(pixel).or_insert(next);
        if index == next {
            if index >= 256 {
                return Err(
                    "This picture uses more than 256 colors. Save as BMP or PNG to keep them all.",
                );
            }
            palette.push(pixel);
        }
        pixels.push(index as u8);
    }
    let mono = palette.iter().all(|&p| matches!(p, BLACK | WHITE));
    let (bits, planes) = if mono {
        palette = vec![BLACK, WHITE];
        for (idx, &c) in pixels.iter_mut().zip(&page.pixels) {
            *idx = u8::from(c == WHITE);
        }
        (1, 1)
    } else if palette.len() <= 16 {
        (1, 4)
    } else {
        (8, 1)
    };
    let stride = (w * bits).div_ceil(16) * 2;
    let mut out = vec![0; HEADER];
    out[..4].copy_from_slice(&[10, 5, 1, bits as u8]);
    for (pos, n) in [
        (8, w - 1),
        (10, h - 1),
        (12, 640),
        (14, 480),
        (66, stride),
        (68, 1),
    ] {
        out[pos..pos + 2].copy_from_slice(&(n as u16).to_le_bytes());
    }
    out[65] = planes as u8;
    let triples = |dest: &mut [u8]| {
        for (rgb, &c) in dest.chunks_exact_mut(3).zip(&palette) {
            rgb.copy_from_slice(&c.to_be_bytes()[1..]);
        }
    };
    if bits < 8 {
        triples(&mut out[16..64]);
    }
    let mut scan = vec![0; stride];
    for line in pixels.chunks_exact(w) {
        for plane in 0..planes {
            scan.fill(0);
            if bits == 8 {
                scan[..w].copy_from_slice(line);
            } else {
                for (x, &idx) in line.iter().enumerate() {
                    scan[x / 8] |= ((idx >> plane) & 1) << (7 - x % 8);
                }
            }
            pack_buff(&scan, &mut out);
        }
    }
    if bits == 8 {
        out.push(12);
        let start = out.len();
        out.resize(start + 768, 0);
        triples(&mut out[start..]);
    }
    Ok(out)
}
