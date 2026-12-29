//! Native Write 3.x read/write path. Source: APPS/WRITE/OPEN.C FnOpenSz,
//! FMakeRunTables, HsepCreate, FETCH.C SetChp, TRANS2.C FWriteFn,
//! WriteFfntb, INSERTCO.C FAddRun and FKPDEFS.H. All FIB and FKP fields
//! remain little-endian on disk. Checked offsets replace segmented pointers.
//! OLE and unsupported embedded picture streams are rejected before changing the
//! editor. Page tables retain their CPs across edits and can be rebuilt.
use super::model::*;

pub const FILE_MAX: usize = 32767 * 128;
const PAGE: usize = 128;
const CORRUPT: &str = "This document is corrupt and cannot be accessed.";
const LARGE: &str = "This document exceeds the Windows Write file size limit.";
const EMBEDDED: &str =
    "This file has embedded objects or pictures. It cannot be safely edited here.";
const WINDOWS: [char; 32] = [
    '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}',
    '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
];
pub fn ansi(c: char) -> Option<u8> {
    match c as u32 {
        0..=127 | 160..=255 => Some(c as u8),
        _ => WINDOWS.iter().position(|&t| t == c).map(|i| 128 + i as u8),
    }
}
fn decode(b: u8) -> char {
    if (128..160).contains(&b) {
        WINDOWS[usize::from(b - 128)]
    } else {
        b as char
    }
}
fn word(b: &[u8], off: usize) -> usize {
    u16::from_le_bytes([b[off], b[off + 1]]) as usize
}
fn long(b: &[u8], off: usize) -> usize {
    u32::from_le_bytes(b[off..off + 4].try_into().unwrap()) as usize
}
fn set_word(b: &mut [u8], off: usize, n: usize) {
    b[off..off + 2].copy_from_slice(&(n as u16).to_le_bytes());
}
fn set_long(b: &mut [u8], off: usize, n: usize) {
    b[off..off + 4].copy_from_slice(&(n as u32).to_le_bytes());
}

// FKP run descriptors grow forward. The FPROP payloads grow back from
// byte 127. An offset is relative to the rgb array, *not* the sector.
fn runs<const N: usize>(
    pages: &[u8],
    normal: [u8; N],
    end: usize,
    paragraph: bool,
) -> Result<Vec<(usize, [u8; N])>, String> {
    let mut result = Vec::new();
    let mut fc = PAGE;
    for p in pages.chunks_exact(PAGE) {
        let count = usize::from(p[127]);
        if long(p, 0) != fc || count == 0 || count > 20 {
            return Err(CORRUPT.into());
        }
        for i in 0..count {
            let off = 4 + i * 6;
            let lim = long(p, off);
            let b = word(p, off + 4);
            if lim < fc || lim > end + if paragraph { 2 } else { 0 } || (lim == fc && end != PAGE) {
                return Err(CORRUPT.into());
            }
            let mut props = normal;
            if b != 0xffff {
                let start = b + 4;
                if start < 4 + count * 6 || start >= 127 {
                    return Err(CORRUPT.into());
                }
                let n = p[start] as usize;
                if n > N || start + 1 + n > 127 {
                    return Err(CORRUPT.into());
                }
                props[..n].copy_from_slice(&p[start + 1..start + 1 + n]);
            }
            result.push((lim, props));
            fc = lim;
        }
    }
    if result.is_empty() || fc < end {
        return Err(CORRUPT.into());
    }
    Ok(result)
}

fn fonts(data: &[u8]) -> Result<Vec<Face>, String> {
    if data.is_empty() {
        return Ok(vec![Face::default()]);
    }
    let count = word(data, 0);
    if count > 512 {
        return Err(CORRUPT.into());
    }
    let mut pos = 2;
    let mut fonts = Vec::new();
    while fonts.len() < count {
        if pos + 2 > data.len() {
            return Err(CORRUPT.into());
        }
        let size = word(data, pos);
        pos += 2;
        if size == 0xffff {
            pos = pos.next_multiple_of(PAGE);
            continue;
        }
        if !(2..=124).contains(&size) || pos + size > data.len() || data[pos + size - 1] != 0 {
            return Err(CORRUPT.into());
        }
        let name = data[pos + 1..pos + size - 1]
            .iter()
            .map(|&b| decode(b))
            .collect();
        fonts.push(Face {
            family: data[pos],
            name,
        });
        pos += size;
    }
    if fonts.is_empty() {
        fonts.push(Face::default())
    }
    Ok(fonts)
}

pub fn open(b: &[u8]) -> Result<Doc, String> {
    if b.len() < PAGE || b.len() > FILE_MAX {
        return Err(CORRUPT.into());
    }
    if word(b, 0) == 0xbe32 {
        return Err(EMBEDDED.into());
    }
    if word(b, 0) != 0xbe31 || word(b, 2) != 0 || word(b, 4) != 0xab00 || word(b, 98) != 0 {
        return Err(CORRUPT.into());
    }
    let fc_mac = long(b, 14);
    let pn_char = fc_mac.div_ceil(PAGE);
    let [pn_para, pn_fntb, pn_sep, pn_setb, pn_pgtb, pn_ffntb, pn_mac] =
        [18, 20, 22, 24, 26, 28, 96].map(|i| word(b, i));
    if fc_mac < PAGE
        || fc_mac > b.len()
        || pn_mac * PAGE > b.len()
        || pn_char >= pn_para
        || pn_para >= pn_fntb
        || pn_fntb != pn_sep
        || pn_sep > pn_setb
        || pn_setb > pn_pgtb
        || pn_pgtb > pn_ffntb
        || pn_ffntb > pn_mac
    {
        return Err(CORRUPT.into());
    }
    let chps = runs(
        &b[pn_char * PAGE..pn_para * PAGE],
        Chp::NORMAL.0,
        fc_mac,
        false,
    )?;
    let paps = runs(
        &b[pn_para * PAGE..pn_fntb * PAGE],
        Pap::default().0,
        fc_mac,
        true,
    )?;
    let mut pictures = Vec::new();
    let mut doc = Doc {
        fonts: fonts(&b[pn_ffntb * PAGE..pn_mac * PAGE])?,
        ..Doc::default()
    };
    if pn_sep != pn_pgtb {
        if pn_setb != pn_sep + 1 || pn_pgtb != pn_setb + 1 {
            return Err(CORRUPT.into());
        }
        let sect = &b[pn_setb * PAGE..pn_pgtb * PAGE];
        if word(sect, 0) != 2 || long(sect, 10) != pn_sep * PAGE {
            return Err(CORRUPT.into());
        }
        let p = &b[pn_sep * PAGE..pn_setb * PAGE];
        if p[0] < 16 || p[0] >= 128 {
            return Err(CORRUPT.into());
        }
        doc.width = word(p, 15) as i32;
        doc.height = word(p, 11) as i32;
        doc.left = word(p, 13) as i32;
        doc.top = word(p, 9) as i32;
        if !(120..=31680).contains(&doc.width) || !(120..=31680).contains(&doc.height) {
            return Err(CORRUPT.into());
        }
        doc.custom_page = Some(p.try_into().unwrap());
    }
    // OPEN.C HpgtbCreate. PGDs store CPs in the serialized stream,
    // counting both bytes of CR/LF and the complete PICINFOX record.
    let pg = &b[pn_pgtb * PAGE..pn_ffntb * PAGE];
    let count = if pg.is_empty() { 0 } else { word(pg, 0) };
    if count != 0 && 4 + count * 6 > pg.len() {
        return Err(CORRUPT.into());
    }
    let mut pages = (0..count)
        .map(|i| (word(pg, 4 + 6 * i) as u16, long(pg, 6 + 6 * i) + PAGE))
        .peekable();
    let mut ci = 0;
    let mut pi = 0;
    let mut fc = PAGE;
    doc.paras[0].pap = Pap(paps[0].1);
    loop {
        if let Some(&(number, at)) = pages.peek() {
            if at < fc {
                return Err(CORRUPT.into());
            }
            if at == fc {
                doc.pages.push((number, doc.len()));
                pages.next();
            }
        }
        if fc == fc_mac {
            break;
        }
        while ci + 1 < chps.len() && fc >= chps[ci].0 {
            ci += 1
        }
        let style = Chp(chps[ci].1);
        if style.font() >= doc.fonts.len() {
            return Err(CORRUPT.into());
        }
        let mut picture = 0;
        let mut ch = if paps[pi].1[16] & 16 != 0 {
            let limit = paps[pi].0;
            if limit <= fc
                || limit > fc_mac
                || paps[pi].1[16] & 15 != 0
                || pictures.len() >= u16::MAX as usize
            {
                return Err(EMBEDDED.into());
            }
            let mut pic = read_picture(&b[fc..limit])?;
            for &(lim, raw) in &chps[ci..] {
                let style = Chp(raw);
                if style.font() >= doc.fonts.len() {
                    return Err(CORRUPT.into());
                }
                pic.runs.push((lim.min(limit) - fc, style));
                if lim >= limit {
                    break;
                }
            }
            pictures.push(pic);
            picture = pictures.len() as u16;
            fc = limit;
            '\u{fffc}'
        } else {
            let ch = decode(b[fc]);
            fc += 1;
            ch
        };
        if ch == '\r' {
            if fc < fc_mac && b[fc] == 10 {
                fc += 1
            }
            ch = '\n';
        }
        doc.units.push(Unit { ch, style, picture });
        if para_end(ch) {
            while pi + 1 < paps.len() && fc >= paps[pi].0 {
                pi += 1
            }
            if doc.paras.len() >= MAX_PARAS {
                return Err(LARGE.into());
            }
            doc.paras.push(Para {
                start: doc.len(),
                pap: Pap(paps[pi].1),
            });
        }
    }
    if pages.next().is_some() {
        return Err(CORRUPT.into());
    }
    doc.pictures = pictures.into();
    doc.separate_heads().map_err(|_| CORRUPT)?;
    Ok(doc)
}

// PICTURE2.C GetPicInfo / GetBitmapSize. Only the monochrome
// MM_BITMAP branch is understood. Never interpret native object streams.
fn read_picture(bytes: &[u8]) -> Result<Picture, String> {
    if bytes.len() < 30 {
        return Err(CORRUPT.into());
    }
    let mm = word(bytes, 0);
    if mm & !0x80 != 99 || bytes[24] != 1 || bytes[25] != 1 {
        return Err(EMBEDDED.into());
    }
    let (bits, len) = if mm & 0x80 != 0 {
        if bytes.len() < 36 || word(bytes, 30) < 36 {
            return Err(CORRUPT.into());
        }
        (word(bytes, 30), long(bytes, 32))
    } else {
        (30, word(bytes, 14))
    };
    let (w, h, stride) = (word(bytes, 18), word(bytes, 20), word(bytes, 22));
    if bits + len != bytes.len()
        || w == 0
        || h == 0
        || w > 32767
        || h > 32767
        || stride < w.div_ceil(8)
        || stride * h > len
    {
        return Err(CORRUPT.into());
    }
    let signed = |offset| i32::from(word(bytes, offset) as i16);
    let scaled = |size: i32, nominal: usize, mult: usize| {
        if size != 0 {
            return ((size.abs() + 7) / 15).max(1);
        }
        let mul = if bits >= 40 { word(bytes, mult) } else { 1000 };
        let mul = if mul == 0 || mul == 65535 { 1000 } else { mul };
        ((nominal * mul + 500) / 1000).clamp(1, 32767) as i32
    };
    let dx = scaled(signed(10), w, 36);
    let dy = scaled(signed(12), h, 38);
    Ok(Picture {
        raw: bytes.to_owned(),
        runs: Vec::new(),
        offset: signed(8),
        width: w as i32,
        height: h as i32,
        stride,
        bits,
        dx,
        dy,
    })
}

struct Fkp {
    page: [u8; PAGE],
    back: usize,
    previous: usize,
    fc: usize,
}
impl Fkp {
    fn new(fc: usize) -> Self {
        let mut page = [0; PAGE];
        set_long(&mut page, 0, fc);
        Self {
            page,
            back: 127,
            previous: 0xffff,
            fc,
        }
    }
    fn flush(&mut self, out: &mut Vec<u8>) -> Result<(), String> {
        if out.len() + PAGE > FILE_MAX {
            return Err(LARGE.into());
        }
        out.extend_from_slice(&self.page);
        *self = Self::new(self.fc);
        Ok(())
    }
    // INSERTCO.C FAddRun. Reuse the previous FPROP only within a page.
    fn add(
        &mut self,
        out: &mut Vec<u8>,
        lim: usize,
        props: &[u8],
        standard: &[u8],
        repeat: bool,
    ) -> Result<(), String> {
        let mut n = props
            .iter()
            .zip(standard)
            .rposition(|(a, b)| a != b)
            .map_or(0, |i| i + 1);
        if props.len() == 102 && word(props, 22) != 0 {
            let tabs = props[22..]
                .chunks_exact(4)
                .take_while(|t| word(t, 0) != 0)
                .count();
            n = n.max((22 + (tabs + 1) * 4).min(props.len()));
        }
        let offset = 4 + 6 * usize::from(self.page[127]);
        let reuse = repeat && self.page[127] != 0;
        let needed = if reuse || n == 0 { 0 } else { n + 1 };
        if offset + 6 + needed > self.back {
            self.flush(out)?;
            return self.add(out, lim, props, standard, false);
        }
        if !reuse {
            self.previous = if n == 0 {
                0xffff
            } else {
                self.back -= n + 1;
                self.page[self.back] = n as u8;
                self.page[self.back + 1..self.back + 1 + n].copy_from_slice(&props[..n]);
                self.back - 4
            };
        }
        set_long(&mut self.page, offset, lim);
        set_word(&mut self.page, offset + 4, self.previous);
        self.page[127] += 1;
        self.fc = lim;
        Ok(())
    }
}

fn align(b: &mut Vec<u8>) {
    b.resize(b.len().next_multiple_of(PAGE), 0)
}
fn next_page(b: &mut Vec<u8>, offset: usize) {
    align(b);
    let page = b.len() / PAGE;
    set_word(b, offset, page)
}

fn write_ffntb(b: &mut Vec<u8>, fonts: &[Face]) -> Result<(), String> {
    b.extend((fonts.len() as u16).to_le_bytes());
    for font in fonts {
        let size = font.name.chars().count() + 2;
        if size > 124 {
            return Err(CORRUPT.into());
        }
        if b.len() % PAGE + size + 4 > PAGE {
            b.extend(0xffffu16.to_le_bytes());
            align(b);
        }
        b.extend((size as u16).to_le_bytes());
        b.push(font.family);
        for ch in font.name.chars() {
            b.push(ansi(ch).ok_or(CORRUPT)?)
        }
        b.push(0);
    }
    b.extend([0, 0]);
    align(b);
    Ok(())
}

pub fn save(doc: &Doc) -> Result<Vec<u8>, String> {
    let expanded;
    let doc = if doc.heads.is_empty() {
        doc
    } else {
        expanded = doc.merge_heads().map_err(|_| LARGE)?;
        &expanded
    };
    let mut b = vec![0; PAGE];
    set_word(&mut b, 0, 0xbe31);
    set_word(&mut b, 4, 0xab00);
    let mut para_lims = Vec::with_capacity(doc.paras.len());
    let mut pages = doc.pages.iter().copied().peekable();
    if doc.pages.len() > u16::MAX as usize {
        return Err(LARGE.into());
    }
    let mut table = Vec::new();
    if !doc.pages.is_empty() {
        for _ in 0..2 {
            table.extend((doc.pages.len() as u16).to_le_bytes());
        }
    }
    for cp in 0..=doc.len() {
        if let Some(&(number, start)) = pages.peek()
            && start == cp
        {
            table.extend(number.to_le_bytes());
            table.extend(((b.len() - PAGE) as u32).to_le_bytes());
            pages.next();
        }
        let Some(unit) = doc.units.get(cp) else { break };
        if let Some(pic) = doc.picture(*unit) {
            if pic.raw.len() > FILE_MAX - b.len() {
                return Err(LARGE.into());
            }
            b.extend_from_slice(&pic.raw);
            para_lims.push(b.len());
            continue;
        }
        if unit.ch == '\n' {
            b.push(13)
        }
        b.push(
            ansi(unit.ch).ok_or(
                "Write files use Windows ANSI. Save as UTF-8 text to keep all characters.",
            )?,
        );
        if para_end(unit.ch) {
            para_lims.push(b.len())
        }
        if b.len() > FILE_MAX {
            return Err(LARGE.into());
        }
    }
    let fc_mac = b.len();
    set_long(&mut b, 14, fc_mac);
    align(&mut b);
    let mut chp = doc.style(0);
    let mut fc = PAGE;
    let mut page = Fkp::new(fc);
    for u in &doc.units {
        if let Some(pic) = doc.picture(*u) {
            let start = fc;
            for &(lim, style) in &pic.runs {
                if style != chp {
                    if fc > page.fc {
                        page.add(&mut b, fc, &chp.0, &Chp::NORMAL.0, false)?
                    }
                    chp = style;
                }
                fc = start + lim;
            }
            continue;
        }
        if u.style != chp {
            page.add(&mut b, fc, &chp.0, &Chp::NORMAL.0, false)?;
            chp = u.style;
        }
        fc += 1 + usize::from(u.ch == '\n');
    }
    page.add(&mut b, fc_mac, &chp.0, &Chp::NORMAL.0, false)?;
    page.flush(&mut b)?;
    next_page(&mut b, 18);
    // TRANS2.C FWriteFn writes the final virtual EOL even if the file's
    // last physical bytes were CR/LF. WIN31/APPS/README documents do too.
    para_lims.push(fc_mac + 2);
    let mut last = None;
    let mut page = Fkp::new(PAGE);
    for (p, lim) in doc.paras.iter().zip(para_lims) {
        page.add(
            &mut b,
            lim,
            &p.pap.0,
            &Pap::default().0,
            last == Some(&p.pap),
        )?;
        last = Some(&p.pap);
    }
    page.flush(&mut b)?;
    next_page(&mut b, 20);
    next_page(&mut b, 22);
    if let Some(mut sep) = doc.custom_page {
        set_word(&mut sep, 9, doc.top as usize);
        set_word(&mut sep, 11, doc.height as usize);
        set_word(&mut sep, 13, doc.left as usize);
        set_word(&mut sep, 15, doc.width as usize);
        let mut setb = [0; PAGE];
        set_word(&mut setb, 0, 2);
        set_word(&mut setb, 2, 2);
        set_long(&mut setb, 4, fc_mac - PAGE);
        set_long(&mut setb, 10, b.len());
        set_long(&mut setb, 14, fc_mac - PAGE + 1);
        set_word(&mut setb, 18, 0x7fff);
        set_long(&mut setb, 20, 0xffffffff);
        b.extend(sep);
        next_page(&mut b, 24);
        b.extend(setb);
    } else {
        next_page(&mut b, 24)
    }
    next_page(&mut b, 26);
    if pages.next().is_some() {
        return Err(CORRUPT.into());
    }
    b.extend(table);
    next_page(&mut b, 28);
    write_ffntb(&mut b, &doc.fonts)?;
    if b.len() > FILE_MAX {
        return Err(LARGE.into());
    }
    next_page(&mut b, 96);
    Ok(b)
}
