//! WIN31/APPS/WRITE/PROPDEFS.H, DOPRM.C, CHLOOK.C, ADDPRM.C and SELECT.C.
//! One Rust char represents one editable CP. A CR/LF pair is indivisible
//! (CpFirstSty / CpLastStyChar) and expands back into both bytes during save.
use std::ops::Range;

pub const MAX_CHARS: usize = 0x3f_ffff;
pub const MAX_PARAS: usize = 32767 * 20;
pub const SIZES: [u8; 13] = [8, 12, 16, 20, 24, 28, 36, 48, 60, 72, 96, 144, 254];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Chp(pub [u8; 6]);
impl Default for Chp {
    fn default() -> Self {
        Self([1, 0, 20, 0, 0, 0])
    } // typing default, distinct from FKP default
}

impl Chp {
    pub const NORMAL: Self = Self([1, 0, 24, 0, 0, 0]);
    pub fn bold(self) -> bool {
        self.0[1] & 1 != 0
    }
    pub fn italic(self) -> bool {
        self.0[1] & 2 != 0
    }
    pub fn underline(self) -> bool {
        self.0[3] & 1 != 0
    }
    pub fn script(self) -> i8 {
        self.0[5] as i8
    }
    pub fn font(self) -> usize {
        usize::from(self.0[1] >> 2) | (usize::from(self.0[4] & 7) << 6)
    }
    pub fn hps(self) -> u8 {
        self.0[2]
    }
    pub fn set_font(&mut self, index: usize) {
        self.0[1] = (self.0[1] & 3) | ((index & 63) as u8) << 2;
        self.0[4] = (self.0[4] & !7) | ((index >> 6) as u8 & 7);
    }

    // DOPRM.C HpsAlter. Moving from a nonstandard size still advances
    // exactly to the next approved size, never past it.
    pub fn alter(&mut self, up: bool) {
        let h = self.hps();
        self.0[2] = if up {
            SIZES.into_iter().find(|&s| s > h).unwrap_or(h)
        } else {
            SIZES.into_iter().rev().find(|&s| s < h).unwrap_or(h)
        };
    }

    // The character branches of DOPRM.C DoSprm. Regular keeps the font
    // and size. Entering or leaving a script also changes the point size.
    pub fn apply(&mut self, op: CharLook) {
        match op {
            CharLook::Regular => {
                if self.script() != 0 {
                    self.alter(true)
                }
                self.0[0] = 1;
                self.0[1] &= !3;
                self.0[3] &= 64;
                self.0[4] &= 7;
                self.0[5] = 0;
            }
            CharLook::Bold(on) => self.0[1] = (self.0[1] & !1) | u8::from(on),
            CharLook::Italic(on) => self.0[1] = (self.0[1] & !2) | (u8::from(on) << 1),
            CharLook::Underline(on) => self.0[3] = (self.0[3] & !1) | u8::from(on),
            CharLook::Script(pos) => {
                if self.script() == 0 && pos != 0 {
                    self.alter(false)
                } else if self.script() != 0 && pos == 0 {
                    self.alter(true)
                }
                self.0[5] = pos as u8;
            }
            CharLook::Grow(up) => self.alter(up),
            CharLook::Font(index, hps) => {
                self.set_font(index);
                self.0[2] = hps;
            }
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub enum CharLook {
    Regular,
    Bold(bool),
    Italic(bool),
    Underline(bool),
    Script(i8),
    Grow(bool),
    Font(usize, u8),
}

// Preserve unmodified fields of the PAP including tab flags and reserved bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pap(pub [u8; 102]);
impl Default for Pap {
    fn default() -> Self {
        let mut p = Self([0; 102]);
        p.0[0] = 61;
        p.0[2] = 30;
        p.0[10] = 240;
        p
    }
}
#[derive(Debug, Clone, Copy)]
pub enum ParaLook {
    Normal,
    Align(u8),
    Spacing(u16),
    Indents(i32, i32, i32),
    ClearTabs,
    Tab(i32, i32, bool),
}
impl Pap {
    fn word(&self, off: usize) -> i32 {
        i16::from_le_bytes([self.0[off], self.0[off + 1]]) as i32
    }
    fn set(&mut self, off: usize, value: i32) {
        self.0[off..off + 2].copy_from_slice(&(value.clamp(-32768, 32767) as i16).to_le_bytes())
    }
    pub fn align(&self) -> u8 {
        self.0[1] & 3
    }
    pub fn spacing(&self) -> i32 {
        self.word(10)
    }
    pub fn right(&self) -> i32 {
        self.word(4)
    }
    pub fn left(&self) -> i32 {
        self.word(6)
    }
    pub fn indent(&self) -> i32 {
        self.word(8)
    }
    pub fn tabs(&self) -> impl Iterator<Item = (i32, bool)> + '_ {
        self.0[22..]
            .chunks_exact(4)
            .map(|chunk| {
                (
                    i32::from(u16::from_le_bytes([chunk[0], chunk[1]])),
                    chunk[2] & 7 == 3,
                )
            })
            .take_while(|(pos, _)| *pos != 0)
    }
    pub fn apply(&mut self, op: ParaLook) {
        match op {
            ParaLook::Normal => {
                // DoSprm sprmPNormal keeps the running-head flag and tab stops.
                let old = self.0[16];
                self.0[..22].copy_from_slice(&Self::default().0[..22]);
                self.0[16] = old;
            }
            ParaLook::Align(jc) => self.0[1] = (self.0[1] & !3) | (jc & 3),
            ParaLook::Spacing(spacing) => self.set(10, spacing as i32),
            ParaLook::Indents(left, first, right) => {
                self.set(4, right);
                self.set(6, left);
                self.set(8, first);
            }
            ParaLook::ClearTabs => self.0[22..].fill(0),
            // RULER.C DeleteRulerTab, InsertRulerTab. A drag off the
            // ruler removes a tab. Place remaining stops in increasing order.
            ParaLook::Tab(old, new, decimal) => {
                let mut tabs: Vec<_> = self.tabs().filter(|&(p, _)| p != old && p != new).collect();
                if new > 0 && tabs.len() < 19 {
                    tabs.push((new, decimal));
                }
                tabs.sort_unstable();
                self.0[22..].fill(0);
                for (i, (p, decimal)) in tabs.into_iter().enumerate() {
                    self.set(22 + i * 4, p);
                    self.0[24 + i * 4] = if decimal { 3 } else { 0 };
                }
            }
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Unit {
    pub ch: char,
    pub style: Chp,
    // A supported bitmap occupies one atomic CP. Its serialized bytes
    // belong to a single fGraphics paragraph and never enter text APIs.
    pub picture: u16,
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Para {
    pub start: usize,
    pub pap: Pap,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Face {
    pub family: u8,
    pub name: String,
}
impl Default for Face {
    fn default() -> Self {
        Self {
            family: 0x20,
            name: "Arial".into(),
        }
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Doc {
    pub heads: Vec<RunningHead>,
    pub pictures: std::sync::Arc<[Picture]>,
    /// PRINTDEF.H PGTB entries (pgn, cpMin) in body-relative editor CPs.
    pub pages: Vec<(u16, usize)>,
    pub units: Vec<Unit>,
    pub paras: Vec<Para>,
    pub fonts: Vec<Face>,
    pub width: i32,
    pub height: i32,
    pub left: i32,
    pub top: i32,
    pub custom_page: Option<[u8; 128]>,
}
impl Default for Doc {
    fn default() -> Self {
        Self {
            heads: Vec::new(),
            pictures: Default::default(),
            pages: Vec::new(),
            units: Vec::new(),
            paras: vec![Para::default()],
            fonts: vec![Face::default()],
            width: 8640,
            height: 12960,
            left: 1800,
            top: 1440,
            custom_page: None,
        }
    }
}

pub fn para_end(ch: char) -> bool {
    matches!(ch, '\n' | '\x0c' | '\u{fffc}')
}

impl Doc {
    pub fn len(&self) -> usize {
        self.units.len()
    }
    pub fn text(&self, range: Range<usize>) -> String {
        self.units[range].iter().map(|u| u.ch).collect()
    }
    pub fn para_index(&self, cp: usize) -> usize {
        self.paras
            .partition_point(|p| p.start <= cp)
            .saturating_sub(1)
    }
    pub fn pap(&self, cp: usize) -> &Pap {
        &self.paras[self.para_index(cp)].pap
    }
    pub fn para_range(&self, cp: usize) -> Range<usize> {
        let i = self.para_index(cp);
        self.paras[i].start..self.paras.get(i + 1).map_or(self.len(), |p| p.start)
    }
    pub fn para_selection(&self, sel: &Range<usize>) -> Range<usize> {
        // ADDPRM.C ExpandCurSel excludes the next paragraph when only
        // the preceding paragraph's EOL is selected.
        self.para_index(sel.start)..self.para_index(sel.end.saturating_sub(1).max(sel.start)) + 1
    }
    pub fn style(&self, cp: usize) -> Chp {
        self.units
            .get(cp)
            .or_else(|| self.units.last())
            .map(|u| u.style)
            .unwrap_or_default()
    }
    pub fn insertion_style(&self, cp: usize) -> Chp {
        let mut style = if cp > 0 && !para_end(self.units[cp - 1].ch) {
            self.units[cp - 1].style
        } else {
            self.style(cp)
        };
        style.0[3] &= !64; // do not copy the schPage special-character flag
        style
    }
    pub fn can_replace(&self, sel: Range<usize>, added: &[Unit]) -> Result<(), String> {
        if self.units.len() - sel.len() + added.len() > MAX_CHARS {
            return Err("Document too large for Write.".into());
        }
        let left = self.para_index(sel.start);
        let right = self.para_index(sel.end);
        if self.paras.len() - (right - left) + added.iter().filter(|u| para_end(u.ch)).count()
            > MAX_PARAS
        {
            return Err("Too many paragraphs.".into());
        }
        let mut start = sel.start == 0 || para_end(self.units[sel.start - 1].ch);
        for u in added.iter().chain(self.units.get(sel.end)) {
            if u.picture != 0 && (!start || self.picture(*u).is_none()) {
                return Err("Keep the picture on its own line.".into());
            }
            start = para_end(u.ch)
        }
        Ok(())
    }
    pub fn replace(&mut self, sel: Range<usize>, added: Vec<Unit>) -> Result<(), String> {
        self.can_replace(sel.clone(), &added)?;
        let left = self.para_index(sel.start);
        let right = self.para_index(sel.end);
        let pap = self.paras[left].pap;
        let extra: Vec<Para> = added
            .iter()
            .enumerate()
            .filter_map(|(i, u)| {
                para_end(u.ch).then_some(Para {
                    start: sel.start + i + 1,
                    pap,
                })
            })
            .collect();
        if self.paras.len() - (right - left) + extra.len() > MAX_PARAS {
            return Err("Too many paragraphs.".into());
        }
        for p in &mut self.paras[right + 1..] {
            p.start = p.start - sel.len() + added.len()
        }
        self.paras.splice(left + 1..right + 1, extra);
        // Keep cached page boundaries attached to their text as CPs shift.
        self.pages.retain_mut(|(_, cp)| {
            if *cp <= sel.start {
                return true;
            }
            if *cp <= sel.end {
                return false;
            }
            *cp = *cp - sel.len() + added.len();
            true
        });
        self.units.splice(sel, added);
        self.update_graphics();
        Ok(())
    }
    pub fn approx_size(&self) -> usize {
        self.units.len() * size_of::<Unit>()
            + self.paras.len() * size_of::<Para>()
            + self
                .heads
                .iter()
                .map(|h| h.units.len() * size_of::<Unit>() + h.paras.len() * size_of::<Para>())
                .sum::<usize>()
    }
    pub fn face_index(&mut self, name: &str) -> Result<usize, String> {
        if let Some(i) = self
            .fonts
            .iter()
            .position(|f| f.name.eq_ignore_ascii_case(name))
        {
            return Ok(i);
        }
        if self.fonts.len() >= 512 {
            return Err("The font table is full.".into());
        }
        let family = match name {
            "Courier New" => 0x30,
            "Times New Roman" => 0x10,
            _ => 0x20,
        };
        self.fonts.push(Face {
            name: name.into(),
            family,
        });
        Ok(self.fonts.len() - 1)
    }
    pub fn word(&self, cp: usize) -> Range<usize> {
        if cp >= self.len() {
            return self.len()..self.len();
        }
        let class = |ch: char| {
            if para_end(ch) {
                0
            } else if ch.is_whitespace() {
                1
            } else if ch.is_alphanumeric() || ch == '_' {
                2
            } else {
                3
            }
        };
        let kind = class(self.units[cp].ch);
        if kind == 0 {
            return cp..cp + 1;
        }
        let mut first = cp;
        let mut end = cp + 1;
        while first > 0 && class(self.units[first - 1].ch) == kind {
            first -= 1
        }
        while end < self.len() && class(self.units[end].ch) == kind {
            end += 1
        }
        while end < self.len() && self.units[end].ch == ' ' {
            end += 1
        }
        first..end
    }
}

impl Doc {
    // INITMMW.C FInitMw: the USA no-printer page is 8.5 by 11 inches.
    pub fn paper_size(&self) -> (i32, i32) {
        self.custom_page.map_or((12240, 15840), |p| {
            (
                u16::from_le_bytes([p[5], p[6]]) as i32,
                u16::from_le_bytes([p[3], p[4]]) as i32,
            )
        })
    }
    pub fn page_start(&self) -> i32 {
        let n = self
            .custom_page
            .map_or(1, |p| u16::from_le_bytes([p[7], p[8]]));
        if n == 0xffff || n == 0 {
            1
        } else {
            i32::from(n)
        }
    }
    pub fn set_page(&mut self, number: u16, left: i32, right: i32, top: i32, bottom: i32) {
        let (w, h) = self.paper_size();
        self.pages.clear();
        self.left = left;
        self.top = top;
        self.width = w - left - right;
        self.height = h - top - bottom;
        let sep = self.custom_page.get_or_insert_with(|| {
            let mut p = [0; 128];
            p[0] = 102;
            p[2] = 2;
            p[18] = 1;
            for (index, value) in [
                (3, 15840u16),
                (5, 12240),
                (19, 1080),
                (21, 14760),
                (23, 720),
                (27, 1080),
                (29, 10440),
            ] {
                p[index..index + 2].copy_from_slice(&value.to_le_bytes());
            }
            p
        });
        for (index, value) in [
            (7, number),
            (9, top as u16),
            (11, self.height as u16),
            (13, left as u16),
            (15, self.width as u16),
        ] {
            sep[index..index + 2].copy_from_slice(&value.to_le_bytes());
        }
    }
}

/// CREATEWW.C ValidateHeaderFooter. The leading PAPs are grouped into
/// contiguous header and footer ranges, in either order, each ending in
/// an actual CR/LF. In the editor these are hidden from body selection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunningHead {
    pub units: Vec<Unit>,
    pub paras: Vec<Para>,
}
impl RunningHead {
    pub fn footer(&self) -> bool {
        self.paras[0].pap.0[16] & 1 != 0
    }
    pub fn first_page(&self) -> bool {
        self.paras[0].pap.0[16] & 8 != 0
    }
}
impl Doc {
    pub fn head(&self, footer: bool) -> Option<&RunningHead> {
        self.heads.iter().find(|h| h.footer() == footer)
    }
    pub fn separate_heads(&mut self) -> Result<(), ()> {
        let mut first = 0;
        let (w, _) = self.paper_size();
        while self.paras.get(first).is_some_and(|p| p.pap.0[16] & 15 != 0) {
            let bottom = self.paras[first].pap.0[16] & 1 != 0;
            if self.head(bottom).is_some() {
                return Err(());
            }
            let mut last = first + 1;
            while let Some(p) = self.paras.get(last) {
                let flags = p.pap.0[16] & 15;
                if flags == 0 || (flags & 1 != 0) != bottom {
                    break;
                }
                last += 1
            }
            let start = self.paras[first].start;
            let end = self.paras.get(last).ok_or(())?.start;
            if self.units[end - 1].ch != '\n' {
                return Err(());
            }
            let mut paras = self.paras[first..last].to_vec();
            for p in &mut paras {
                p.start -= start;
                let l = p.pap.left() - self.left;
                let r = p.pap.right() - (w - self.left - self.width);
                if i16::try_from(l).is_err() || i16::try_from(r).is_err() {
                    return Err(());
                }
                p.pap.apply(ParaLook::Indents(l, p.pap.indent(), r));
            }
            self.heads.push(RunningHead {
                units: self.units[start..end].to_vec(),
                paras,
            });
            first = last;
        }
        if self.paras[first..].iter().any(|p| p.pap.0[16] & 15 != 0) {
            return Err(());
        }
        if first != 0 {
            let count = self.paras[first].start;
            self.paras.drain(..first);
            self.units.drain(..count);
            for (_, cp) in &mut self.pages {
                *cp = cp.checked_sub(count).ok_or(())?
            }
            for p in &mut self.paras {
                p.start -= count
            }
        }
        Ok(())
    }
    /// TRANS2.C FWriteFn. A running head's indents are paper-relative on
    /// disk. Everywhere else in Write they are relative to the margins.
    pub fn merge_heads(&self) -> Result<Doc, ()> {
        let mut doc = Doc {
            units: Vec::new(),
            paras: Vec::new(),
            fonts: self.fonts.clone(),
            custom_page: self.custom_page,
            width: self.width,
            height: self.height,
            left: self.left,
            top: self.top,
            heads: Vec::new(),
            pictures: self.pictures.clone(),
            pages: self.pages.clone(),
        };
        let (w, _) = self.paper_size();
        for head in &self.heads {
            for mut p in head.paras.iter().copied() {
                p.start += doc.len();
                let l = p.pap.left() + self.left;
                let r = p.pap.right() + w - self.left - self.width;
                if i16::try_from(l).is_err() || i16::try_from(r).is_err() {
                    return Err(());
                }
                p.pap.apply(ParaLook::Indents(l, p.pap.indent(), r));
                doc.paras.push(p)
            }
            doc.units.extend_from_slice(&head.units);
        }
        for mut p in self.paras.iter().copied() {
            p.start += doc.len();
            doc.paras.push(p)
        }
        let count = doc.len();
        for (_, cp) in &mut doc.pages {
            *cp += count
        }
        doc.units.extend_from_slice(&self.units);
        if doc.len() > MAX_CHARS || doc.paras.len() > MAX_PARAS {
            return Err(());
        }
        Ok(doc)
    }
    pub fn head_distance(&self, footer: bool) -> i32 {
        self.custom_page.map_or(1080, |p| {
            if footer {
                self.paper_size().1 - u16::from_le_bytes([p[21], p[22]]) as i32
            } else {
                u16::from_le_bytes([p[19], p[20]]) as i32
            }
        })
    }
    pub fn set_head_distance(&mut self, footer: bool, distance: i32) {
        let (w, h) = self.paper_size();
        if self.custom_page.is_none() {
            self.set_page(
                1,
                self.left,
                w - self.width - self.left,
                self.top,
                h - self.height - self.top,
            )
        }
        let (off, v) = if footer {
            (21, h - distance)
        } else {
            (19, distance)
        };
        self.custom_page.as_mut().unwrap()[off..off + 2].copy_from_slice(&(v as u16).to_le_bytes());
    }
}

/// WINDDEFS.H PICINFO / PICINFOX as parsed by PICTURE2.C GetPicInfo.
/// The original block and its character runs are retained verbatim.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub raw: Vec<u8>,
    pub runs: Vec<(usize, Chp)>,
    pub offset: i32,
    pub width: i32,
    pub height: i32,
    pub stride: usize,
    pub bits: usize,
    pub dx: i32,
    pub dy: i32,
}
impl Doc {
    pub fn picture(&self, u: Unit) -> Option<&Picture> {
        self.pictures.get(usize::from(u.picture.checked_sub(1)?))
    }
    pub fn update_graphics(&mut self) {
        if self.pictures.is_empty() {
            return;
        }
        for p in &mut self.paras {
            let graphics = self.units.get(p.start).is_some_and(|u| u.picture != 0);
            p.pap.0[16] = (p.pap.0[16] & !16) | (u8::from(graphics) << 4)
        }
    }
}
