//! RECORDER/FILEIO.C OpenIt, SaveIt; RECORDLL.H packed filemacro,
//! RECORDERMSG; RECORDLL.C JRHook, RecordEvent, StopRecord, PBMessage.
//! Local-only substitution for the global hooks. Record and replay inside
//! Recorder's own scratch area. Never dispatch messages to other windows.
use super::*;

const WM_KEYDOWN: u16 = 0x100;
const WM_KEYUP: u16 = 0x101;
const WM_MOUSEMOVE: u16 = 0x200;
const WM_DOWN: u16 = 0x201;
const WM_UP: u16 = 0x202;
const FILE_LIMIT: usize = 16 * 1024 * 1024;
#[derive(Clone, Copy, Debug, PartialEq)]
struct Message {
    kind: u16,
    x: u16,
    y: u16,
    ticks: u16,
}
impl Message {
    fn read(r: &mut Reader<'_>) -> Result<Self, String> {
        let msg = Self {
            kind: r.word()?,
            x: r.word()?,
            y: r.word()?,
            ticks: r.word()?,
        };
        r.word()?; // module!class pointer. Never resolve or dispatch to the original target.
        Ok(msg)
    }
    fn write(self, dst: &mut Vec<u8>, target: u16) {
        for v in [self.kind, self.x, self.y, self.ticks, target] {
            word(dst, v)
        }
    }
}
#[derive(Default)]
struct Recording {
    name: String,
    messages: Vec<Message>,
    screen: (u16, u16),
    // Retain the original segments when reading an existing REC file.
    original: Option<(Vec<u8>, Vec<u8>, Vec<u8>)>,
}
impl Recording {
    fn code(&self) -> Vec<u8> {
        let count = (1 + self.messages.len()) as u16;
        let mut dst = Vec::new();
        Message {
            kind: 0x38,
            x: count,
            y: 0,
            ticks: 0,
        }
        .write(&mut dst, 0);
        for &m in &self.messages {
            m.write(&mut dst, 10 * count)
        }
        dst.extend_from_slice(b"PLAUSIBLE!RecorderPad\0");
        dst
    }
    fn read_all(bytes: &[u8]) -> Result<Vec<Self>, String> {
        let mut r = Reader(bytes);
        if r.word()? != 0x1776 || r.word()? != 6 {
            return Err("Expected a version 6 Recorder file.".into());
        }
        let at = r.dword()? as usize;
        let n = usize::from(r.word()?);
        let mut index = Reader(bytes.get(at..).ok_or("Missing macro list.")?);
        if index.word()? != 0x1969 {
            return Err("Invalid macro list.".into());
        }
        let mut out = Vec::new();
        let mut total = 0;
        for _ in 0..n {
            // MAKEFILE uses -Zp. filemacro has no padding after hotkey.
            let header = index.take(60)?;
            let mut f = Reader(header);
            f.take(3)?;
            let mut segment = |tag: u16| -> Result<&[u8], String> {
                let length = usize::from(f.word()?);
                let pos = f.dword()? as usize;
                if tag == 0x1492 && length == 0 {
                    return Ok(&[]);
                }
                total += length;
                if total > FILE_LIMIT {
                    return Err("Recorder data too large.".into());
                }
                let mut source = Reader(bytes.get(pos..at).ok_or("Invalid macro offset.")?);
                if source.word()? != tag {
                    return Err("Invalid macro segment.".into());
                }
                source.take(length)
            };
            let code = segment(0x1789)?;
            let desc = segment(0x1492)?;
            let screen = (f.word()?, f.word()?);
            let name = decode(f.string(41)?);
            let mut segment = Reader(code);
            let count = Message::read(&mut segment)?.x as usize;
            if count == 0 || count * 10 > code.len() {
                return Err("Invalid Recorder message count.".into());
            }
            let mut messages = Vec::new();
            for _ in 1..count {
                messages.push(Message::read(&mut segment)?)
            }
            out.push(Self {
                name,
                messages,
                screen,
                original: Some((header.into(), code.into(), desc.into())),
            })
        }
        Ok(out)
    }
    fn write_all(all: &[Self]) -> Result<Vec<u8>, String> {
        if all.len() > u16::MAX as usize {
            return Err("Too many macros.".into());
        }
        let mut out = Vec::new();
        let mut index = Vec::new();
        word(&mut out, 0x1776);
        word(&mut out, 6);
        dword(&mut out, 0);
        word(&mut out, all.len() as u16);
        word(&mut index, 0x1969);
        for item in all {
            let (mut header, code, desc) = if let Some(data) = &item.original {
                data.clone()
            } else {
                let mut head = vec![0; 60];
                head[1] = 0x38; // window relative, target window, recorded speed
                head[15..17].copy_from_slice(&item.screen.0.to_le_bytes());
                head[17..19].copy_from_slice(&item.screen.1.to_le_bytes());
                let name = ansi(&item.name)?;
                if name.len() > 40 || item.messages.len() > 5000 {
                    return Err("Macro is too large.".into());
                }
                head[19..19 + name.len()].copy_from_slice(&name);
                (head, item.code(), Vec::new())
            };
            for (offset, tag, data) in [(3, 0x1789, code), (9, 0x1492, desc)] {
                let pos = if data.is_empty() { 0 } else { out.len() as u32 };
                header[offset..offset + 2].copy_from_slice(&(data.len() as u16).to_le_bytes());
                header[offset + 2..offset + 6].copy_from_slice(&pos.to_le_bytes());
                if !data.is_empty() {
                    word(&mut out, tag);
                    out.extend_from_slice(&data)
                }
            }
            index.extend_from_slice(&header);
            if out.len() + index.len() > FILE_LIMIT {
                return Err("Macro file too large.".into());
            }
        }
        let pos = out.len() as u32;
        out[4..8].copy_from_slice(&pos.to_le_bytes());
        out.extend_from_slice(&index);
        Ok(out)
    }
}
#[derive(Default)]
pub struct Recorder {
    macros: Vec<Recording>,
    path: Option<PathBuf>,
    dirty: bool,
    index: usize,
    prompt: Option<Prompt>,
    now: u64,
    last: u64,
    recording: bool,
    drag: bool,
    fast: bool,
    playing: Option<(usize, u64)>,
    shown: usize,
}
impl Recorder {
    fn stop(&mut self) {
        self.drag = false;
        self.playing = None;
        if self.recording && self.macros[self.index].messages.is_empty() {
            self.macros.remove(self.index);
            self.index = self.index.saturating_sub(1);
        }
        self.recording = false;
    }
    fn start(&mut self, name: String) {
        self.stop();
        self.index = self.macros.len();
        self.macros.push(Recording {
            name,
            ..Default::default()
        });
        self.shown = 0;
        self.recording = true;
        self.last = self.now;
    }
    fn record(&mut self, kind: u16, x: u16, y: u16) {
        let messages = &mut self.macros[self.index].messages;
        let ticks = if messages.is_empty() {
            0
        } else {
            ((self.now.saturating_sub(self.last) + 27) / 55).min(65535) as u16
        };
        messages.push(Message { kind, x, y, ticks });
        self.shown = messages.len();
        self.last = self.now;
        self.dirty = true;
    }
    fn playback(&mut self) {
        self.stop();
        self.shown = 0;
        if !self.macros.is_empty() {
            self.playing = Some((0, self.now));
            self.tick(self.now)
        }
    }
    fn tick(&mut self, now: u64) {
        self.now = now;
        while let Some((i, last)) = self.playing {
            let Some(m) = self.macros[self.index].messages.get(i) else {
                self.playing = None;
                break;
            };
            let due = last
                + if self.fast {
                    0
                } else {
                    u64::from(m.ticks) * 55
                };
            if now < due {
                break;
            }
            self.shown = i + 1;
            self.playing = Some((i + 1, due));
        }
    }
    fn top(&self, h: i32) -> usize {
        self.index.saturating_sub((h / 32).max(1) as usize - 1)
    }
}
impl App for Recorder {
    fn title(&self) -> String {
        caption("Recorder", self.path())
    }
    fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }
    fn dirty(&self) -> bool {
        self.dirty
    }
    fn extensions(&self) -> Vec<&'static str> {
        vec!["rec"]
    }
    fn new_document(&mut self) {
        *self = Self::default()
    }
    fn load(&mut self, p: &Path) -> Result<(), String> {
        let macros = Recording::read_all(&read_file(p, FILE_LIMIT)?)?;
        *self = Self {
            macros,
            path: Some(p.into()),
            ..Default::default()
        };
        Ok(())
    }
    fn save(&mut self, p: &Path) -> Result<(), String> {
        self.stop();
        write_file(p, &Recording::write_all(&self.macros)?)?;
        self.path = Some(p.into());
        self.dirty = false;
        Ok(())
    }
    fn menus(&self) -> Vec<Menu> {
        let busy = self.recording || self.playing.is_some();
        let picked = !self.macros.is_empty() && !busy;
        vec![
            file_menu(),
            (
                "&Macro",
                vec![
                    Item::new("&Run", "run").enabled(picked),
                    Item::new("Re&cord...", "record").enabled(!busy),
                    Item::new("&Stop\tEsc", "stop").enabled(busy),
                    Item::new("&Delete", "delete").enabled(picked),
                    Item::new("&Properties...", "props").enabled(picked),
                ],
            ),
            (
                "&Options",
                vec![
                    Item::new("&Recorded Speed", "speed").checked(!self.fast),
                    Item::new("&Fast", "fast").checked(self.fast),
                ],
            ),
            help("&About Recorder..."),
        ]
    }
    fn event(&mut self, e: Event, w: i32, h: i32) -> Action {
        if let Event::Tick(t) = e {
            self.tick(t);
            return Action::None;
        }
        if let Some(p) = &mut self.prompt {
            match p.event(e, w, h) {
                Reply::Accept => {
                    let p = self.prompt.take().unwrap();
                    if p.text.trim().is_empty() {
                        return Action::Message(self.title(), "Enter a macro name.".into());
                    }
                    if let Err(s) = ansi(&p.text) {
                        return Action::Message(self.title(), s);
                    }
                    self.start(p.text)
                }
                Reply::Cancel => self.prompt = None,
                Reply::Wait => (),
            }
            return Action::None;
        }
        if matches!(
            e,
            Event::Blur | Event::Key(Key::Escape, _) | Event::Command("stop")
        ) {
            self.stop();
            return Action::None;
        }
        if self.recording {
            // Only app-local key presses and left-button drags. No global
            // key capture, OS event injection, shortcut or hotkey registration.
            if self.shown >= 4998 {
                self.stop();
                return Action::Message(self.title(), "Macro is full.".into());
            }
            match e {
                Event::Key(k, m) if !m.alt && !m.shortcut() => {
                    let vk = match k {
                        Key::Char(c) if c.is_ascii_alphanumeric() => c.to_ascii_uppercase() as u16,
                        Key::Backspace => 8,
                        Key::Tab => 9,
                        Key::Enter => 13,
                        Key::Space => 32,
                        Key::Left => 37,
                        Key::Up => 38,
                        Key::Right => 39,
                        Key::Down => 40,
                        _ => return Action::None,
                    };
                    self.record(WM_KEYDOWN, vk, 1);
                    self.record(WM_KEYUP, vk, 1)
                }
                Event::Down(x, y, Mouse::Left, _, _)
                | Event::Up(x, y, Mouse::Left, _)
                | Event::Move(x, y, _) => {
                    let kind = match e {
                        Event::Down(..) => {
                            self.drag = true;
                            WM_DOWN
                        }
                        Event::Up(..) if self.drag => {
                            self.drag = false;
                            WM_UP
                        }
                        Event::Move(..) if self.drag => WM_MOUSEMOVE,
                        _ => return Action::None,
                    };
                    self.macros[self.index].screen = (w as u16, h as u16);
                    self.record(
                        kind,
                        x.clamp(0, w.max(0)) as u16,
                        y.clamp(0, h.max(0)) as u16,
                    );
                }
                _ => (),
            }
            return Action::None;
        }
        if self.playing.is_some() {
            return Action::None;
        }
        match e {
            Event::Command("record") => {
                self.prompt = Some(Prompt::new(
                    "record",
                    "Record in this window",
                    format!("Macro {}", self.macros.len() + 1),
                    40,
                ))
            }
            Event::Command("run") | Event::Key(Key::Enter, _) => self.playback(),
            Event::Command("delete") if !self.macros.is_empty() => {
                self.macros.remove(self.index);
                self.index = self.index.saturating_sub(1);
                self.shown = 0;
                self.dirty = true;
            }
            Event::Command("props") if !self.macros.is_empty() => {
                let m = &self.macros[self.index];
                return Action::Message(
                    m.name.clone(),
                    format!(
                        "{} messages, {} ms. Playback stays in this window.",
                        m.messages.len(),
                        m.messages
                            .iter()
                            .map(|m| u64::from(m.ticks) * 55)
                            .sum::<u64>()
                    ),
                );
            }
            Event::Command("speed") => self.fast = false,
            Event::Command("fast") => self.fast = true,
            Event::Command(s) => return command(s),
            Event::Key(k, m) if m.shortcut() => return command(shortcut(k)),
            Event::Key(Key::Up, _) => {
                self.index = self.index.saturating_sub(1);
                self.shown = 0
            }
            Event::Key(Key::Down, _) if self.index + 1 < self.macros.len() => {
                self.index += 1;
                self.shown = 0
            }
            Event::Down(_, y, Mouse::Left, _, count) => {
                let i = self.top(h) + (y.max(0) / 16) as usize;
                if i < self.macros.len() && y < h / 2 {
                    self.index = i;
                    self.shown = 0;
                    if count > 1 {
                        self.playback()
                    }
                }
            }
            _ => (),
        }
        Action::None
    }
    fn draw(&self, c: &mut Canvas, r: Rect, _: bool, _: u64) {
        c.fill(r, WHITE);
        if let Some(mac) = self.macros.get(self.index) {
            let top = self.top(r.h);
            for (n, m) in self
                .macros
                .iter()
                .enumerate()
                .skip(top)
                .take((r.h / 32).max(1) as usize)
            {
                let y = r.y + (n - top) as i32 * 16;
                if n == self.index {
                    c.fill(Rect::new(r.x, y, r.w, 16), NAVY)
                }
                c.text(
                    r.x + 3,
                    y,
                    &m.name,
                    Font::System,
                    if n == self.index { WHITE } else { BLACK },
                )
            }
            let pad = Rect::new(r.x, r.y + r.h / 2, r.w, r.h / 2);
            let status = if self.recording {
                "Recording here. Type or drag. Esc stops."
            } else if self.playing.is_some() {
                "Playing here. Esc stops."
            } else {
                "Local playback"
            };
            c.fill(Rect::new(pad.x, pad.y, pad.w, 18), GRAY);
            c.text(pad.x + 4, pad.y + 2, status, Font::NormalBold, BLACK);
            let inner = Rect::new(pad.x, pad.y + 18, pad.w, pad.h - 18);
            c.push_clip(inner);
            let mut pointer = None;
            let mut keys = String::new();
            let scale =
                |v: u16, n: i32, d: u16| i32::from(v.min(d)) * n.max(0) / i32::from(d.max(1));
            for msg in mac.messages.iter().take(self.shown) {
                match msg.kind & 0x3fff {
                    WM_DOWN | WM_MOUSEMOVE | WM_UP => {
                        let x = inner.x + scale(msg.x, inner.w - 1, mac.screen.0);
                        let y = inner.y + scale(msg.y, inner.h - 1, mac.screen.1);
                        if let Some((px, py)) = pointer {
                            c.line(px, py, x, y, NAVY)
                        }
                        c.fill(Rect::new(x - 1, y - 1, 3, 3), NAVY);
                        pointer = if msg.kind == WM_UP {
                            None
                        } else {
                            Some((x, y))
                        };
                    }
                    WM_KEYDOWN => match msg.x as u8 {
                        8 => {
                            keys.pop();
                        }
                        13 => keys.push('\n'),
                        32..=126 => keys.push(msg.x as u8 as char),
                        _ => (),
                    },
                    _ => (),
                }
            }
            for (i, line) in keys.lines().enumerate() {
                c.text(
                    inner.x + 2,
                    inner.y + 2 + 15 * i as i32,
                    line,
                    Font::Fixed,
                    BLACK,
                )
            }
            c.pop_clip()
        }
        if let Some(p) = &self.prompt {
            p.draw(c, r)
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn journal_timing_and_file() {
        let mut r = Recorder::default();
        r.start("Drag".into());
        r.tick(50);
        r.record(WM_DOWN, 1, 2);
        r.tick(132);
        r.record(WM_MOUSEMOVE, 5, 9);
        r.tick(215);
        r.record(WM_UP, 6, 10);
        r.stop();
        assert_eq!(
            r.macros[0]
                .messages
                .iter()
                .map(|m| m.ticks)
                .collect::<Vec<_>>(),
            [0, 1, 2]
        );
        r.playback();
        assert_eq!(r.shown, 1);
        r.tick(270);
        assert_eq!(r.shown, 2);
        r.tick(380);
        assert_eq!(r.shown, 3);
        let bytes = Recording::write_all(&r.macros).unwrap();
        assert_eq!(&bytes[..4], &[0x76, 0x17, 6, 0]);
        let loaded = Recording::read_all(&bytes).unwrap();
        assert_eq!(loaded[0].messages, r.macros[0].messages);
        assert_eq!(Recording::write_all(&loaded).unwrap(), bytes);
        for n in 0..bytes.len() {
            assert!(Recording::read_all(&bytes[..n]).is_err())
        }
    }
}
