//! TERMINAL/MODEMINP.C modemInp, pCR, pLF, pBackSpace, pTab,
//! pCursHome and pCursRelative. Native substitute for the modem input
//! loop in RDMODEM.C: local echo or a file. No serial/network endpoints.
use super::*;
use crate::notepad::scroll::{Bar, Part};
use std::collections::VecDeque;
const WIDTH: usize = 80;
const HEIGHT: usize = 24;
const BUFFER: usize = 100; // DCUTIL1.C DEFBUFFERLINES
const EMPTY: [u8; WIDTH] = [b' '; WIDTH];
#[derive(Default)]
enum State {
    #[default]
    Normal,
    Escape,
    Csi(Vec<u8>),
}
pub struct Terminal {
    rows: VecDeque<[u8; WIDTH]>,
    x: usize,
    y: usize,
    top: usize,
    left: usize,
    state: State,
    echo: bool,
    wrap: bool,
    crlf: bool,
    vt: bool,
    selected: bool,
    drag: Option<(bool, i32)>,
    path: Option<PathBuf>,
}
impl Default for Terminal {
    fn default() -> Self {
        Self {
            rows: VecDeque::from(vec![EMPTY; HEIGHT]),
            x: 0,
            y: 0,
            top: 0,
            left: 0,
            state: State::Normal,
            echo: true,
            wrap: true,
            crlf: true,
            vt: true,
            selected: false,
            drag: None,
            path: None,
        }
    }
}
impl Terminal {
    fn current(&self) -> usize {
        self.rows.len() - HEIGHT + self.y
    }
    fn lf(&mut self) {
        if self.y + 1 < HEIGHT {
            self.y += 1
        } else {
            if self.rows.len() == BUFFER {
                self.rows.pop_front();
            }
            self.rows.push_back(EMPTY);
        }
    }
    fn csi(&mut self, params: &[u8], op: u8) {
        let mut values = params.split(|&c| c == b';').map(|p| {
            std::str::from_utf8(p)
                .ok()
                .and_then(|s| s.parse::<u16>().ok())
                .unwrap_or(0) as usize
        });
        let value = values.next().unwrap_or(0);
        let n = value.max(1);
        let row = self.current();
        match op {
            b'A' => self.y = self.y.saturating_sub(n),
            b'B' => self.y = (self.y + n).min(HEIGHT - 1),
            b'C' => self.x = (self.x + n).min(WIDTH - 1),
            b'D' => self.x = self.x.saturating_sub(n),
            b'H' | b'f' => {
                self.y = n.min(HEIGHT) - 1;
                self.x = values.next().unwrap_or(1).clamp(1, WIDTH) - 1;
            }
            b'K' | b'J' if value <= 2 => {
                if value != 1 {
                    self.rows[row][self.x..].fill(b' ')
                }
                if value != 0 {
                    self.rows[row][..=self.x].fill(b' ')
                }
                if op == b'J' {
                    for i in self.rows.len() - HEIGHT..self.rows.len() {
                        if (i < row && value != 0) || (i > row && value != 1) {
                            self.rows[i] = EMPTY
                        }
                    }
                }
            }
            _ => (),
        }
    }
    fn feed(&mut self, bytes: &[u8]) {
        self.selected = false;
        for &ch in bytes {
            if ch == 27 && self.vt {
                self.state = State::Escape;
                continue;
            }
            match std::mem::take(&mut self.state) {
                State::Escape => {
                    match ch {
                        b'[' => self.state = State::Csi(Vec::new()),
                        b'D' => self.lf(),
                        b'E' => {
                            self.x = 0;
                            self.lf()
                        }
                        _ => (),
                    }
                    continue;
                }
                State::Csi(mut params) => {
                    if (0x40..=0x7e).contains(&ch) {
                        self.csi(&params, ch)
                    } else if params.len() < 32 {
                        params.push(ch);
                        self.state = State::Csi(params)
                    }
                    continue;
                }
                State::Normal => (),
            }
            match ch {
                b'\r' => self.x = 0,
                b'\n' => self.lf(),
                8 => self.x = self.x.saturating_sub(1),
                b'\t' if self.vt => self.x = ((self.x / 8 + 1) * 8).min(WIDTH - 1),
                0..=31 | 127 => (),
                _ => {
                    let row = self.current();
                    self.rows[row][self.x] = ch;
                    if self.x < WIDTH - 1 {
                        self.x += 1
                    } else if self.wrap {
                        self.x = 0;
                        self.lf()
                    }
                }
            }
        }
    }
    fn text(&self) -> String {
        let lines: Vec<_> = self
            .rows
            .iter()
            .map(|row| decode(row).trim_end_matches(' ').to_string())
            .collect();
        lines.join("\r\n").trim_end_matches("\r\n").to_owned()
    }
    fn bars(&self, r: Rect) -> [Bar; 2] {
        let max_y = self
            .rows
            .len()
            .saturating_sub(((r.h - 17) / 15).max(1) as usize);
        let max_x = WIDTH.saturating_sub(((r.w - 17) / 8).max(1) as usize);
        [
            Bar {
                rect: Rect::new(r.x, r.bottom() - 17, r.w - 16, 17),
                vertical: false,
                position: self.left.min(max_x),
                max: max_x,
            },
            Bar {
                rect: Rect::new(r.right() - 17, r.y, 17, r.h - 16),
                vertical: true,
                position: self.top.min(max_y),
                max: max_y,
            },
        ]
    }
    fn scroll(&mut self, bar: Bar, part: Part, at: i32) {
        let page = (if bar.vertical {
            bar.rect.h / 15
        } else {
            bar.rect.w / 8
        })
        .max(1) as usize;
        let value = match part {
            Part::Previous => bar.position.saturating_sub(1),
            Part::Next => bar.position + 1,
            Part::PageBack => bar.position.saturating_sub(page),
            Part::PageForward => bar.position + page,
            Part::Thumb(n) => {
                self.drag = Some((bar.vertical, n));
                bar.drag(at, n)
            }
        }
        .min(bar.max);
        if bar.vertical {
            self.top = value
        } else {
            self.left = value
        }
    }
    fn clear(&mut self) {
        self.rows = VecDeque::from(vec![EMPTY; HEIGHT]);
        self.selected = false;
        self.x = 0;
        self.y = 0;
        self.left = 0;
        self.top = 0;
        self.state = State::Normal;
        self.drag = None;
    }
}
impl App for Terminal {
    fn title(&self) -> String {
        caption("Terminal", self.path.as_deref())
    }
    fn extensions(&self) -> Vec<&'static str> {
        vec!["txt", "log", "ans"]
    }
    fn load(&mut self, p: &Path) -> Result<(), String> {
        let text = read_file(p, 4 * 1024 * 1024)?;
        self.clear();
        self.path = Some(p.into());
        // The View Text File command accepts native LF as well as DOS CRLF.
        for line in text.split_inclusive(|&b| b == b'\n') {
            self.feed(line);
            if line.ends_with(b"\n") {
                self.x = 0
            }
        }
        self.top = self.rows.len() - HEIGHT;
        Ok(())
    }
    fn export(&self, _: &str, p: &Path) -> Result<(), String> {
        write_file(p, &ansi(&self.text())?)
    }
    fn new_document(&mut self) {
        *self = Self::default()
    }
    fn menus(&self) -> Vec<Menu> {
        vec![
            (
                "&File",
                vec![
                    Item::new("&New", "new"),
                    Item::new("&Open Text...", "open"),
                    Item::new("Save &Buffer...", "export"),
                    Item::sep(),
                    Item::new("E&xit", "close"),
                ],
            ),
            (
                "&Edit",
                vec![
                    Item::new("&Copy\tCtrl+C", "copy"),
                    Item::new("&Paste\tCtrl+V", "paste"),
                    Item::new("Select &All", "all"),
                    Item::sep(),
                    Item::new("Cl&ear Buffer", "clear"),
                ],
            ),
            (
                "&Settings",
                vec![
                    Item::new("&Local Echo", "echo").checked(self.echo),
                    Item::new("Line &Wrap", "wrap").checked(self.wrap),
                    Item::new("&Append LF to Enter", "crlf").checked(self.crlf),
                    Item::sep(),
                    Item::new("&TTY", "tty").checked(!self.vt),
                    Item::new("&VT100 (basic)", "vt").checked(self.vt),
                ],
            ),
            ("&Phone", vec![Item::new("Offline", "").enabled(false)]),
            ("&Transfers", vec![Item::new("&View Text File...", "open")]),
            help("&About Terminal..."),
        ]
    }
    fn event(&mut self, e: Event, w: i32, h: i32) -> Action {
        let bars = self.bars(Rect::new(0, 0, w, h));
        match e {
            Event::Key(k, m) if m.shortcut() => {
                return self.event(Event::Command(shortcut(k)), w, h);
            }
            Event::Command(s) => match s {
                "save" | "export" => return Action::Export("buffer", "Terminal.txt".into()),
                "echo" => self.echo = !self.echo,
                "wrap" => self.wrap = !self.wrap,
                "crlf" => self.crlf = !self.crlf,
                "vt" | "tty" => {
                    self.vt = s == "vt";
                    self.state = State::Normal
                }
                "clear" => self.clear(),
                "all" => self.selected = true,
                "copy" => return Action::Copy(self.text()),
                _ => return command(s),
            },
            Event::Down(x, y, Mouse::Left, _, _) => {
                self.selected = false;
                for bar in bars {
                    if bar.rect.contains(x, y) {
                        let at = bar.along(x, y);
                        self.scroll(bar, bar.hit(at), at);
                        break;
                    }
                }
            }
            Event::Move(x, y, _) => {
                if let Some((v, grab)) = self.drag {
                    let bar = bars[v as usize];
                    self.scroll(bar, Part::Thumb(grab), bar.along(x, y))
                }
            }
            Event::Up(..) | Event::Blur => self.drag = None,
            Event::Scroll(_, _, _, dy, _) => {
                self.top = bars[1]
                    .position
                    .saturating_add_signed(-(dy as isize))
                    .min(bars[1].max)
            }
            Event::Key(Key::PageUp, _) => self.scroll(bars[1], Part::PageBack, 0),
            Event::Key(Key::PageDown, _) => self.scroll(bars[1], Part::PageForward, 0),
            Event::Text(_) | Event::Paste(_) | Event::Key(..) if self.echo => {
                match e {
                    Event::Text(t) | Event::Paste(t) => {
                        let t = t.replace("\r\n", "\n");
                        let data = if self.crlf {
                            t.replace('\n', "\r\n")
                        } else {
                            t
                        };
                        match ansi(&data) {
                            Ok(b) => self.feed(&b),
                            Err(msg) => return Action::Message(self.title(), msg),
                        }
                    }
                    Event::Key(k, _) => self.feed(match k {
                        Key::Enter if self.crlf => b"\r\n",
                        Key::Enter => b"\r",
                        Key::Backspace => b"\x08",
                        Key::Tab => b"\t",
                        Key::Left if self.vt => b"\x1b[D",
                        Key::Right if self.vt => b"\x1b[C",
                        Key::Up if self.vt => b"\x1b[A",
                        Key::Down if self.vt => b"\x1b[B",
                        _ => return Action::None,
                    }),
                    _ => (),
                }
                self.top = self
                    .top
                    .min(self.current())
                    .max((self.current() + 1).saturating_sub(((h - 17) / 15).max(1) as usize));
                self.left = self
                    .left
                    .min(self.x)
                    .max((self.x + 1).saturating_sub(((w - 17) / 8).max(1) as usize));
            }
            _ => (),
        }
        Action::None
    }
    fn draw(&self, c: &mut Canvas, r: Rect, active: bool, now: u64) {
        let bars = self.bars(r);
        c.fill(r, GRAY);
        let area = Rect::new(r.x, r.y, r.w - 17, r.h - 17);
        c.fill(area, if self.selected { NAVY } else { WHITE });
        c.push_clip(area);
        let x = r.x - bars[0].position as i32 * 8;
        for (i, row) in self.rows.iter().enumerate().skip(bars[1].position) {
            let y = r.y + 15 * (i - bars[1].position) as i32;
            if y >= area.bottom() {
                break;
            }
            c.ansi(
                x,
                y,
                row,
                Font::Fixed,
                if self.selected { WHITE } else { BLACK },
            );
            if i == self.current() && active && !self.selected && now % 1000 < 500 {
                c.fill(Rect::new(x + self.x as i32 * 8, y, 1, 15), BLACK)
            }
        }
        c.pop_clip();
        for bar in bars {
            bar.draw(c, None)
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn input_sequences() {
        let mut a = Terminal::default();
        a.feed(b"ABCD\x08X\rZ\r\n\t@");
        assert_eq!(a.text(), "ZBCX\r\n        @");
        a.feed(b"\x1b[2;2H#\x1b[K");
        assert_eq!(a.text(), "ZBCX\r\n #");
        a.feed(b"\x1b[2J");
        assert_eq!(a.text(), "");
    }
    #[test]
    fn wrap_scroll_and_bounds() {
        let mut a = Terminal::default();
        a.feed(&[b'x'; WIDTH]);
        assert_eq!((a.x, a.y), (0, 1));
        a.feed(&[10; 120]);
        assert_eq!(a.rows.len(), BUFFER);
        assert_eq!(a.current(), BUFFER - 1);
        a.feed(b"\x1b[9999;9999H");
        assert_eq!((a.x, a.y), (79, 23));
    }
}
