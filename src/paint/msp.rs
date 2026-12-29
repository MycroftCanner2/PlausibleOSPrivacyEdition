//! WIN31/APPS/PBRUSH/LOADIMG.C LoadMSPImg, LoadMSP2Img and Decode2Buf.
//! Both MSP encodings store a single high-bit-first black/white plane, top
//! scan first. "DanM" stores the raw rows, "LinS" prefixes a length table.
use super::*;

const HEADER: usize = 32;
const INVALID: &str = "This MSP picture has an invalid header or scan line.";

pub(super) fn recognizable(bytes: &[u8]) -> bool {
    bytes.starts_with(b"DanM") || bytes.starts_with(b"LinS")
}

pub(super) fn decode(bytes: &[u8]) -> Result<Canvas, &'static str> {
    let header = bytes.get(..HEADER).ok_or(INVALID)?;
    if !recognizable(header) {
        return Err(INVALID);
    }
    let word = |b: &[u8]| u16::from_le_bytes([b[0], b[1]]);
    let (w, h) = (word(&header[4..]) as i32, word(&header[6..]) as i32);
    if !document::acceptable(w, h) {
        return Err(INVALID);
    }
    // The original loader ignores the reserved words. Allow absent checksums
    // from older writers, and verify the XOR on files that supply one.
    if word(&header[24..]) != 0 && header.chunks_exact(2).map(word).fold(0u16, |a, b| a ^ b) != 0 {
        return Err(INVALID);
    }
    let compressed = header.starts_with(b"LinS");
    let stride = (w as usize).div_ceil(8);
    let lengths = if compressed {
        bytes.get(HEADER..HEADER + 2 * h as usize).ok_or(INVALID)?
    } else {
        &[]
    };
    let mut data = &bytes[HEADER + lengths.len()..];
    let required = if compressed {
        lengths.chunks_exact(2).map(|row| word(row) as usize).sum()
    } else {
        stride * h as usize
    };
    if data.len() != required {
        return Err(INVALID);
    }
    let mut line = vec![0; stride];
    let mut page = Canvas::new(w, h);
    for (y, dest) in page.pixels.chunks_exact_mut(w as usize).enumerate() {
        let size = if compressed {
            word(&lengths[y * 2..]) as usize
        } else {
            stride
        };
        let (src, rest) = data.split_at_checked(size).ok_or(INVALID)?;
        data = rest;
        if compressed {
            decode2_buf(src, &mut line)?;
        } else {
            line.copy_from_slice(src);
        }
        for (x, pixel) in dest.iter_mut().enumerate() {
            *pixel = if line[x / 8] & (0x80 >> (x % 8)) == 0 {
                BLACK
            } else {
                WHITE
            };
        }
    }
    Ok(page)
}

/// Zero encoded length is the special white row. Otherwise 0,n,value
/// repeats one byte n times and a nonzero n introduces n literal bytes.
fn decode2_buf(mut src: &[u8], mut out: &mut [u8]) -> Result<(), &'static str> {
    if src.is_empty() {
        out.fill(0xff);
        return Ok(());
    }
    while let Some((&n, tail)) = src.split_first() {
        if n == 0 {
            let [count, value, ..] = *tail else {
                return Err(INVALID);
            };
            if count == 0 {
                return Err(INVALID);
            }
            let (run, rest) = out.split_at_mut_checked(count as usize).ok_or(INVALID)?;
            run.fill(value);
            out = rest;
            src = &tail[2..];
        } else {
            let (literal, remaining) = tail.split_at_checked(n as usize).ok_or(INVALID)?;
            let (run, rest) = out.split_at_mut_checked(n as usize).ok_or(INVALID)?;
            run.copy_from_slice(literal);
            out = rest;
            src = remaining;
        }
    }
    if out.is_empty() { Ok(()) } else { Err(INVALID) }
}

/// NEWDLG.C explicitly disables MSP saving. This native extension writes
/// the inverse of the uncompressed LoadMSPImg path, with square-pel aspect
/// and a valid header check word. Never silently discard color information.
pub(super) fn encode(page: &Canvas) -> Result<Vec<u8>, &'static str> {
    let (w, h) = (page.w, page.h);
    let stride = (w as usize).div_ceil(8);
    let mut bytes = vec![0; HEADER + stride * h as usize];
    let mut header = [
        0x6144, 0x4d6e, w as u16, h as u16, 1, 1, 1, 1, w as u16, h as u16, 0, 0, 0, 0, 0, 0,
    ];
    header[12] = header.iter().fold(0u16, |a, b| a ^ b);
    for (dest, n) in bytes[..HEADER].chunks_exact_mut(2).zip(header) {
        dest.copy_from_slice(&n.to_le_bytes());
    }
    for (dest, src) in bytes[HEADER..]
        .chunks_exact_mut(stride)
        .zip(page.pixels.chunks_exact(w as usize))
    {
        for (x, &pixel) in src.iter().enumerate() {
            match pixel {
                BLACK => (),
                WHITE => dest[x / 8] |= 0x80 >> (x % 8),
                _ => {
                    return Err(
                        "MSP stores black and white only. Choose Black and White in Image Attributes or save as BMP or PNG.",
                    );
                }
            }
        }
    }
    Ok(bytes)
}
