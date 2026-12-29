//! WIN31/WIN386R/PIFEDIT/PIF.H, PIFSUBS.C.
//!
//! The 16-bit packed structures use little-endian WORDs and byte offsets, even
//! on a 64-bit computer. Work in the original buffer to preserve opaque data,
//! unknown extensions and original field padding across an unchanged save.
use super::super::oem::{from_oem, to_oem};
use std::ops::Range;

const BASE: usize = 369;
const HEADER: usize = 22;
const END: u16 = 0xffff;
const ROOT: &[u8; 16] = b"MICROSOFT PIFEX\0";
const ENHANCED: &[u8; 16] = b"WINDOWS 386 3.0\0";
const STANDARD: &[u8; 16] = b"WINDOWS 286 3.0\0";
pub(super) const MAX: usize = 1024;
const BAD: &str = "This file is not a valid Windows PIF.";
const BAD_SIZE: &str = "This file is too large for PIF Editor.";
const BAD_NUM: &str = "The value is outside the allowed range.";
const BAD_PAIR: &str = "The memory limit must be at least as large as the required memory.";
fn word(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}
fn put(b: &mut [u8], at: usize, v: u16) {
    b[at..at + 2].copy_from_slice(&v.to_le_bytes())
}

// Original layouts PIFOLD286STR + PIFEXTHEADER, PIF386EXT, PIF286EXT30.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct File {
    data: Vec<u8>,
    last: usize,
    legacy: bool,
    standard: Option<usize>,
    enhanced: Option<usize>,
}

#[derive(Debug, Copy, Clone, Eq, PartialEq)]
pub(super) enum Field {
    Program,
    Title,
    Parameters,
    Directory,
    Memory,
    Desired,
    EmsMin,
    EmsMax,
    XmsMin,
    XmsMax,
    Foreground,
    Background,
}
use Field::*;

impl Field {
    pub(super) fn len(self) -> usize {
        match self {
            Program => 62,
            Title => 30,
            Parameters | Directory => 63,
            Memory | Desired => 3,
            _ => 5,
        }
    }
    pub(super) fn number(self) -> bool {
        !matches!(self, Program | Title | Parameters | Directory)
    }
}

impl File {
    // InitPifStruct, InitStdPIFExt. Create the DOS record first, followed by
    // 386 and then 286 extension headers in the same order as PIFEDIT.
    pub(super) fn new() -> Self {
        let mut data = vec![0; BASE];
        put(&mut data, 32, 128);
        put(&mut data, 34, 128);
        data[99] = 0x10;
        data[229..239].copy_from_slice(&[0x7f, 1, 0, 0xff, 25, 80, 0, 0, 7, 0]);
        data[367] = 0xe0;
        data[368] = 0x20;
        let mut file = Self::base(data);
        file.ensure(true).unwrap();
        file.ensure(false).unwrap();
        // UpdatePifStruct initializes the empty startup directory and
        // 386 parameter buffer on the first save. The 286 buffer stays zero.
        file.update(Directory, true, "").unwrap();
        file.update(Parameters, true, "").unwrap();
        file
    }

    fn base(mut data: Vec<u8>) -> Self {
        data.resize(BASE + HEADER, 0);
        data[BASE..BASE + 16].copy_from_slice(ROOT);
        put(&mut data, BASE + 16, END);
        put(&mut data, BASE + 20, BASE as u16);
        Self {
            data,
            last: BASE,
            legacy: false,
            standard: None,
            enhanced: None,
        }
    }

    // LoadPifFile. PIFEDIT checks known extension sizes and the next pointer.
    // We additionally reject cycles and aliasing spans before exposing fields
    // for editing, rather than discarding unrecognized bytes on an invalid file.
    pub(super) fn parse(data: Vec<u8>) -> Result<Self, String> {
        if data.len() >= MAX {
            return Err(BAD_SIZE.into());
        }
        if data.len() == BASE {
            if data[0] != 0 || data[36] == 0 || data[1] != 0 && checksum(&data) != data[1] {
                return Err(BAD.into());
            }
            let mut f = Self::base(data);
            f.legacy = true;
            // PIFSUBS.C ResetStd allocates both extensions for a 2.x PIF.
            f.ensure(true)?;
            f.ensure(false)?;
            return Ok(f);
        }
        if data.len() < BASE + HEADER
            || &data[BASE..BASE + 16] != ROOT
            || word(&data, BASE + 18) != 0
            || word(&data, BASE + 20) as usize != BASE
        {
            return Err(BAD.into());
        }
        let mut file = Self {
            data,
            last: BASE,
            legacy: false,
            standard: None,
            enhanced: None,
        };
        let mut used = vec![false; file.data.len()];
        used[..BASE].fill(true);
        loop {
            let h = file.last;
            let Some(header) = file.data.get(h..h + HEADER) else {
                return Err(BAD.into());
            };
            if used[h..h + HEADER].contains(&true) {
                return Err(BAD.into());
            }
            used[h..h + HEADER].fill(true);
            let next = word(header, 16);
            let start = word(header, 18) as usize;
            let n = word(header, 20) as usize;
            if h != BASE {
                let Some(region) = used.get_mut(start..start + n) else {
                    return Err(BAD.into());
                };
                if region.contains(&true) {
                    return Err(BAD.into());
                }
                region.fill(true);
                if &header[..16] == ENHANCED {
                    if n != 104 || file.enhanced.replace(start).is_some() {
                        return Err(BAD.into());
                    }
                } else if &header[..16] == STANDARD
                    && (n != 6 || file.standard.replace(start).is_some())
                {
                    return Err(BAD.into());
                }
            }
            if next == END {
                break;
            }
            file.last = next as usize;
        }
        Ok(file)
    }

    // AllocInit386Ext and AllocInit286Ext30. Missing data is appended only when
    // the corresponding mode is actually needed.
    pub(super) fn ensure(&mut self, enhanced: bool) -> Result<(), String> {
        if (if enhanced {
            self.enhanced
        } else {
            self.standard
        })
        .is_some()
        {
            return Ok(());
        }
        let n = if enhanced { 104 } else { 6 };
        let h = self.data.len();
        let start = h + HEADER;
        if start + n >= MAX {
            return Err(BAD_SIZE.into());
        }
        let old = self.legacy;
        let b = &mut self.data;
        b.resize(start + n, 0);
        put(b, self.last + 16, h as u16);
        self.last = h;
        b[h..h + 16].copy_from_slice(if enhanced { ENHANCED } else { STANDARD });
        put(b, h + 16, END);
        put(b, h + 18, start as u16);
        put(b, h + 20, n as u16);
        let shortcuts = [(1, 0x20), (2, 0x40), (4, 0x200), (8, 0x400), (16, 0x800)];
        if enhanced {
            self.enhanced = Some(start);
            b.copy_within(165..229, start + 40);
            for (i, v) in [640, 128, 100, 50, 1024, 0, 1024, 0, 0x1008, 2, 0x1f]
                .into_iter()
                .enumerate()
            {
                put(b, start + 2 * i, v)
            }
            if old {
                b.copy_within(32..36, start);
                b[start + 16] = (if b[367] & 0xc0 != 0 { 8 } else { 0 })
                    | (if b[367] & 0x10 != 0 { 4 } else { 0 })
                    | (b[99] & 1) << 1;
            }
            if let Some(s) = self.standard {
                for (std, enh) in shortcuts {
                    if word(b, s + 4) & std != 0 {
                        let v = word(b, start + 16) | enh;
                        put(b, start + 16, v)
                    }
                }
            }
        } else {
            self.standard = Some(start);
            if let Some(e) = self.enhanced {
                for (std, enh) in shortcuts {
                    if word(b, e + 16) & enh != 0 {
                        let v = word(b, start + 4) | std;
                        put(b, start + 4, v)
                    }
                }
            }
        }
        Ok(())
    }

    pub(super) fn enhanced(&self) -> Option<usize> {
        self.enhanced
    }
    pub(super) fn standard(&self) -> Option<usize> {
        self.standard
    }
    pub(super) fn bit(&self, addr: usize, mask: u8) -> bool {
        self.data[addr] & mask != 0
    }
    pub(super) fn set_bit(&mut self, addr: usize, mask: u8, on: bool) {
        if on {
            self.data[addr] |= mask
        } else {
            self.data[addr] &= !mask
        }
        if addr == 99 && mask == 2 {
            let old = word(&self.data, 237);
            if on != (old >= 16) {
                put(&mut self.data, 237, if on { 23 } else { 7 })
            }
        }
    }

    fn text_range(&self, f: Field, enhanced: bool) -> Range<usize> {
        match f {
            Program => 36..99,
            Title => 2..32,
            Directory => 101..165,
            Parameters if enhanced => {
                let e = self.enhanced.unwrap();
                e + 40..e + 104
            }
            Parameters => 165..229,
            _ => unreachable!(),
        }
    }

    fn number_offset(&self, f: Field, enhanced: bool) -> usize {
        if !enhanced {
            return match f {
                Memory => 34,
                XmsMin => self.standard.unwrap() + 2,
                XmsMax => self.standard.unwrap(),
                _ => unreachable!(),
            };
        }
        self.enhanced.unwrap()
            + match f {
                Desired => 0,
                Memory => 2,
                Foreground => 4,
                Background => 6,
                EmsMax => 8,
                EmsMin => 10,
                XmsMax => 12,
                XmsMin => 14,
                _ => unreachable!(),
            }
    }

    // UpdatePifScreen. Unlike other strings the title need not be terminated.
    pub(super) fn field(&self, f: Field, enhanced: bool) -> String {
        if f.number() {
            let v = word(&self.data, self.number_offset(f, enhanced));
            if f == Desired && v == 0 {
                String::new()
            } else {
                (v as i16).to_string()
            }
        } else {
            self.data[self.text_range(f, enhanced)]
                .iter()
                .copied()
                .take_while(|&b| b != 0)
                .map(from_oem)
                .collect::<String>()
                .trim_end_matches(' ')
                .to_owned()
        }
    }

    // UpdatePifStruct, UpdateParms and UpdatePif386Struc.
    pub(super) fn update(&mut self, f: Field, enhanced: bool, text: &str) -> Result<(), String> {
        let t = text.trim_matches(' ');
        if f.number() {
            let (lo, hi) = match f {
                Desired | Memory => (-1, 640),
                Foreground | Background => (1, 10000),
                EmsMin | XmsMin => (0, 16384),
                _ => (-1, 16384),
            };
            let value = if t.is_empty() && f == Desired {
                0
            } else {
                t.parse::<i32>().map_err(|_| BAD_NUM.to_owned())?
            };
            if !(lo..=hi).contains(&value) {
                return Err(format!("Enter a value from {lo} to {hi}."));
            }
            let off = self.number_offset(f, enhanced);
            put(&mut self.data, off, value as u16);
            return Ok(());
        }
        let mut bytes = Vec::new();
        for c in t.chars() {
            let c = if matches!(f, Program | Directory) {
                c.to_ascii_uppercase()
            } else {
                c
            };
            if c.is_control() {
                return Err("This field cannot contain control characters.".into());
            }
            bytes.push(to_oem(c).ok_or("The character is outside the DOS character set.")?);
        }
        if bytes.len() > f.len() {
            return Err("This field is too long.".into());
        }
        let r = self.text_range(f, enhanced);
        let dst = &mut self.data[r];
        dst.fill(b' ');
        dst[..bytes.len()].copy_from_slice(&bytes);
        if f != Title {
            dst[bytes.len()] = 0
        }
        // UpdateParms advances before writing the terminator. An empty
        // field therefore has two NULs before the spaces.
        if f == Parameters && bytes.is_empty() {
            dst[1] = 0;
        }
        if f == Parameters && !enhanced {
            self.set_bit(368, 0x40, !t.is_empty())
        }
        Ok(())
    }

    // DoFieldsWork followed by SavePifFile. Retain the original bytes if the
    // user saves an unchanged file, including historical zero checksum IDs.
    pub(super) fn encoded(&self, modified: bool) -> Result<Vec<u8>, String> {
        let mut b = self.data.clone();
        if !modified {
            if self.legacy {
                b.truncate(BASE)
            }
            return Ok(b);
        }
        if b[231] > b[232] && b[368] & 0x20 != 0 {
            return Err(BAD.into());
        }
        if word(&b, 32) != 0 && word(&b, 34) > word(&b, 32) {
            let min = word(&b, 34);
            put(&mut b, 32, min)
        }
        if let Some(e) = self.enhanced {
            for max in [e, e + 8, e + 12] {
                validate_pair(&b, max)?
            }
        }
        if let Some(s) = self.standard {
            validate_pair(&b, s)?
        }
        for c in &mut b[2..32] {
            if *c == 0 {
                *c = b' '
            }
        }
        b[1] = checksum(&b);
        Ok(b)
    }
}

// DoFieldsWork checks the final DOS filename separately from its path.
// Win16 lets users override these two warnings (MB_DEFBUTTON2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum NameWarning {
    Extension,
    Filename,
}

pub(super) fn name_warning(program: &str) -> Option<NameWarning> {
    let leaf = program.rsplit(['\\', ':']).next().unwrap_or_default();
    let (stem, ext) = leaf.rsplit_once('.').unwrap_or((leaf, ""));
    if !matches!(ext.to_ascii_uppercase().as_str(), "EXE" | "COM" | "BAT") {
        return Some(NameWarning::Extension);
    }
    if !(1..=8).contains(&stem.chars().count())
        || stem
            .chars()
            .any(|ch| ch.is_control() || "*?[]><|\"=+;,./".contains(ch))
    {
        return Some(NameWarning::Filename);
    }
    None
}

fn validate_pair(b: &[u8], max: usize) -> Result<(), String> {
    let cap = word(b, max);
    if cap != 0 && word(b, max + 2) > cap {
        Err(BAD_PAIR.into())
    } else {
        Ok(())
    }
}
fn checksum(b: &[u8]) -> u8 {
    b[2..BASE].iter().copied().fold(0, u8::wrapping_add)
}

// PIF.C SetHotKeyState, UpdateHotKeyStruc. These are PC set-1 codes,
// never macOS hardware key codes.
impl File {
    pub(super) fn hotkey(&self) -> (u16, u16) {
        let e = self.enhanced.unwrap();
        (word(&self.data, e + 24), word(&self.data, e + 26))
    }
    pub(super) fn set_hotkey(&mut self, scan: u16, modifiers: u16) {
        let e = self.enhanced.unwrap();
        put(&mut self.data, e + 24, scan);
        put(&mut self.data, e + 26, modifiers);
        put(&mut self.data, e + 28, if scan == 0 { 0 } else { 15 });
        self.data[e + 30] = 0;
        self.set_bit(e + 17, 0x40, scan != 0);
    }
    pub(super) fn graphics(&self) -> bool {
        word(&self.data, 237) >= 16
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn defaults_follow_win31_pifedit() {
        let f = File::new();
        let b = f.encoded(true).unwrap();
        assert_eq!(b.len(), 545);
        assert_eq!(word(&b, 385), 391);
        assert_eq!(word(&b, 407), 517);
        assert_eq!(word(&b, 533), 0xffff);
        assert_eq!(word(&b, 413), 640);
        assert_eq!(word(&b, 415), 128);
        assert_eq!(word(&b, 429), 0x1008);
        assert_eq!(b[431], 2);
        assert_eq!(b[433], 0x1f);
        assert_eq!(word(&b, 539), 0);
        assert_eq!(b[1], checksum(&b));
        assert_eq!(b, File::parse(b.clone()).unwrap().encoded(false).unwrap());
    }

    #[test]
    fn original_editor_test_com() {
        // TEST.PIF was saved by the original Windows 3.1 PIFEDIT after
        // entering TEST.COM in a blank 386 Enhanced dialog.
        let mut file = File::new();
        file.update(Program, true, "TEST.COM").unwrap();
        let bytes = file.encoded(true).unwrap();
        assert_eq!(bytes.len(), 545);
        assert_eq!(bytes[1], 0xac);
        let signature = bytes.iter().fold(0xcbf29ce484222325u64, |v, &b| {
            (v ^ u64::from(b)).wrapping_mul(0x100000001b3)
        });
        assert_eq!(signature, 0x923bb685619bf435);
    }

    #[test]
    fn reject_cycles_truncation_unknown_aliases() {
        let b = File::new().encoded(true).unwrap();
        for len in (0..b.len()).filter(|x| *x != 369) {
            assert!(File::parse(b[..len].to_vec()).is_err(), "len {len}");
        }
        for (at, value) in [
            (407, 391),
            (409, 0),
            (409, 450),
            (411, 103),
            (385, 65534),
            (533, 369),
        ] {
            let mut corrupt = b.clone();
            put(&mut corrupt, at, value);
            assert!(File::parse(corrupt).is_err());
        }
    }
    #[test]
    fn dos_name_validation_and_old_record_upgrade() {
        assert_eq!(name_warning(r"C:\TOOLS\EXAMPLE.COM"), None);
        assert_eq!(name_warning("name.txt"), Some(NameWarning::Extension));
        assert_eq!(name_warning("*.com"), Some(NameWarning::Filename));
        assert_eq!(
            name_warning("too_long_name.exe"),
            Some(NameWarning::Filename)
        );
        assert!(File::parse(vec![0; BASE]).is_err());
        let mut fresh = File::new();
        fresh.update(Program, true, "TEST.COM").unwrap();
        let mut raw = fresh.encoded(true).unwrap();
        raw.truncate(BASE);
        let mut legacy = File::parse(raw.clone()).unwrap();
        assert_eq!(raw, legacy.encoded(false).unwrap());
        assert_eq!(legacy.field(Desired, true), "128");
        legacy.update(Title, true, "PIF 3.1").unwrap();
        let upgraded = legacy.encoded(true).unwrap();
        assert_eq!(upgraded.len(), 545);
        assert_eq!(File::parse(upgraded).unwrap().field(Title, true), "PIF 3.1");
    }

    #[test]
    fn opaque_extension_survives_an_edit() {
        let mut raw = File::new().encoded(true).unwrap();
        let header = raw.len();
        let start = header + HEADER;
        put(&mut raw, 533, header as u16);
        raw.resize(start, 0);
        raw[header..header + 16].copy_from_slice(b"OTHER EXTENSION\0");
        put(&mut raw, header + 16, END);
        put(&mut raw, header + 18, start as u16);
        put(&mut raw, header + 20, 4);
        raw.extend_from_slice(&[9, 10, 0, 255]);
        let mut parsed = File::parse(raw.clone()).unwrap();
        parsed.update(Title, true, "DOS").unwrap();
        assert_eq!(parsed.encoded(true).unwrap()[header..], raw[header..]);
    }

    #[test]
    fn only_edited_fields_change() {
        let mut f = File::new();
        f.update(Program, true, r" c:\dos\edit.com ").unwrap();
        f.update(Title, true, "Café").unwrap();
        f.update(Parameters, true, "/386").unwrap();
        f.update(Parameters, false, "/286").unwrap();
        let b = f.encoded(true).unwrap();
        assert_eq!(&b[36..53], b"C:\\DOS\\EDIT.COM\0 ");
        assert_eq!(&b[2..6], b"Caf\x82");
        assert_eq!(b[368] & 64, 64);
        let mut loaded = File::parse(b).unwrap();
        assert_eq!(loaded.field(Title, true), "Café");
        assert_eq!(loaded.field(Parameters, true), "/386");
        assert_eq!(loaded.field(Parameters, false), "/286");
        loaded.update(EmsMin, true, "1025").unwrap();
        assert!(loaded.encoded(true).is_err());
        assert!(loaded.update(EmsMin, true, "-1").is_err());
        assert!(loaded.update(XmsMax, true, "16385").is_err());
        assert!(loaded.update(Title, true, &"x".repeat(31)).is_err());
    }
}
