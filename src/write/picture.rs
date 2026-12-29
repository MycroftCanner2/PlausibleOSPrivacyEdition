//! PICTDRAG.C Move Picture / Size Picture, InvertPMSFrame,
//! RoundPictMult and ModifyPicInfoDxa. USER dispatch replaces the
//! private GetMessage loop. Until commit only the XOR outline changes.
use super::*;

pub(super) struct Transform {
    pub sizing: bool,
    cp: usize,
    rect: Rect,
    grab: Option<(i32, i32, Rect)>,
}
impl Transform {
    pub fn draw(&self, c: &mut Canvas, origin: Rect, clip: Rect) {
        let r = self.rect.offset(origin.x, origin.y);
        c.push_clip(clip);
        for edge in [
            Rect::new(r.x, r.y, r.w - 1, 1),
            Rect::new(r.right() - 1, r.y, 1, r.h - 1),
            Rect::new(r.x + 1, r.bottom() - 1, r.w - 1, 1),
            Rect::new(r.x, r.y + 1, 1, r.h - 1),
        ] {
            c.invert(edge)
        }
        c.pop_clip()
    }
    fn update(&mut self, start: Rect, dx: i32, dy: i32, min_x: i32, right: i32) {
        if self.sizing {
            self.rect.w = start
                .w
                .saturating_add(dx)
                .clamp(2, (right - start.x).clamp(2, 2184));
            self.rect.h = start.h.saturating_add(dy).clamp(2, 2184);
        } else {
            self.rect.x = start
                .x
                .saturating_add(dx)
                .clamp(min_x, (right - start.w).max(min_x))
        }
    }
}

fn zoom(size: i32, base: i32) -> i32 {
    let scale = ((size * 1000 + base / 2) / base).clamp(1, 32767);
    let step = if scale < 950 { 500 } else { 1000 };
    let multiple = (scale + step / 2) / step * step;
    if multiple > 0 && multiple < 32768 && (multiple - scale).abs() < 50 {
        multiple
    } else {
        scale
    }
}
impl Picture {
    fn resize(&mut self, w: i32, h: i32) {
        if self.bits >= 40 && self.raw[10..14] == [0; 4] {
            let (mx, my) = (zoom(w, self.width), zoom(h, self.height));
            self.raw[36..38].copy_from_slice(&(mx as u16).to_le_bytes());
            self.raw[38..40].copy_from_slice(&(my as u16).to_le_bytes());
            self.dx = ((self.width * mx + 500) / 1000).clamp(1, 32767);
            self.dy = ((self.height * my + 500) / 1000).clamp(1, 32767)
        } else {
            // Legacy 30-byte PICINFO has no multiplier fields.
            self.raw[10..12].copy_from_slice(&((w * 15) as i16).to_le_bytes());
            self.raw[12..14].copy_from_slice(&((h * 15) as i16).to_le_bytes());
            self.dx = w;
            self.dy = h
        }
    }
}
impl Write {
    pub(super) fn selected_picture(&self) -> Option<&Picture> {
        let sel = self.selection();
        if sel.len() != 1 {
            return None;
        }
        self.state.doc.picture(self.state.doc.units[sel.start])
    }
    pub(super) fn start_picture(&mut self, sizing: bool) {
        let Some(pic) = self.selected_picture() else {
            return;
        };
        let cp = self.selection().start;
        let line = self.layout.line(cp);
        let rect = Rect::new(
            SEL + line.screen_x(cp) - self.x,
            self.pad() + line.top - self.y,
            pic.dx,
            pic.dy,
        );
        self.transform = Some(Transform {
            sizing,
            cp,
            rect,
            grab: None,
        });
    }
    pub(super) fn picture_event(&mut self, e: &Event) -> Option<Action> {
        let mut t = self.transform.take()?;
        let left = SEL - self.x;
        let right = left + px(self.state.doc.width);
        let commit = match *e {
            Event::Key(Key::Escape, _) | Event::Blur | Event::Down(_, _, Mouse::Right, _, _) => {
                return Some(Action::None);
            }
            Event::Command(_) => return None,
            Event::Key(Key::Enter, _) => true,
            Event::Key(k @ (Key::Up | Key::Down | Key::Left | Key::Right), m) => {
                let n = if m.shift { 1 } else { 8 };
                let (dx, dy) = match k {
                    Key::Left => (-n, 0),
                    Key::Right => (n, 0),
                    Key::Up => (0, -n),
                    _ => (0, n),
                };
                t.update(t.rect, dx, dy, left, right);
                false
            }
            Event::Down(x, y, Mouse::Left, _, _) => {
                t.grab = Some((x, y, t.rect));
                false
            }
            Event::Move(x, y, _) | Event::Up(x, y, Mouse::Left, _) => {
                if let Some((ox, oy, start)) = t.grab {
                    t.update(
                        start,
                        x.saturating_sub(ox),
                        y.saturating_sub(oy),
                        left,
                        right,
                    );
                    matches!(e, Event::Up(..))
                } else {
                    false
                }
            }
            _ => false,
        };
        if !commit {
            self.transform = Some(t);
            return Some(Action::None);
        }
        let cp = t.cp;
        let doc = &self.state.doc;
        let old = doc.units[cp].picture;
        let shared = doc
            .units
            .iter()
            .filter(|u| u.picture == old)
            .take(2)
            .count()
            > 1;
        if shared && doc.pictures.len() >= u16::MAX as usize {
            return Some(self.fail("Too many pictures."));
        }
        self.remember(Change::Formatting);
        let doc = &mut self.state.doc;
        if shared {
            let mut pics = doc.pictures.to_vec();
            pics.push(pics[usize::from(old) - 1].clone());
            doc.units[cp].picture = pics.len() as u16;
            doc.pictures = pics.into()
        }
        let pi = doc.para_index(cp);
        let pic = &mut std::sync::Arc::make_mut(&mut doc.pictures)
            [usize::from(doc.units[cp].picture) - 1];
        if t.sizing {
            pic.resize(t.rect.w, t.rect.h)
        } else {
            pic.offset = ((t.rect.x - left) * 15).clamp(0, 32767);
            pic.raw[8..10].copy_from_slice(&(pic.offset as i16).to_le_bytes());
            doc.paras[pi].pap.apply(ParaLook::Align(0))
        }
        self.refresh();
        Some(Action::None)
    }
}
