//! Native Rust port of the Calculator accessory from WIN31/APPS/CALC.
//! SCIMAIN.C and CALC.DLG define the frame and controls (see layout).
//! CalcWndProc (SCIPROC.C) and MenuFunctions (SCIMENU.C) dispatch to
//! ProcessCommands (engine). The macOS bridge supplies system clipboard
//! text, accelerators, and window management instead of a hidden Win16 EDIT.
mod engine;
mod layout;
mod stats;

use crate::{api::*, gdi::*};
use engine::{Button, Button::*, Engine, Op::*};
use stats::StatsBox;

#[derive(Default)]
pub struct Calc {
    engine: Engine,
    pressed: Option<Button>,
    stats: StatsBox,
}

impl Calc {
    /// Includes the trailing decimal point shown on the original display.
    pub fn display(&self) -> String {
        self.engine.display()
    }

    fn press(&mut self, key: Button) {
        if key == Statistics {
            self.engine.stats_open = true;
            self.stats.show(self.engine.stats.len());
            return;
        }
        self.engine.press(key);
        if key == Data {
            self.stats.select_last(self.engine.stats.len());
        }
    }
    fn command(&mut self, cmd: &str) -> Action {
        match cmd {
            "copy" => Action::Copy(self.engine.copy_text()),
            "paste" => Action::Paste,
            "standard" | "scientific" => {
                let scientific = cmd == "scientific";
                if scientific == self.engine.scientific {
                    return Action::None;
                }
                self.engine.set_view(scientific);
                self.pressed = None;
                self.stats = StatsBox::default();
                self.engine.stats.clear();
                if scientific {
                    Action::ResizeClient(480, 297)
                } else {
                    Action::ResizeClient(259, 229)
                }
            }
            "about" => Action::About,
            "contents" => help(concat!(
                "Type a calculation and press Enter. Escape clears all. ",
                "Delete clears the entry. Backspace removes a digit. ",
                "F9 changes the sign."
            )),
            "topics" => help(concat!(
                "Ctrl+M stores, Ctrl+R recalls, Ctrl+P adds and Ctrl+L clears. ",
                "In Scientific view use F2 to F4 for units and F5 to F8 for number base."
            )),
            "using_help" => help(concat!(
                "Choose Contents for keyboard controls or Search for Help On ",
                "for memory and scientific operations."
            )),
            _ => Action::None,
        }
    }
    fn keyboard(&mut self, key: Key, m: Mods) -> Action {
        let sci = self.engine.scientific;
        let button = match key {
            Key::Char('c') | Key::Insert if m.shortcut() => return self.command("copy"),
            Key::Char('v') if m.shortcut() => return self.command("paste"),
            Key::Insert if m.shift => return self.command("paste"),
            Key::F(1) => return self.command("contents"),
            Key::Char(ch) if m.shortcut() => shortcut(ch, sci),
            Key::F(n) => function_key(n, sci),
            Key::Enter => Some(Equals),
            Key::Backspace | Key::Left => Some(Back),
            Key::Escape => Some(Clear),
            Key::Delete => Some(ClearEntry),
            Key::Insert if sci => Some(Data),
            _ => None,
        };
        if let Some(k) = button {
            self.press(k)
        }
        Action::None
    }

    /// SCIMENU.C paste: a string of key codes, optionally using ":" as
    /// Ctrl, can be replayed just like keyboard input. Convert standalone
    /// numbers directly to preserve signed exponents and full precision.
    /// This fixes a Win16 Standard-mode bug: its accelerator filter drops
    /// the hidden EXP key, making a paste of 2e-3 evaluate as -23.
    /// Reject malformed input as a whole instead of replaying a prefix.
    fn clipboard(&mut self, text: &str) -> Action {
        let Err(err) = self.engine.paste(text) else {
            return Action::None;
        };
        let failure = || Action::Message("Calculator".into(), err.into());
        if text.len() > 1024 || !text.chars().any(|c| c.is_ascii_digit() || c == ':') {
            return failure();
        }
        let sci = self.engine.scientific;
        let mut replay = self.engine.clone();
        let mut last = None;
        for c in text.chars().filter(|ch| !ch.is_whitespace()) {
            let key = match (last, c.to_ascii_lowercase()) {
                (Some(':'), 'c') => ClearMemory,
                (Some(':'), f @ '2'..='9') => {
                    let Some(key) = function_key(f as u8 - b'0', sci) else {
                        return failure();
                    };
                    key
                }
                (Some(':'), ch) => {
                    let Some(key) = shortcut(ch, sci) else {
                        return failure();
                    };
                    key
                }
                (_, ':') => {
                    last = Some(':');
                    continue;
                }
                (_, 'e' | 'x') if replay.base == 10 => Exp,
                (Some('e' | 'x'), '+') if replay.base == 10 => continue,
                (Some('e' | 'x'), '-') if replay.base == 10 => Sign,
                (None | Some('(' | '*' | '/' | '+' | '-'), '-' | '−') => Sign,
                (_, ch) => {
                    let Some(button) = accelerator(ch, sci) else {
                        return failure();
                    };
                    if let Digit(n) = button
                        && n >= replay.base
                    {
                        return failure();
                    }
                    button
                }
            };
            if key == Statistics {
                return failure();
            }
            replay.press(key);
            last = Some(c.to_ascii_lowercase());
        }
        if last == Some(':') {
            return failure();
        }
        self.engine = replay;
        Action::None
    }
}

fn help(text: &str) -> Action {
    Action::Message("Calculator Help".into(), text.into())
}

// The SA ACCELERATORS table in MESSAGES/USA/CALC.RC. Printable keys
// arrive via Text, once, including the shifted symbol or keypad digit.
fn shortcut(ch: char, sci: bool) -> Option<Button> {
    Some(match ch.to_ascii_lowercase() {
        'm' => Store,
        'p' => AddMemory,
        'l' => ClearMemory,
        'r' => Recall,
        's' if sci => Statistics,
        'a' if sci => Average,
        't' if sci => Sum,
        'd' if sci => Deviation,
        _ => return None,
    })
}
fn function_key(n: u8, sci: bool) -> Option<Button> {
    Some(match n {
        2..=4 if sci => Mode(n - 2),
        5..=8 if sci => Base([16, 10, 8, 2][n as usize - 5]),
        9 => Sign,
        _ => return None,
    })
}
fn accelerator(ch: char, sci: bool) -> Option<Button> {
    let lower = ch.to_ascii_lowercase();
    Some(match lower {
        '0'..='9' => Digit(lower as u8 - b'0'),
        '.' | ',' => Point,
        '=' => Equals,
        '+' => Binary(Add),
        '-' | '−' => Binary(Sub),
        '*' | '×' => Binary(Mul),
        '/' | '÷' => Binary(Div),
        'q' => Clear,
        'r' => Reciprocal,
        '@' if !sci => Sqrt,
        '%' if !sci => Percent,
        _ if !sci => return None,
        'a'..='f' => Digit(lower as u8 - b'a' + 10),
        '!' => Factorial,
        's' => Sin,
        'o' => Cos,
        't' => Tan,
        'y' => Binary(Power),
        '#' => Cube,
        '@' => Square,
        'm' => Dms,
        'n' => Ln,
        'l' => Log,
        'v' => Exponential,
        'x' => Exp,
        'i' => Inverse,
        'h' => Hyperbolic,
        'p' => Pi,
        '%' => Binary(Mod),
        '&' => Binary(And),
        '|' => Binary(Or),
        '^' => Binary(Xor),
        '~' => Not,
        '(' => Open,
        ')' => Close,
        ';' => Int,
        '<' => Binary(Left),
        '>' => Binary(Right),
        '\\' => Data,
        _ => return None,
    })
}

impl App for Calc {
    fn title(&self) -> String {
        "Calculator".into()
    }
    fn menus(&self) -> Vec<Menu> {
        let sci = self.engine.scientific;
        vec![
            (
                "&Edit",
                vec![
                    Item::new("&Copy\tCtrl+C", "copy"),
                    Item::new("&Paste\tCtrl+V", "paste"),
                ],
            ),
            (
                "&View",
                vec![
                    Item::new("&Scientific", "scientific").checked(sci),
                    Item::new("S&tandard", "standard").checked(!sci),
                ],
            ),
            (
                "&Help",
                vec![
                    Item::new("&Contents", "contents"),
                    Item::new("&Search for Help On...", "topics"),
                    Item::new("&How to Use Help", "using_help"),
                    Item::sep(),
                    Item::new("&About Calculator...", "about"),
                ],
            ),
        ]
    }
    fn draw(&self, c: &mut Canvas, r: Rect, _active: bool, _now: u64) {
        layout::draw(c, r, &self.engine, self.pressed);
    }
    fn inactive_title(&self) -> bool {
        self.stats.focused
    }
    fn overlay_hit(&self, x: i32, y: i32) -> bool {
        self.stats.hit(x, y, &self.engine)
    }
    fn overlay(&self, c: &mut Canvas, r: Rect, _now: u64) {
        self.stats.draw(c, r, &self.engine);
    }
    fn event(&mut self, e: Event, _w: i32, _h: i32) -> Action {
        if self.stats.event(&e, &mut self.engine) {
            return Action::None;
        }
        match e {
            Event::Down(x, y, Mouse::Left, ..) => {
                // CalcWndProc dispatches on WM_LBUTTONDOWN, avoiding any
                // second invocation on release or movement between buttons.
                self.pressed = layout::hit(self.engine.scientific, x, y);
                if let Some(key) = self.pressed {
                    self.press(key)
                }
            }
            Event::Up(..) | Event::Blur => self.pressed = None,
            Event::Command(cmd) => return self.command(cmd),
            Event::Paste(s) => return self.clipboard(&s),
            Event::Key(key, m) => return self.keyboard(key, m),
            Event::Text(text) => {
                for c in text.chars() {
                    if let Some(k) = accelerator(c, self.engine.scientific) {
                        self.press(k)
                    }
                }
            }
            _ => {}
        }
        Action::None
    }
}

#[cfg(test)]
mod tests;
