//! RUNNING.C fnEditHeader, fnEditDocument, DialogRunningHead,
//! DoFormatRHText and MakeRunningCps. The dialog is modeless. The normal
//! document editor handles the header's own text, selection and undo stack.
//! A saved editor takes the place of Win16's cpMinCur / cpMacCur ranges.
use super::dialogs::{inches, measure};
use super::*;
use crate::notepad::dialogs::{Field, Position, button, frame, label};

const CHECK: Rect = Rect::new(238, 35, 155, 14);
const INSERT: Rect = Rect::new(26, 60, 112, 23);
const CLEAR: Rect = Rect::new(159, 60, 53, 23);
const RETURN: Rect = Rect::new(233, 60, 149, 23);

pub(super) struct Running {
    pub main: Box<Write>,
    pub footer: bool,
    pos: Position,
    pub(super) first: bool,
    active: bool,
    distance: Field,
}
impl Running {
    fn field(&self) -> Rect {
        Rect::new(if self.footer { 171 } else { 154 }, 32, 58, 20)
    }
    pub fn hit(&self, x: i32, y: i32) -> bool {
        self.pos.rect().contains(x, y)
    }
    pub fn changed(&self) -> bool {
        let doc = &self.main.state.doc;
        self.first != doc.head(self.footer).is_some_and(RunningHead::first_page)
            || self.distance.text() != inches(doc.head_distance(self.footer))
    }
    pub(super) fn offset(&self) -> Result<i32, String> {
        let doc = &self.main.state.doc;
        let n = if self.distance.text() == inches(doc.head_distance(self.footer)) {
            doc.head_distance(self.footer)
        } else {
            measure(self.distance.text(), false).ok_or("Not a valid measurement.")?
        };
        if n < 0 || n >= doc.paper_size().1 {
            return Err("Not a valid measurement.".into());
        }
        Ok(n)
    }
    pub fn draw(&self, c: &mut Canvas, client: Rect, ms: u64) {
        let r = self.pos.place(c, client);
        let (x, y) = (r.x, r.y);
        frame(
            c,
            r,
            if self.footer {
                "Page Footer"
            } else {
                "Page Header"
            },
            self.active,
        );
        label(
            c,
            x + 14,
            y + 35,
            if self.footer {
                "&Distance from Bottom:"
            } else {
                "&Distance from Top:"
            },
        );
        self.distance
            .draw(c, self.field().offset(x, y), self.active, ms);
        c.frame(Rect::new(x + CHECK.x, y + CHECK.y, 13, 13), BLACK);
        if self.first {
            c.line(x + 240, y + 37, x + 248, y + 45, BLACK);
            c.line(x + 240, y + 45, x + 248, y + 37, BLACK)
        }
        label(c, x + 256, y + 36, "&Print on First Page");
        for (rect, s) in [
            (INSERT, "&Insert Page #"),
            (CLEAR, "&Clear"),
            (RETURN, "&Return to Document"),
        ] {
            button(
                c,
                rect.offset(x, y),
                s,
                self.active && rect == RETURN,
                true,
                false,
            );
        }
    }
}

impl Write {
    pub(super) fn start_running(&mut self, footer: bool) -> Action {
        if self.running.is_some()
            && let Err(e) = self.finish_running(false)
        {
            return self.fail(e);
        }
        let source = &self.state.doc;
        let mut doc = Doc {
            fonts: source.fonts.clone(),
            width: source.width,
            height: source.height,
            top: source.top,
            left: source.left,
            custom_page: source.custom_page,
            ..Doc::default()
        };
        let mut first = false;
        if let Some(head) = source.head(footer) {
            first = head.first_page();
            doc.units = head.units[..head.units.len() - 1].to_vec();
            doc.paras = head.paras.clone();
            for p in &mut doc.paras {
                p.pap.0[16] &= !15
            }
        }
        let mut pos = Position::default();
        pos.open(Rect::new(136, 155, 409, 97));
        let mut distance = Field::default();
        distance.set_text(&inches(source.head_distance(footer)));
        let mut inner = Self::from_doc(doc, self.title.clone());
        inner.path = self.path.clone();
        inner.now = self.now;
        inner.ruler = self.ruler;
        inner.find = self.find.clone();
        inner.replacement = self.replacement.clone();
        inner.whole = self.whole;
        inner.case = self.case;
        inner.copied = self.copied.clone();
        inner.copied_fonts = self.copied_fonts.clone();
        inner.copied_paras = self.copied_paras.clone();
        let main = Box::new(std::mem::replace(self, inner));
        self.running = Some(Running {
            main,
            footer,
            pos,
            first,
            active: false,
            distance,
        });
        Action::None
    }

    pub(super) fn finish_running(&mut self, cancel: bool) -> Result<(), String> {
        let Some(run) = &self.running else {
            return Ok(());
        };
        let save = !cancel && (run.changed() || self.state.rev != self.saved);
        let distance = if save { run.offset()? } else { 0 };
        let Running {
            main,
            footer,
            first,
            ..
        } = self.running.take().unwrap();
        let mut body = *main;
        body.now = self.now;
        body.ruler = self.ruler;
        body.blink = self.now;
        body.find = std::mem::take(&mut self.find);
        body.replacement = std::mem::take(&mut self.replacement);
        body.case = self.case;
        body.whole = self.whole;
        if save {
            body.remember(Change::Editing);
            let doc = &mut body.state.doc;
            doc.fonts = std::mem::take(&mut self.state.doc.fonts);
            doc.set_head_distance(footer, distance);
            let mut units = std::mem::take(&mut self.state.doc.units);
            let mut paras = std::mem::take(&mut self.state.doc.paras);
            // Section breaks cannot occur inside a running head.
            for u in &mut units {
                if u.ch == '\x0c' {
                    u.ch = '\n'
                }
            }
            let mut end = units.last().map_or(self.state.style, |u| u.style);
            end.0[3] &= !64;
            units.push(Unit {
                ch: '\n',
                style: end,
                picture: 0,
            });
            for p in &mut paras {
                p.pap.0[16] = (p.pap.0[16] & !15) | 6 | u8::from(footer) | (u8::from(first) << 3)
            }
            let next = RunningHead { units, paras };
            if let Some(old) = doc.heads.iter_mut().find(|h| h.footer() == footer) {
                *old = next
            } else {
                doc.heads.push(next)
            }
            body.refresh();
        }
        *self = body;
        Ok(())
    }
    fn insert_page_number(&mut self) -> Action {
        let mut style = self.state.style;
        style.0[3] |= 64;
        self.replace(
            self.selection(),
            vec![Unit {
                ch: '\x01',
                style,
                picture: 0,
            }],
            Change::Editing,
        )
    }
    pub(super) fn running_event(&mut self, e: &Event) -> Option<Action> {
        let run = self.running.as_mut()?;
        if run.pos.drag(e) {
            return Some(Action::None);
        }
        let r = run.pos.rect();
        let cmd = match *e {
            Event::Down(x, y, Mouse::Left, _, _) if r.contains(x, y) => {
                let (dx, dy) = (x - r.x, y - r.y);
                run.active = run.field().contains(dx, dy);
                if INSERT.contains(dx, dy) {
                    'i'
                } else if CHECK.contains(dx, dy) {
                    'p'
                } else if RETURN.contains(dx, dy) {
                    'r'
                } else if CLEAR.contains(dx, dy) {
                    'c'
                } else if Rect::new(5, 4, 20, 21).contains(dx, dy) {
                    'r'
                } else {
                    return Some(
                        run.distance
                            .event(e, run.field().offset(r.x, r.y), 15, self.now),
                    );
                }
            }
            Event::Key(Key::Escape, _) => 'x',
            Event::Key(Key::Char(c), m) if m.alt => c.to_ascii_lowercase(),
            Event::Key(Key::Enter, _) if run.active => 'r',
            Event::Down(..) => {
                run.active = false;
                return None;
            }
            Event::Command("save" | "saveas" | "open" | "new" | "close" | "export") => {
                return self.finish_running(false).err().map(|s| self.fail(s));
            }
            Event::Command(_) => return None,
            _ if run.active => {
                return Some(
                    run.distance
                        .event(e, run.field().offset(r.x, r.y), 15, self.now),
                );
            }
            _ => return None,
        };
        Some(match cmd {
            'r' | 'x' => match self.finish_running(cmd == 'x') {
                Ok(()) => Action::None,
                Err(s) => self.fail(s),
            },
            'i' => {
                run.active = false;
                self.insert_page_number()
            }
            'p' => {
                run.first = !run.first;
                Action::None
            }
            'c' => {
                run.active = false;
                self.replace(0..self.state.doc.len(), vec![], Change::Editing)
            }
            'd' => {
                run.active = true;
                run.distance.select_all();
                Action::None
            }
            _ => return None,
        })
    }
}
