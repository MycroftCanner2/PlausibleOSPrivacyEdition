//! INS/selection/scrolling routines translated from INSERT.C AlphaMode,
//! ADDPRM.C AddOneSprm, MENU.C CpLimNoSpaces, SELECT.C, CURSKEYS.C,
//! MOUSE.C DoContentHit and UNDO.C CmdUndo. Rust snapshots replace the
//! scratch-document swap. Consecutive typed characters remain one edit.
use super::*;
use crate::notepad::scroll::Bar;

impl Write {
    pub(super) fn units(s: &str, style: Chp) -> Vec<Unit> {
        s.replace("\r\n", "\n")
            .replace('\r', "\n")
            .chars()
            .filter(|&ch| ch != '\0')
            .map(|ch| Unit {
                ch,
                style,
                picture: 0,
            })
            .collect()
    }
    pub(super) fn plain_text(&self) -> Vec<u8> {
        self.state
            .doc
            .text(0..self.state.doc.len())
            .replace('\n', "\r\n")
            .into_bytes()
    }
    pub(super) fn remember(&mut self, change: Change) {
        if !self.typing || change != Change::Typing {
            self.undo.push_back((self.state.clone(), change));
            let mut bytes = 0;
            for (i, (s, _)) in self.undo.iter().rev().enumerate() {
                bytes += s.doc.approx_size();
                if i >= 32 || i > 0 && bytes > 32 * 1024 * 1024 {
                    self.undo.drain(..self.undo.len() - i);
                    break;
                }
            }
        }
        self.redo.clear();
        self.typing = change == Change::Typing;
        self.seq += 1;
        self.state.rev = self.seq;
    }
    pub(super) fn undo(&mut self, redo: bool) {
        let next = if redo {
            self.redo.pop()
        } else {
            self.undo.pop_back()
        };
        if let Some((mut other, change)) = next {
            std::mem::swap(&mut other, &mut self.state);
            if redo {
                self.undo.push_back((other, change))
            } else {
                self.redo.push((other, change))
            }
            self.typing = false;
            self.refresh();
        }
    }
    pub(super) fn refresh(&mut self) {
        self.layout = Layout::new(&self.state.doc);
        self.goal = None;
        self.see = true;
        self.blink = self.now;
    }
    pub(super) fn select(&mut self, anchor: usize, cp: usize) {
        self.state.end_of_line = false;
        self.state.anchor = anchor.min(self.state.doc.len());
        self.state.cp = cp.min(self.state.doc.len());
        let range = self.selection();
        self.state.style = if range.is_empty() {
            self.state.doc.insertion_style(range.start)
        } else {
            self.state.doc.style(range.start)
        };
        self.typing = false;
        self.see = true;
        self.goal = None;
        self.blink = self.now;
    }
    pub(super) fn insert(&mut self, text: &str, typed: bool) -> Action {
        if text.is_empty() {
            return Action::None;
        }
        if text.len() > MAX_CHARS * 4 {
            return self.fail("The selection is too large for Write.");
        }
        let rich =
            !typed && !self.copied.is_empty() && self.copied.iter().map(|u| u.ch).eq(text.chars());
        let start = self.selection().start;
        let added = if rich {
            // A clipboard run can outlive Undo of the command that inserted
            // its face into the document's font table. Remap its FTC first.
            let mut added = self.copied.clone();
            if self.copied_fonts != self.state.doc.fonts {
                let mut faces = self.state.doc.fonts.clone();
                let mut map = vec![None; self.copied_fonts.len()];
                for unit in &mut added {
                    let i = unit.style.font();
                    let Some(face) = self.copied_fonts.get(i) else {
                        return self.fail("Cannot paste this font.");
                    };
                    let next = *map[i].get_or_insert_with(|| {
                        faces.iter().position(|f| f == face).unwrap_or_else(|| {
                            faces.push(face.clone());
                            faces.len() - 1
                        })
                    });
                    if next >= 512 {
                        return self.fail("The font table is full.");
                    }
                    unit.style.set_font(next)
                }
                self.state.doc.fonts = faces;
            }
            added
        } else {
            if text.contains('\u{fffc}') {
                return self.fail("The clipboard contains an unsupported embedded object.");
            }
            let mut style = self.state.style;
            style.0[3] &= !64;
            Self::units(text, style)
        };
        if added.is_empty() {
            return Action::None;
        }
        let a = self.replace(
            self.selection(),
            added,
            if typed {
                Change::Typing
            } else {
                Change::Editing
            },
        );
        if rich && matches!(a, Action::None) && !self.copied_paras.is_empty() {
            for p in &self.copied_paras {
                let cp = start + p.start;
                let i = self.state.doc.para_index(cp);
                if self.state.doc.paras[i].start == cp {
                    self.state.doc.paras[i].pap = p.pap
                }
            }
            self.state.doc.update_graphics();
            self.refresh();
        }
        a
    }
    pub(super) fn replace(
        &mut self,
        range: Range<usize>,
        added: Vec<Unit>,
        change: Change,
    ) -> Action {
        let len = added.len();
        if len == 0 && range.is_empty() {
            return Action::None;
        }
        let pos = range.start + len;
        if let Err(e) = self.state.doc.can_replace(range.clone(), &added) {
            return self.fail(e);
        }
        self.remember(change);
        if let Err(e) = self.state.doc.replace(range, added) {
            return self.fail(e);
        }
        self.state.anchor = pos;
        self.state.cp = pos;
        self.state.end_of_line = false;
        self.state.style = self.state.doc.insertion_style(pos);
        self.refresh();
        Action::None
    }
    pub(super) fn apply_char(&mut self, look: CharLook) {
        let mut range = self.selection();
        if range.is_empty() {
            self.typing = false;
            self.state.style.apply(look);
            return;
        }
        while range.end > range.start && self.state.doc.units[range.end - 1].ch == ' ' {
            range.end -= 1
        }
        if range.is_empty() {
            return;
        }
        self.remember(Change::Formatting);
        for u in &mut self.state.doc.units[range.clone()] {
            if u.picture == 0 {
                u.style.apply(look)
            }
        }
        self.state.style = self.state.doc.style(range.start);
        self.refresh();
    }
    pub(super) fn apply_para(&mut self, look: ParaLook) {
        let range = self.state.doc.para_selection(&self.selection());
        let range = if matches!(look, ParaLook::Tab(..) | ParaLook::ClearTabs) {
            0..self.state.doc.paras.len()
        } else {
            range
        };
        self.remember(Change::Formatting);
        for p in &mut self.state.doc.paras[range] {
            p.pap.apply(look)
        }
        self.refresh();
    }

    fn word_left(&self, mut cp: usize) -> usize {
        while cp > 0 && self.state.doc.units[cp - 1].ch == ' ' {
            cp -= 1
        }
        if cp == 0 {
            0
        } else {
            self.state.doc.word(cp - 1).start
        }
    }
    pub(super) fn key(&mut self, key: Key, m: Mods, r: Rect) -> Action {
        let ctrl = m.shortcut();
        let cp = self.state.cp;
        let range = self.selection();
        let doc = &self.state.doc;
        let line = &self.layout.lines[self.caret_index()];
        let mut ins_end = false;
        let count = doc.len();
        let mut goal = None;
        let next = match key {
            Key::Char(c) if ctrl => {
                let cmd = match c.to_ascii_lowercase() {
                    'a' => "all",
                    'c' => "copy",
                    'x' => "cut",
                    'v' => "paste",
                    'z' if m.shift => "redo",
                    'y' => "redo",
                    'z' => "undo",
                    'b' => "bold",
                    'u' => "underline",
                    'i' => "italic",
                    'n' => "new",
                    's' if m.shift => "saveas",
                    's' => "save",
                    'o' => "open",
                    'f' => "find",
                    'h' => "replace",
                    'r' => "ruler",
                    't' if m.shift => "export",
                    'l' => "left",
                    'e' => "center",
                    'j' => "justify",
                    '+' | '=' => "larger",
                    '-' => "smaller",
                    'p' => "printsetup",
                    _ => return Action::None,
                };
                return self.command(cmd);
            }
            Key::F(i @ 1..=8) => {
                return self.command(
                    [
                        "help",
                        "copy",
                        "repeat",
                        "goto",
                        "regular",
                        "bold",
                        "italic",
                        "underline",
                    ][i as usize - 1],
                );
            }
            Key::Insert if ctrl => return self.command("copy"),
            Key::Insert if m.shift => return Action::Paste,
            Key::Delete if m.shift && !range.is_empty() => return self.command("cut"),
            Key::Backspace | Key::Delete => {
                let target = if !range.is_empty() {
                    range
                } else if key == Key::Delete {
                    cp..if ctrl {
                        doc.word(cp).end
                    } else {
                        (cp + 1).min(count)
                    }
                } else {
                    (if ctrl {
                        self.word_left(cp)
                    } else {
                        cp.saturating_sub(1)
                    })..cp
                };
                return self.replace(target, Vec::new(), Change::Editing);
            }
            Key::Tab => return self.insert("\t", true),
            Key::Enter => {
                return self.insert(
                    if ctrl {
                        "\x0c"
                    } else if m.shift {
                        "\x0b"
                    } else {
                        "\n"
                    },
                    true,
                );
            }
            Key::Home => {
                if ctrl {
                    0
                } else {
                    line.start
                }
            }
            Key::End => {
                if ctrl {
                    count
                } else {
                    ins_end = true;
                    line.limit(doc)
                }
            }
            Key::Left if !range.is_empty() && !m.shift => range.start,
            Key::Right if !range.is_empty() && !m.shift => range.end,
            Key::Left => {
                if m.cmd {
                    line.start
                } else if ctrl || m.alt {
                    self.word_left(cp)
                } else {
                    cp.saturating_sub(1)
                }
            }
            Key::Right => {
                if m.cmd {
                    ins_end = true;
                    line.limit(doc)
                } else if ctrl || m.alt {
                    doc.word(cp).end
                } else {
                    cp + 1
                }
            }
            Key::Up if ctrl => {
                if m.cmd {
                    0
                } else {
                    doc.para_range(cp.saturating_sub(1)).start
                }
            }
            Key::Down if ctrl => {
                if m.cmd {
                    count
                } else {
                    doc.para_range(cp).end
                }
            }
            Key::Up | Key::Down | Key::PageUp | Key::PageDown => {
                let at = match key {
                    Key::Up => line.top - 1,
                    Key::Down => line.top + line.h,
                    Key::PageUp => line.top - self.view(r).h,
                    _ => line.top + self.view(r).h,
                };
                let x = self.goal.unwrap_or_else(|| line.screen_x(cp));
                goal = Some(x);
                let next = self.layout.at(at);
                let pos = next.hit(x).min(next.limit(doc));
                ins_end = pos == next.end;
                pos
            }
            _ => return Action::None,
        };
        self.select(if m.shift { self.state.anchor } else { next }, next);
        self.goal = goal;
        self.state.end_of_line = ins_end;
        Action::None
    }
    pub(super) fn update_view(&mut self, r: Rect) {
        let view = self.view(r);
        if self.see {
            let line = &self.layout.lines[self.caret_index()];
            let x = line.screen_x(self.state.cp);
            self.y = self.y.max(line.top + line.h - view.h).min(line.top);
            self.x = self.x.max(x + 4 - view.w).min(x);
            self.see = false;
        }
        let [v, h] = self.bars(r);
        self.x = self.x.clamp(0, h.max as i32);
        self.y = self.y.clamp(0, v.max as i32);
    }
    fn hit(&self, x: i32, y: i32) -> usize {
        let line = self.layout.at(y + self.y - self.pad());
        let cp = line.hit(x - SEL + self.x);
        cp.min(line.limit(&self.state.doc))
    }
    fn press(&mut self, bar: Bar, part: Part, r: Rect) {
        let step = if bar.vertical { 16 } else { 12 };
        let page = if bar.vertical {
            self.view(r).h
        } else {
            self.view(r).w
        };
        let offset = match part {
            Part::Previous => -step,
            Part::Next => step,
            Part::PageBack => -page,
            Part::PageForward => page,
            Part::Thumb(_) => 0,
        };
        if bar.vertical {
            self.y += offset
        } else {
            self.x += offset
        }
    }
    pub(super) fn down(&mut self, x: i32, y: i32, m: Mods, n: u8, r: Rect) -> Action {
        self.typing = false;
        self.repeat_at = self.now.saturating_add(350);
        for bar in self.bars(r) {
            if bar.rect.contains(x, y) {
                let part = bar.hit(bar.along(x, y));
                self.drag = Some(Drag::Scroll(bar.vertical, part));
                self.press(bar, part, r);
                return Action::None;
            }
        }
        if self.ruler && y < RULER {
            self.ruler_down(x, y);
            return Action::None;
        }
        if y >= r.h - SB {
            if x < 120 {
                return self.command("goto");
            }
            return Action::None;
        }
        let cp = self.hit(x, y);
        let range = if self.state.doc.units.get(cp).is_some_and(|u| u.picture != 0) {
            cp..cp + 1
        } else if n >= 3 || x < SEL && n == 2 {
            self.state.doc.para_range(cp)
        } else if x < SEL {
            let line = self.layout.line(cp);
            line.start..line.end
        } else if n == 2 {
            self.state.doc.word(cp)
        } else {
            cp..cp
        };
        self.select(
            if m.shift {
                self.state.anchor
            } else {
                range.start
            },
            range.end,
        );
        self.state.end_of_line = self.layout.at(y + self.y - self.pad()).end == self.state.cp;
        self.drag = Some(Drag::Select);
        Action::None
    }
    pub(super) fn repeat_mouse(&mut self, r: Rect) {
        let (x, y) = self.pointer;
        match self.drag {
            Some(Drag::Scroll(v, part)) if !matches!(part, Part::Thumb(_)) => {
                let bar = self.bars(r)[usize::from(!v)];
                if bar.rect.contains(x, y) && bar.hit(bar.along(x, y)) == part {
                    self.press(bar, part, r)
                }
            }
            Some(Drag::Select) if !self.view(r).contains(x, y) => self.drag_to(x, y, r),
            _ => {}
        }
    }
    pub(super) fn drag_to(&mut self, x: i32, y: i32, r: Rect) {
        match self.drag {
            Some(Drag::Select) => {
                let cp = self.hit(x, y);
                self.select(self.state.anchor, cp)
            }
            Some(Drag::Scroll(v, Part::Thumb(grab))) => {
                let b = self.bars(r)[usize::from(!v)];
                let pos = b.drag(b.along(x, y), grab) as i32;
                if v { self.y = pos } else { self.x = pos }
            }
            Some(Drag::Ruler(mark, _)) => self.drag = Some(Drag::Ruler(mark, self.quantize(x))),
            _ => {}
        }
    }
}
