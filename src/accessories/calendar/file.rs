//! Original Windows Calendar .CAL format, WIN31/APPS/CALENDAR/CAL.H,
//! CALDATA2.C (vrgbMagic), CALFILE.C (FReadDrFromFile, FWriteDrToFile),
//! CALFILE2.C (CleanSlate, FWriteHeader), CALTQR.C (StoreNotes, StoreQd).
//! Win16 WORD, BOOL and int all occupy two bytes. No native struct layout
//! enters the byte stream. Data once held in a swap file stays in a BTreeMap.
use std::collections::BTreeMap;
use time::{Date, Duration, macros::date};

pub const EPOCH: Date = date!(1980 - 01 - 01);
pub const LAST: Date = date!(2099 - 12 - 31);
pub const MAX_FILE: usize = 32766 * 64;
const BLOCK: usize = 64;
const INDEX: usize = 12;
const HEADER: usize = 10;
const NOTES: usize = 400;
const APPTS: usize = 32 * BLOCK - HEADER - NOTES;
const MAGIC: [u8; 8] = [0xb5, 0xa2, 0xb0, 0xb3, 0xb3, 0xb0, 0xa2, 0xb5];
const BAD: &str = "The selected file is not a valid Windows Calendar file.";
const FULL: &str = "This date is full. Remove some text or appointments.";
const ANSI: &str = "Calendar files use Windows ANSI. Use Western European characters.";
const EXTENDED: &str = "€\u{81}‚ƒ„…†‡ˆ‰Š‹Œ\u{8d}Ž\u{8f}\u{90}‘’“”•–—˜™š›œ\u{9d}žŸ";
pub const MARK_BOX: u16 = 128;
pub const MARK_PARENS: u16 = 256;
pub const MARK_CIRCLE: u16 = 512;
pub const MARK_CROSS: u16 = 1024;
pub const MARK_UNDER: u16 = 2048;

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Appointment {
    pub text: String,
    pub alarm: bool,
    pub special: bool,
}

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Day {
    pub marks: u16,
    pub notes: String,
    pub times: BTreeMap<u16, Appointment>,
}

#[derive(Debug, PartialEq)]
pub struct Book {
    pub days: BTreeMap<Date, Day>,
    pub interval: u16,
    pub start: u16,
    pub hour24: bool,
    pub early: u16,
    pub sound: bool,
}

impl Default for Book {
    fn default() -> Self {
        Self {
            days: BTreeMap::new(),
            interval: 60,
            start: 7 * 60,
            hour24: false,
            early: 0,
            sound: true,
        }
    }
}

// CALMONTH.C, DtFromPd3. The original D3 used zero-based months and days.
// Every fourth year is a leap year in the supported 1980..=2099 interval.
pub fn packed(d: Date) -> u16 {
    const BEFORE: [u16; 12] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
    let years = (d.year() - 1980) as u16;
    let m = d.month() as usize - 1;
    years * 365
        + years.div_ceil(4)
        + BEFORE[m]
        + u16::from(years.is_multiple_of(4) && m > 1)
        + u16::from(d.day() - 1)
}

fn encode(s: &str) -> Result<Vec<u8>, String> {
    s.chars()
        .map(|ch| match ch {
            '\u{1}'..='\u{7f}' | '\u{a0}'..='ÿ' => Ok(ch as u8),
            _ => EXTENDED
                .chars()
                .position(|c| c == ch)
                .map(|i| 128 + i as u8)
                .ok_or_else(|| ANSI.into()),
        })
        .collect()
}

fn decode(bytes: &[u8]) -> Result<String, String> {
    let bytes = bytes.strip_suffix(&[0]).ok_or(BAD)?;
    if bytes.contains(&0) {
        return Err(BAD.into());
    }
    Ok(bytes
        .iter()
        .map(|&b| match b {
            128..=159 => EXTENDED.chars().nth((b - 128) as usize).unwrap(),
            _ => char::from(b),
        })
        .collect())
}

fn word(buf: &[u8], at: usize) -> Result<u16, String> {
    let two = buf.get(at..at + 2).ok_or(BAD)?;
    Ok(u16::from_le_bytes([two[0], two[1]]))
}

fn put(buf: &mut [u8], at: usize, n: u16) {
    buf[at..at + 2].copy_from_slice(&n.to_le_bytes());
}

impl Day {
    pub fn clean(&mut self) {
        self.times
            .retain(|_, a| a.alarm || a.special || !a.text.is_empty());
    }

    pub fn empty(&self) -> bool {
        self.marks == 0 && self.notes.is_empty() && self.times.is_empty()
    }

    pub fn record(&self, d: Date) -> Result<Vec<u8>, String> {
        let mut out = vec![0; HEADER];
        if !self.notes.is_empty() {
            out.extend(encode(&self.notes.replace('\n', "\r\n"))?);
            out.push(0);
        }
        let note_len = out.len() - HEADER;
        if note_len > NOTES {
            return Err(FULL.into());
        }
        for (&time, a) in &self.times {
            let bytes = encode(&a.text)?;
            if bytes.len() > 80 {
                return Err("An appointment may contain at most 80 characters.".into());
            }
            if time >= 1440 {
                return Err(BAD.into());
            }
            out.push(5 + bytes.len() as u8);
            out.push(u8::from(a.alarm) | u8::from(a.special) << 1);
            out.extend(time.to_le_bytes());
            out.extend(bytes);
            out.push(0);
        }
        let appt_len = out.len() - HEADER - note_len;
        if appt_len > APPTS {
            return Err(FULL.into());
        }
        if note_len + appt_len == 0 {
            return Ok(vec![]);
        }
        put(&mut out, 2, packed(d));
        put(&mut out, 4, 1);
        put(&mut out, 6, note_len as u16);
        put(&mut out, 8, appt_len as u16);
        out.resize(out.len().next_multiple_of(BLOCK), 0);
        Ok(out)
    }

    fn parse(&mut self, d: Date, buf: &[u8]) -> Result<(), String> {
        if word(buf, 2)? != packed(d) {
            return Err(BAD.into());
        }
        let note_len = word(buf, 6)? as usize;
        let appt_len = word(buf, 8)? as usize;
        let start = HEADER + note_len;
        if note_len > NOTES || appt_len > APPTS || start + appt_len > buf.len() {
            return Err(BAD.into());
        }
        if note_len > 0 {
            self.notes = decode(&buf[HEADER..start])?
                .replace("\r\r\n", "")
                .replace("\r\n", "\n");
        }
        let mut data = &buf[start..start + appt_len];
        while !data.is_empty() {
            let n = data[0] as usize;
            if !(5..=85).contains(&n) || n > data.len() {
                return Err(BAD.into());
            }
            let tm = word(data, 2)?;
            if tm >= 1440 || self.times.contains_key(&tm) {
                return Err(BAD.into());
            }
            self.times.insert(
                tm,
                Appointment {
                    alarm: data[1] & 1 != 0,
                    special: data[1] & 2 != 0,
                    text: decode(&data[4..n])?,
                },
            );
            data = &data[n..];
        }
        Ok(())
    }
}

impl Book {
    pub fn serialize(&self) -> Result<Vec<u8>, String> {
        let count = self.days.values().filter(|day| !day.empty()).count();
        if count > u16::MAX as usize / INDEX {
            return Err("Too many dates for one Calendar file.".into());
        }
        let mut out = vec![0; BLOCK + (count * INDEX).next_multiple_of(BLOCK)];
        out[..MAGIC.len()].copy_from_slice(&MAGIC);
        let mode = match self.interval {
            15 => 0,
            30 => 1,
            60 => 2,
            _ => return Err(BAD.into()),
        };
        for (i, v) in [
            count as u16,
            self.early,
            u16::from(self.sound),
            mode,
            self.interval,
            u16::from(self.hour24),
            self.start,
        ]
        .into_iter()
        .enumerate()
        {
            put(&mut out, 8 + 2 * i, v);
        }
        for (i, (&date, day)) in self.days.iter().filter(|(_, day)| !day.empty()).enumerate() {
            let dr = day.record(date)?;
            let block = if dr.is_empty() {
                u16::MAX
            } else {
                (out.len() / BLOCK) as u16
            };
            let alarms = day.times.values().filter(|a| a.alarm).count() as u16;
            for (j, value) in [packed(date), day.marks, alarms, block, u16::MAX, u16::MAX]
                .into_iter()
                .enumerate()
            {
                put(&mut out, BLOCK + i * INDEX + j * 2, value);
            }
            out.extend(dr);
            if out.len() > MAX_FILE {
                return Err("The Calendar file is too large.".into());
            }
        }
        Ok(out)
    }

    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        // CALFILE2.C explicitly begins its signature loop at byte 6.
        if bytes.len() < BLOCK || bytes.len() > MAX_FILE || bytes[6..8] != MAGIC[6..8] {
            return Err(BAD.into());
        }
        let n = word(bytes, 8)? as usize;
        if n > u16::MAX as usize / INDEX || BLOCK + n * INDEX > bytes.len() {
            return Err(BAD.into());
        }
        let mut book = Self {
            days: BTreeMap::new(),
            early: word(bytes, 10)?,
            sound: word(bytes, 12)? != 0,
            interval: word(bytes, 16)?,
            hour24: word(bytes, 18)? != 0,
            start: word(bytes, 20)?,
        };
        if !matches!(book.interval, 15 | 30 | 60) || book.start >= 1440 || book.early > 10 {
            return Err(BAD.into());
        }
        for i in 0..n {
            let dd = BLOCK + i * INDEX;
            let dt = word(bytes, dd)?;
            if dt > packed(LAST) {
                return Err(BAD.into());
            }
            let date = EPOCH + Duration::days(i64::from(dt));
            let mut day = Day {
                marks: word(bytes, dd + 2)?,
                ..Day::default()
            };
            let dl = word(bytes, dd + 6)?;
            if dl != u16::MAX {
                let start = dl as usize * BLOCK;
                if start < BLOCK + n * INDEX {
                    return Err(BAD.into());
                }
                day.parse(date, bytes.get(start..).ok_or(BAD)?)?;
            }
            if book.days.insert(date, day).is_some() {
                return Err(BAD.into());
            }
        }
        Ok(book)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // Written by source-built Calendar, 2026-12-28 at 7 AM.
    const SAMPLE: &[u8] = include_bytes!("sample.cal");
    #[test]
    fn original_calendar_binary_round_trip() {
        let book = Book::parse(SAMPLE).unwrap();
        let day = &book.days[&date!(2026 - 12 - 28)];
        assert_eq!(day.notes, "notes");
        assert_eq!(day.times[&420].text, "hello");
        assert_eq!(book.serialize().unwrap(), SAMPLE);
    }

    #[test]
    fn dt_from_pd3_matches_each_valid_win31_date() {
        assert_eq!(packed(LAST), 0xab35);
        for i in 0..=0xab35 {
            assert_eq!(packed(EPOCH + Duration::days(i)), i as u16);
        }
    }

    #[test]
    fn corrupt_index_and_qr_are_rejected() {
        for i in 0..154 {
            assert!(Book::parse(&SAMPLE[..i]).is_err());
        }
        for (pos, value) in [(70, 255), (144, 0), (144, 255), (152, 0)] {
            let mut data = SAMPLE.to_vec();
            data[pos] = value;
            assert!(Book::parse(&data).is_err());
        }
    }

    #[test]
    fn descriptors_marks_and_alarms_across_multiple_blocks() {
        let mut book = Book::default();
        for d in 1..=8 {
            book.days
                .entry(date!(1992 - 04 - 01).replace_day(d).unwrap())
                .or_default()
                .marks = MARK_CROSS | MARK_PARENS;
        }
        let day = book.days.entry(LAST).or_default();
        day.notes = "One\nTwo\nThree éß".into();
        day.times.insert(
            722,
            Appointment {
                text: "ééé".repeat(25),
                alarm: true,
                special: true,
            },
        );
        assert_eq!(Book::parse(&book.serialize().unwrap()).unwrap(), book);
    }
}
