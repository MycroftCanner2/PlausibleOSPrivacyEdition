//! WIN31/CORE/SHELL/WINFILE/WFDLGS.C SelectDlgProc, WFDIRSRC.C
//! DSSetSelection / MatchFile, and WFUTIL.C GetNextFile.
//! The edit field uses the same USER-style controls as Notepad.
use super::*;
use crate::notepad::dialogs::{self, Field, Position};

const NAME: Rect = Rect::new(14, 71, 105, 20);
const BUTTONS: [Rect; 4] = [
    Rect::new(128, 34, 70, 23),
    Rect::new(128, 61, 70, 23),
    Rect::new(128, 89, 70, 23),
    Rect::new(128, 126, 70, 23),
];

/// Read a list of filenames. Spaces and commas separate names, double
/// quotes preserve delimiters and a caret escapes the following character.
fn specifications(text: &str) -> Vec<String> {
    let mut chars = text.chars().peekable();
    let mut result = vec![];
    loop {
        while matches!(chars.peek(), Some(' ' | ',')) {
            chars.next();
        }
        if chars.peek().is_none() {
            break;
        }
        let quoted = chars.next_if_eq(&'"').is_some();
        let mut spec = String::new();
        while let Some(ch) = chars.next() {
            match ch {
                '"' if quoted => break,
                ' ' | ',' if !quoted => break,
                '^' => {
                    if let Some(next) = chars.next() {
                        spec.push(next);
                    }
                }
                _ => spec.push(ch),
            }
        }
        if !spec.is_empty() {
            result.push(spec.to_uppercase());
        }
    }
    result
}

/// Match DOS filename components. '*' consumes to the next dot or the
/// end of each string, unlike Unix globs. Both arguments are uppercase.
fn match_file(name: &str, spec: &str) -> bool {
    if spec == "*" || spec == "*.*" {
        return true;
    }
    let mut name = name.chars().peekable();
    let mut pattern = spec.chars().peekable();
    while name.peek().is_some() && pattern.peek().is_some() {
        match pattern.next().unwrap() {
            '?' => {
                name.next();
            }
            '*' => {
                pattern.find(|&ch| ch == '.');
                name.find(|&ch| ch == '.');
            }
            ch if name.next() != Some(ch) => return false,
            _ => {}
        }
    }
    name.peek().is_none() && pattern.peek().is_none()
}

pub(super) struct Select {
    pos: Position,
    name: Field,
    focus: usize,
    pressed: Option<usize>,
    applied: bool,
}
impl Select {
    pub fn new() -> Self {
        // MESSAGES/USA/WINFILE.DLG SELECTDLG at 96 dpi.
        let mut pos = Position::default();
        pos.open(Rect::new(20, -4, 213, 164));
        let mut name = Field::default();
        name.set_text("*.*");
        Self {
            pos,
            name,
            focus: 0,
            pressed: None,
            applied: false,
        }
    }
    pub fn cursor(&self, x: i32, y: i32) -> Cursor {
        let r = self.pos.rect();
        if NAME.contains(x - r.x, y - r.y) {
            Cursor::Text
        } else {
            Cursor::Arrow
        }
    }
    pub fn draw(&self, c: &mut Canvas, r: Rect, now: u64) {
        let p = self.pos.place(c, r);
        dialogs::frame(c, p, "Select Files", true);
        dialogs::label(c, p.x + 14, p.y + 50, "&File(s):");
        self.name
            .draw(c, NAME.offset(p.x, p.y), self.focus == 0, now);
        let names = [
            "&Select",
            "&Deselect",
            if self.applied { "&Close" } else { "Cancel" },
            "&Help",
        ];
        for (i, button) in BUTTONS.iter().enumerate() {
            c.button_with(
                button.offset(p.x, p.y),
                names[i],
                ButtonStyle {
                    pressed: self.pressed == Some(i),
                    focused: self.focus == i + 1,
                    default: self.focus.max(1) == i + 1,
                    ..ButtonStyle::default()
                },
            );
        }
    }
    fn refocus(&mut self, focus: usize) {
        self.focus = focus;
        if focus == 0 {
            self.name.select_all();
        }
    }
}

impl Files {
    fn apply_pattern(&mut self, text: &str, select: bool, l: &Layout) {
        let specs = specifications(text);
        // DSSetSelection never visits the artificial parent entry.
        let base = self.list.parent_count();
        for (i, entry) in self.list.entries.iter().enumerate() {
            let name = entry.label.to_uppercase();
            if specs.iter().any(|spec| match_file(&name, spec)) {
                if select {
                    self.selection.insert(i + base);
                } else {
                    self.selection.remove(&(i + base));
                }
            }
        }
        self.focus = Focus::Directory;
        if let Some(&first) = self.selection.first() {
            self.caret = first;
            self.anchor = first;
        }
        self.selection_stats();
        self.reveal(l);
    }

    pub(super) fn select_dialog(&mut self, l: &Layout, e: Event) -> Action {
        let mut dlg = self.select.take().unwrap();
        if dlg.pos.drag(&e) {
            self.select = Some(dlg);
            return Action::None;
        }
        let p = dlg.pos.rect();
        let field = NAME.offset(p.x, p.y);
        let hit = |x, y| BUTTONS.iter().position(|b| b.contains(x - p.x, y - p.y));
        let mut result = Action::None;
        let button = match e {
            Event::Key(Key::Escape, _) => Some(2),
            Event::Key(Key::Char('w'), m) if m.cmd => Some(2),
            Event::Key(Key::F(4), m) if m.alt => Some(2),
            Event::Key(Key::F(1), _) => Some(3),
            Event::Key(Key::Char(ch), m) if m.alt => match ch {
                's' => Some(0),
                'd' => Some(1),
                'c' if dlg.applied => Some(2),
                'h' => Some(3),
                'f' => {
                    dlg.refocus(0);
                    None
                }
                _ => None,
            },
            Event::Key(Key::Tab, m) => {
                dlg.refocus((dlg.focus + if m.shift { 4 } else { 1 }) % 5);
                None
            }
            Event::Key(Key::Enter, _) => Some(dlg.focus.saturating_sub(1)),
            Event::Key(Key::Space, _) if dlg.focus != 0 => Some(dlg.focus - 1),
            Event::Down(x, y, Mouse::Left, _, n) => {
                if n >= 2 && Rect::new(p.x + 6, p.y + 5, 19, 18).contains(x, y) {
                    return Action::None;
                }
                if field.contains(x, y) {
                    dlg.focus = 0;
                    result = dlg.name.event(&e, field, 127, self.now);
                } else if let Some(i) = hit(x, y) {
                    dlg.focus = i + 1;
                    dlg.pressed = Some(i);
                }
                None
            }
            Event::Up(x, y, Mouse::Left, _) if dlg.pressed.is_some() => {
                dlg.pressed.take().filter(|&i| hit(x, y) == Some(i))
            }
            Event::Blur => {
                dlg.pressed = None;
                None
            }
            _ => {
                if dlg.focus == 0 {
                    result = dlg.name.event(&e, field, 127, self.now);
                }
                None
            }
        };
        match button {
            Some(i @ (0 | 1)) => {
                self.apply_pattern(dlg.name.text(), i == 0, l);
                dlg.applied = true;
            }
            Some(2) => return Action::None,
            Some(3) => {
                result = Action::Message(
                    "Select Files".into(),
                    concat!(
                        "Use * to match the rest of a name or extension.\n",
                        "Use ? to match one character.\n",
                        "Separate names with spaces or commas.\n",
                        "Put names with spaces in quotes.\n",
                        "Example    *.txt, *.bmp"
                    )
                    .into(),
                )
            }
            _ => {}
        }
        self.select = Some(dlg);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn get_next_file_handles_caret_and_quotes() {
        assert_eq!(
            specifications(r#" ,*.txt  "file name.bmp", next^,one, resume^ 2.wri"#),
            vec!["*.TXT", "FILE NAME.BMP", "NEXT,ONE", "RESUME 2.WRI"]
        );
    }
    #[test]
    fn match_file_is_a_dos_component_match() {
        for (file, pattern, expected) in [
            ("README", "*.*", true),
            ("DOC.TXT", "*.TXT", true),
            ("F1.BMP", "F?.BMP", true),
            ("F10.BMP", "F?.BMP", false),
            ("ONE.TWO.BMP", "*.BMP", false),
            ("DOC.TXT", "D*XX.TXT", true),
            ("FOO", "F*", true),
            ("É.BMP", "?.BMP", true),
        ] {
            assert_eq!(match_file(file, pattern), expected, "{file} / {pattern}");
        }
    }
}
