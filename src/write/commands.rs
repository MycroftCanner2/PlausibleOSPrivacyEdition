//! MESSAGES/USA/WRITE.RC and MENU.C: Write's menu, Set*Menu helpers,
//! GetRgtsvChpSel and the command switch. OLE and printer-device entries
//! remain visible but have no device/embedding subsystem on this host.
use super::*;
const HELP: &str = concat!(
    "Select text, then use Character or Paragraph.\n",
    "Ctrl+R toggles the ruler. Drag its marks to change indents and tab stops.\n",
    "Ctrl+F finds text. Ctrl+H replaces it. F3 repeats.\n",
    "Ctrl+Shift+T exports a plain text copy."
);
const SEARCH_HELP: &str = concat!(
    "Use ? for any character, ^p for a paragraph mark, ^n for a line break, ",
    "^t for a tab, ^d for a page break and ^w for white space. ",
    "Type ^? for a literal question mark."
);
impl Write {
    fn all_chars(&self, f: fn(Chp) -> bool) -> bool {
        let mut sel = self.selection();
        if sel.is_empty() {
            return f(self.state.style);
        }
        while sel.len() > 1 && self.state.doc.units[sel.end - 1].ch == ' ' {
            sel.end -= 1
        }
        self.state.doc.units[sel].iter().all(|u| f(u.style))
    }
    fn all_paras(&self, f: impl Fn(&Pap) -> bool) -> bool {
        let doc = &self.state.doc;
        doc.paras[doc.para_selection(&self.selection())]
            .iter()
            .all(|p| f(&p.pap))
    }
    pub(super) fn menu_items(&self) -> Vec<Menu> {
        let i = Item::new;
        let sep = Item::sep;
        let selected = !self.selection().is_empty();
        let text = self.state.doc.len() != 0;
        let picture = self.selected_picture().is_some();
        let undo = match self.undo.back().map(|(_, c)| *c) {
            None => "&Undo\tCtrl+Z",
            Some(Change::Typing) => "&Undo Typing\tCtrl+Z",
            Some(Change::Editing) => "&Undo Editing\tCtrl+Z",
            Some(Change::Formatting) => "&Undo Formatting\tCtrl+Z",
        };
        vec![
            (
                "&File",
                vec![
                    i("&New", "new"),
                    i("&Open...", "open"),
                    i("&Save", "save"),
                    i("Save &As...", "saveas"),
                    sep(),
                    i("&Print...", "print").enabled(false),
                    i("P&rint Setup...", "printsetup"),
                    i("R&epaginate...", "repaginate"),
                    sep(),
                    i("E&xit", "close"),
                ],
            ),
            (
                "&Edit",
                vec![
                    i(undo, "undo").enabled(!self.undo.is_empty()),
                    sep(),
                    i("Cu&t\tCtrl+X", "cut").enabled(selected),
                    i("&Copy\tCtrl+C", "copy").enabled(selected),
                    i("&Paste\tCtrl+V", "paste"),
                    i("Paste Sp&ecial...", "special").enabled(false),
                    i("Paste &Link", "link").enabled(false),
                    sep(),
                    i("Lin&ks...", "links").enabled(false),
                    i("&Object", "object").enabled(false),
                    i("&Insert Object...", "insert").enabled(false),
                    sep(),
                    i("&Move Picture", "move").enabled(picture),
                    i("&Size Picture", "size").enabled(picture),
                ],
            ),
            (
                "Fi&nd",
                vec![
                    i("&Find...", "find").enabled(text),
                    i("Repeat &Last Find\tF3", "repeat").enabled(text && !self.find.is_empty()),
                    i("R&eplace...", "replace").enabled(text),
                    sep(),
                    i("&Go To Page...\tF4", "goto").enabled(text),
                ],
            ),
            (
                "&Character",
                vec![
                    i("Re&gular\tF5", "regular"),
                    sep(),
                    i("&Bold\tCtrl+B", "bold").checked(self.all_chars(Chp::bold)),
                    i("&Italic\tCtrl+I", "italic").checked(self.all_chars(Chp::italic)),
                    i("&Underline\tCtrl+U", "underline").checked(self.all_chars(Chp::underline)),
                    i("Su&perscript", "super").checked(self.all_chars(|s| s.script() > 0)),
                    i("Subs&cript", "sub").checked(self.all_chars(|s| s.script() < 0)),
                    sep(),
                    i("&Reduce Font", "smaller").enabled(!self.all_chars(|s| s.hps() <= 8)),
                    i("&Enlarge Font", "larger").enabled(!self.all_chars(|s| s.hps() >= 254)),
                    sep(),
                    i("&Fonts...", "fonts"),
                ],
            ),
            (
                "&Paragraph",
                vec![
                    i("&Normal", "normal"),
                    sep(),
                    i("&Left", "left").checked(self.all_paras(|p| p.align() == 0)),
                    i("&Centered", "center").checked(self.all_paras(|p| p.align() == 1)),
                    i("&Right", "right").checked(self.all_paras(|p| p.align() == 2)),
                    i("&Justified", "justify").checked(self.all_paras(|p| p.align() == 3)),
                    sep(),
                    i("&Single Space", "single").checked(self.all_paras(|p| p.spacing() == 240)),
                    i("&1 1/2 Space", "half").checked(self.all_paras(|p| p.spacing() == 360)),
                    i("&Double Space", "double").checked(self.all_paras(|p| p.spacing() == 480)),
                    sep(),
                    i("&Indents...", "indents"),
                ],
            ),
            (
                "&Document",
                vec![
                    i("&Header...", "header")
                        .checked(self.running.as_ref().is_some_and(|r| !r.footer)),
                    i("&Footer...", "footer")
                        .checked(self.running.as_ref().is_some_and(|r| r.footer)),
                    sep(),
                    i(
                        if self.ruler {
                            "&Ruler Off"
                        } else {
                            "&Ruler On"
                        },
                        "ruler",
                    ),
                    i("&Tabs...", "tabs"),
                    sep(),
                    i("&Page Layout...", "page").enabled(self.running.is_none()),
                ],
            ),
            (
                "&Help",
                vec![
                    i("&Contents", "help"),
                    i("&Search for Help on...", "searchhelp"),
                    i("&How to Use Help", "help"),
                    sep(),
                    i("&About Write...", "about"),
                ],
            ),
        ]
    }
    pub(super) fn command(&mut self, cmd: &str) -> Action {
        self.typing = false;
        self.drag = None;
        match cmd {
            "new" => return Action::New,
            "open" => return Action::Open,
            "save" => return Action::Save,
            "saveas" => return Action::SaveAs,
            "export" => {
                let mut name = PathBuf::from(self.filename());
                name.set_extension("txt");
                return Action::Export("write_text", name.to_string_lossy().into_owned());
            }
            "close" => return Action::Close,
            "printsetup" => return self.fail("No printer is installed."),
            "repaginate" => {
                self.remember(Change::Formatting);
                self.state.doc.pages.clear();
                self.refresh();
                let mut previous = 0;
                for line in &self.layout.lines {
                    if line.page != previous {
                        let Ok(n) = u16::try_from(line.page) else {
                            self.undo(false);
                            return self.fail("Too many pages.");
                        };
                        self.state.doc.pages.push((n, line.start));
                        previous = line.page;
                    }
                }
                let n = self.state.doc.pages.len();
                return Action::Message(
                    "Repaginate".into(),
                    if n == 1 {
                        "One page.".into()
                    } else {
                        format!("{n} pages.")
                    },
                );
            }
            "all" => self.select(0, self.state.doc.len()),
            "undo" | "redo" => self.undo(cmd == "redo"),
            "cut" | "copy" => {
                let selection = self.selection();
                if selection.is_empty() {
                    return Action::None;
                }
                let text = self.state.doc.text(selection.clone());
                self.copied = self.state.doc.units[selection.clone()].to_vec();
                self.copied_fonts = self.state.doc.fonts.clone();
                self.copied_paras = self
                    .state
                    .doc
                    .paras
                    .iter()
                    .filter_map(|p| {
                        if !selection.contains(&p.start)
                            || self.state.doc.para_range(p.start).end > selection.end
                        {
                            return None;
                        }
                        Some(Para {
                            start: p.start - selection.start,
                            pap: p.pap,
                        })
                    })
                    .collect();
                if cmd == "cut" {
                    let a = self.replace(selection, vec![], Change::Editing);
                    if !matches!(a, Action::None) {
                        return a;
                    }
                }
                return Action::Copy(text);
            }
            "paste" => return Action::Paste,
            "move" | "size" => self.start_picture(cmd == "size"),
            "repeat" if !self.find.is_empty() => return self.find_next(true),
            "repeat" | "find" | "replace" | "goto" | "indents" | "tabs" | "page" | "fonts" => {
                self.dialog = Some(Dialog::new(
                    self,
                    if cmd == "repeat" { "find" } else { cmd },
                ))
            }
            "regular" => self.apply_char(CharLook::Regular),
            "bold" => self.apply_char(CharLook::Bold(!self.all_chars(Chp::bold))),
            "italic" => self.apply_char(CharLook::Italic(!self.all_chars(Chp::italic))),
            "underline" => self.apply_char(CharLook::Underline(!self.all_chars(Chp::underline))),
            "super" => self.apply_char(CharLook::Script(if self.all_chars(|s| s.script() > 0) {
                0
            } else {
                4
            })),
            "sub" => self.apply_char(CharLook::Script(if self.all_chars(|s| s.script() < 0) {
                0
            } else {
                -4
            })),
            "smaller" | "larger" => self.apply_char(CharLook::Grow(cmd == "larger")),
            "normal" => self.apply_para(ParaLook::Normal),
            "left" => self.apply_para(ParaLook::Align(0)),
            "center" => self.apply_para(ParaLook::Align(1)),
            "right" => self.apply_para(ParaLook::Align(2)),
            "justify" => self.apply_para(ParaLook::Align(3)),
            "single" => self.apply_para(ParaLook::Spacing(240)),
            "half" => self.apply_para(ParaLook::Spacing(360)),
            "double" => self.apply_para(ParaLook::Spacing(480)),
            "header" | "footer" => return self.start_running(cmd == "footer"),
            "ruler" => {
                self.ruler = !self.ruler;
                self.see = true
            }
            "about" => return Action::Message("About Write".into(), "Write\nPlausibleOS".into()),
            "help" => return Action::Message("Write Help".into(), HELP.into()),
            "searchhelp" => return Action::Message("Finding Text".into(), SEARCH_HELP.into()),
            _ => {}
        }
        Action::None
    }
}
