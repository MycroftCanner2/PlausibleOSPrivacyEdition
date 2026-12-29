//! PACKAGER/SERVER.C GetNative, PutNative; ICON.C Icon{ReadFrom,WriteTo}Native;
//! EMBED.C Emb{ReadFrom,WriteTo}Native. .pkg is our file extension for the
//! original native clipboard payload. No COM/OLE, cmdlinks, shell or activation.
use super::*;
use std::sync::Arc;
const LIMIT: usize = 32 * 1024 * 1024;
#[derive(Clone, PartialEq, Debug)]
struct Icon {
    label: String,
    resource: String,
    index: u16,
}
#[derive(Clone, PartialEq, Debug)]
struct Embedded {
    name: String,
    data: Arc<[u8]>,
}
#[derive(Clone, Default, PartialEq, Debug)]
struct Package {
    icon: Option<Icon>,
    content: Option<Embedded>,
}
fn write_string(dst: &mut Vec<u8>, s: &str) -> Result<(), String> {
    let bytes = ansi(s)?;
    if bytes.len() > 63 {
        return Err("Use a name of at most 63 characters.".into());
    }
    dst.extend_from_slice(&bytes);
    dst.push(0);
    Ok(())
}
impl Package {
    fn read(bytes: &[u8]) -> Result<Self, String> {
        let mut r = Reader(bytes);
        let icon = match r.word()? {
            0 => None,
            2 => Some(Icon {
                label: decode(r.string(64)?),
                resource: decode(r.string(64)?),
                index: r.word()?,
            }),
            _ => return Err("Only icon presentations are supported.".into()),
        };
        let content = match r.word()? {
            0 => None,
            3 => {
                let len = r.dword()? as usize;
                let mut field = Reader(r.take(len)?);
                let name = decode(field.string(64)?);
                if !field.0.is_empty() {
                    return Err("Invalid embedded filename.".into());
                }
                let size = r.dword()? as usize;
                Some(Embedded {
                    name,
                    data: r.take(size)?.into(),
                })
            }
            _ => return Err(
                "Only embedded files are supported. Command lines and OLE objects are disabled."
                    .into(),
            ),
        };
        if !r.0.is_empty() {
            return Err("Unexpected package data.".into());
        }
        Ok(Self { icon, content })
    }
    fn write(&self) -> Result<Vec<u8>, String> {
        let mut b = Vec::new();
        if let Some(icon) = &self.icon {
            word(&mut b, 2);
            write_string(&mut b, &icon.label)?;
            write_string(&mut b, &icon.resource)?;
            word(&mut b, icon.index);
        } else {
            word(&mut b, 0)
        }
        if let Some(file) = &self.content {
            word(&mut b, 3);
            dword(&mut b, ansi(&file.name)?.len() as u32 + 1);
            write_string(&mut b, &file.name)?;
            dword(&mut b, file.data.len() as u32);
            b.extend_from_slice(&file.data);
        } else {
            word(&mut b, 0)
        }
        Ok(b)
    }
}
// ICON.C GetCurrentIcon uses ExtractAssociatedIcon. Only resolve local
// resources in our compiled icon table, never execute or open a named path.
const ICONS: [(&str, Kind); 6] = [
    ("PACKAGER.EXE", Kind::Packager),
    ("NOTEPAD.EXE", Kind::Notepad),
    ("WRITE.EXE", Kind::Write),
    ("PBRUSH.EXE", Kind::Paint),
    ("CARDFILE.EXE", Kind::Cardfile),
    ("CALC.EXE", Kind::Calc),
];
fn icon_index(path: &str) -> usize {
    ICONS
        .iter()
        .position(|(name, _)| name.eq_ignore_ascii_case(leaf(path)))
        .unwrap_or(0)
}
fn icon_box(r: Rect) -> Rect {
    Rect::new(r.x + (r.w - 286) / 2, r.y + (r.h - 108) / 2, 286, 108)
}
#[derive(Default)]
pub struct Packager {
    pkg: Package,
    undo: Option<Package>,
    dirty: bool,
    path: Option<PathBuf>,
    appearance: bool,
    split: i32,
    drag: bool,
    prompt: Option<Prompt>,
    pick: Option<usize>,
}
impl Packager {
    fn change(&mut self) {
        self.undo = Some(self.pkg.clone());
        self.dirty = true
    }
    fn split(&self, w: i32) -> i32 {
        // PANE.C CalcWindows/Constrain with measured VGA child widths.
        if w < 456 {
            w * 2 / 5
        } else {
            self.split.clamp(194, w - 262)
        }
    }
    fn label(&self) -> String {
        if let Some(icon) = &self.pkg.icon {
            icon.label.clone()
        } else if let Some(file) = &self.pkg.content {
            leaf(&file.name).to_owned()
        } else {
            "Package".into()
        }
    }
    fn action(&mut self, id: &'static str) -> Action {
        match id {
            "icon" => {
                self.pick = Some(
                    self.pkg
                        .icon
                        .as_ref()
                        .map_or(0, |i| icon_index(&i.resource)),
                )
            }
            "label" => self.prompt = Some(Prompt::new(id, "Icon Label", self.label(), 63)),
            "import" => return Action::Import("content"),
            "export" => {
                if self.pkg.content.is_some() {
                    return Action::Export("content", "Contents.bin".into());
                }
            }
            "undo" => {
                if let Some(old) = self.undo.as_mut() {
                    std::mem::swap(old, &mut self.pkg);
                    self.dirty = true
                }
            }
            "delete" => {
                self.change();
                if self.appearance {
                    self.pkg.icon = None
                } else {
                    self.pkg.content = None
                }
            }
            _ => return command(id),
        }
        Action::None
    }
}
// Never interpret an embedded path as a host path. The export dialog starts
// with a neutral name and takes the destination from the user.
fn leaf(name: &str) -> &str {
    name.rsplit(['/', '\\', ':']).next().unwrap_or("")
}
impl App for Packager {
    fn title(&self) -> String {
        "Object Packager - Package".into()
    }
    fn dirty(&self) -> bool {
        self.dirty
    }
    fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }
    fn save_extensions(&self) -> Vec<&'static str> {
        vec!["pkg"]
    }
    fn load(&mut self, p: &Path) -> Result<(), String> {
        let pkg = Package::read(&read_file(p, LIMIT + 256)?)?;
        *self = Self {
            pkg,
            path: Some(p.into()),
            ..Default::default()
        };
        Ok(())
    }
    fn import(&mut self, _: &str, p: &Path) -> Result<(), String> {
        let name = p
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or("Invalid filename.")?
            .to_string();
        if ansi(&name)?.len() > 63 {
            return Err("The embedded filename must fit in 63 characters.".into());
        }
        let data = read_file(p, LIMIT)?;
        self.change();
        self.appearance = false;
        if self.pkg.icon.is_none() {
            self.pkg.icon = Some(Icon {
                label: name.clone(),
                resource: "PACKAGER.EXE".into(),
                index: 0,
            })
        }
        self.pkg.content = Some(Embedded {
            name,
            data: data.into(),
        });
        Ok(())
    }
    fn export(&self, _: &str, p: &Path) -> Result<(), String> {
        write_file(
            p,
            &self
                .pkg
                .content
                .as_ref()
                .ok_or("No file in this package.")?
                .data,
        )
    }
    fn save(&mut self, p: &Path) -> Result<(), String> {
        write_file(p, &self.pkg.write()?)?;
        self.path = Some(p.into());
        self.dirty = false;
        Ok(())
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
                    Item::new("&Open Package...", "open"),
                    Item::new("&Import...", "import"),
                    Item::new("&Save Contents...", "export").enabled(self.pkg.content.is_some()),
                    Item::new("Save &Package", "save"),
                    Item::new("Save Package &As...", "as"),
                    Item::sep(),
                    Item::new("E&xit", "close"),
                ],
            ),
            (
                "&Edit",
                vec![
                    Item::new("&Undo\tCtrl+Z", "undo").enabled(self.undo.is_some()),
                    Item::new("&Delete\tDel", "delete").enabled(if self.appearance {
                        self.pkg.icon.is_some()
                    } else {
                        self.pkg.content.is_some()
                    }),
                    Item::new("Insert &Icon...", "icon"),
                    Item::new("La&bel...", "label"),
                ],
            ),
            help("&About Object Packager..."),
        ]
    }
    fn event(&mut self, e: Event, w: i32, h: i32) -> Action {
        if let Some(mut n) = self.pick {
            let mut accept = false;
            let b = icon_box(Rect::new(0, 0, w, h));
            match e {
                Event::Key(Key::Escape, _) => {
                    self.pick = None;
                    return Action::None;
                }
                Event::Key(Key::Enter, _) => accept = true,
                Event::Key(Key::Left, _) => n = (n + ICONS.len() - 1) % ICONS.len(),
                Event::Key(Key::Right | Key::Tab, _) => n = (n + 1) % ICONS.len(),
                Event::Down(x, y, Mouse::Left, _, count) => {
                    if Rect::new(b.x + 11, b.y + 27, 264, 42).contains(x, y) {
                        n = ((x - b.x - 11) / 44) as usize;
                        accept = count > 1
                    }
                    if Rect::new(b.x + 73, b.y + 76, 62, 22).contains(x, y) {
                        accept = true
                    }
                    if Rect::new(b.x + 151, b.y + 76, 62, 22).contains(x, y) {
                        self.pick = None;
                        return Action::None;
                    }
                }
                _ => (),
            }
            if accept {
                self.change();
                self.appearance = true;
                self.pkg.icon = Some(Icon {
                    label: self.label(),
                    resource: ICONS[n].0.to_owned(),
                    index: 0,
                });
                self.pick = None;
            } else {
                self.pick = Some(n)
            }
            return Action::None;
        }
        if let Some(p) = &mut self.prompt {
            match p.event(e, w, h) {
                Reply::Accept => {
                    let label = self.prompt.take().unwrap().text;
                    if let Err(s) = ansi(&label) {
                        return Action::Message(self.title(), s);
                    }
                    self.change();
                    self.appearance = true;
                    self.pkg
                        .icon
                        .get_or_insert_with(|| Icon {
                            label: String::new(),
                            resource: "PACKAGER.EXE".into(),
                            index: 0,
                        })
                        .label = label;
                }
                Reply::Cancel => self.prompt = None,
                Reply::Wait => (),
            }
            return Action::None;
        }
        let split = self.split(w);
        match e {
            Event::Command(id) => return self.action(id),
            Event::Key(k, m) if m.shortcut() => return self.action(shortcut(k)),
            Event::Key(Key::Tab, _) => self.appearance = !self.appearance,
            Event::Key(Key::Delete, _) => return self.action("delete"),
            Event::Down(x, y, Mouse::Left, _, clicks) => {
                if (x - split).abs() < 3 {
                    self.drag = true
                } else {
                    self.appearance = x < split;
                    if self.appearance && ((y < 22 && x >= split - 98) || clicks > 1) {
                        return self.action(if y < 22 { "icon" } else { "label" });
                    }
                    if !self.appearance && clicks > 1 && y >= 22 {
                        return self.action(if self.pkg.content.is_some() {
                            "export"
                        } else {
                            "import"
                        });
                    }
                }
            }
            Event::Move(x, _, _) if self.drag => self.split = x,
            Event::Up(..) | Event::Blur => self.drag = false,
            _ => (),
        }
        Action::None
    }
    fn draw(&self, c: &mut Canvas, r: Rect, _: bool, _: u64) {
        // PANE.C Subtitle, CalcWindows; EMBED.C EmbDraw. Treat icon resource
        // paths as metadata only. Unknown resources get the Packager icon.
        c.fill(r, WHITE);
        let split = r.x + self.split(r.w);
        c.fill(Rect::new(split - 3, r.y, 6, r.h), BLACK);
        c.fill(Rect::new(split - 2, r.y + 23, 4, r.h - 39), WHITE);
        let font = Font::ArialBold;
        for (left, right, label, app) in [
            (r.x, split - 3, "--Appearance--", true),
            (split + 3, r.right() + 1, "--Content--", false),
        ] {
            let active = app == self.appearance;
            c.push_clip(Rect::new(left, r.y, right - left, r.h));
            if active {
                c.fill(Rect::new(left + 2, r.y + 4, font.width(label), 14), NAVY)
            }
            c.text(
                left + 2,
                r.y + 4,
                label,
                font,
                if active { WHITE } else { BLACK },
            );
            if app {
                c.button_with(
                    Rect::new(right - 95, r.y + 2, 93, 18),
                    "Insert &Icon...",
                    ButtonStyle {
                        font,
                        ..Default::default()
                    },
                )
            } else {
                c.text(right - 187, r.y + 4, "View:", font, BLACK);
                for (x, label, checked) in [
                    (right - 149, "&Description", true),
                    (right - 62, "&Picture", false),
                ] {
                    for dy in -6_i32..=6 {
                        for dx in -6_i32..=6 {
                            let d = dx * dx + dy * dy;
                            let boundary = [6, 6, 5, 5, 4, 3, 1][dy.unsigned_abs() as usize];
                            let other = [6, 6, 5, 5, 4, 3, 1][dx.unsigned_abs() as usize];
                            if dx.abs() == boundary || dy.abs() == other || (checked && d <= 10) {
                                c.pixel(x + 6 + dx, r.y + 10 + dy, BLACK)
                            }
                        }
                    }
                    if checked {
                        c.label(x + 18, r.y + 5, label, font, BLACK)
                    } else {
                        c.gray_label(x + 18, r.y + 5, label, font, BLACK)
                    }
                }
            }
            let pane = Rect::new(left, r.y + 23, right - left - 16, r.h - 39);
            c.line(left, r.y + 22, right - 1, r.y + 22, BLACK);
            c.fill(Rect::new(pane.right(), pane.bottom(), 16, 16), GRAY);
            crate::notepad::scrollbar(
                c,
                Rect::new(pane.right(), pane.y - 1, 17, pane.h + 2),
                true,
                0,
                0,
            );
            crate::notepad::scrollbar(
                c,
                Rect::new(left - 1, pane.bottom(), pane.w + 2, 17),
                false,
                0,
                0,
            );
            c.push_clip(pane);
            if app {
                if let Some(icon) = &self.pkg.icon {
                    crate::icons::draw(
                        c,
                        pane.x + pane.w / 2 - 16,
                        pane.y + pane.h / 2 - 24,
                        ICONS[icon_index(&icon.resource)].1,
                    );
                    c.center(
                        Rect::new(pane.x, pane.y + pane.h / 2 + 10, pane.w, 16),
                        &icon.label,
                        Font::Normal,
                        BLACK,
                    )
                }
            } else if let Some(file) = &self.pkg.content {
                let label = format!("Copy of {}", leaf(&file.name));
                c.center(pane, &label, Font::System, BLACK);
                if active {
                    c.focus_rect(Rect::new(
                        pane.x + (pane.w - Font::System.width(&label)) / 2,
                        pane.y + (pane.h - 16) / 2,
                        Font::System.width(&label),
                        16,
                    ))
                }
            }
            c.pop_clip();
            c.pop_clip();
        }
        if let Some(selected) = self.pick {
            let b = icon_box(r);
            c.fill(b, NAVY);
            c.frame(b, BLACK);
            c.fill(b.inset(5), WHITE);
            let bar = Rect::new(b.x + 5, b.y + 5, b.w - 10, 19);
            c.fill(bar, NAVY);
            c.center(bar, "Insert Icon", Font::System, WHITE);
            for (n, (_, kind)) in ICONS.iter().enumerate() {
                let cell = Rect::new(b.x + 11 + n as i32 * 44, b.y + 27, 44, 42);
                if selected == n {
                    c.frame(cell, NAVY);
                    c.dotted(cell.inset(2), BLACK)
                }
                crate::icons::draw(c, cell.x + 6, cell.y + 5, *kind);
            }
            c.button(Rect::new(b.x + 73, b.y + 76, 62, 22), "OK", false, true);
            c.button(
                Rect::new(b.x + 151, b.y + 76, 62, 22),
                "Cancel",
                false,
                false,
            );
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
    fn native_round_trip() {
        let b = b"\x02\0Demo\0test.ico\0\x02\0\x03\0\x06\0\0\0A.TXT\0\x03\0\0\0a\0b";
        let pkg = Package::read(b).unwrap();
        assert_eq!(pkg.write().unwrap(), b);
        for end in 0..b.len() {
            assert!(Package::read(&b[..end]).is_err())
        }
        assert!(Package::read(&[0, 0, 1, 0]).is_err());
        assert_eq!(leaf("C:\\..\\a.txt"), "a.txt")
    }
}
