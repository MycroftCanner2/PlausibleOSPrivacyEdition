//! Native replacement for TRCKTOOL.C TrackTool's captured-message loop.
//! Release, cancellation, selection and text entry stay on the desktop thread.
use super::*;

#[derive(Default)]
pub(super) enum Gesture {
    #[default]
    Idle,
    Stroke {
        last: Pt,
        axis: Option<bool>,
        pen: Pen,
    },
    Shape {
        start: Pt,
        pen: Pen,
    },
    Curve {
        points: Vec<Pt>,
        pen: Pen,
        tracking: bool,
    },
    Polygon {
        points: Vec<Pt>,
        pen: Pen,
        tracking: bool,
    },
    Text {
        origin: Pt,
        text: String,
    },
    Pick(Pt),
    Stretch {
        anchor: Pt,
        edge: Pt,
    },
    Lasso(Vec<Pt>),
    Moving {
        from: Selection,
        stamp: Canvas,
        start: Pt,
        copy: bool,
    },
}

impl Paint {
    pub(super) fn begin_gesture(&mut self, pt: Pt, button: Mouse, mods: Mods, count: u8) {
        if button == Mouse::Middle || mods.alt {
            let color = raster::color_at(&self.doc.page, pt);
            if button == Mouse::Right {
                self.bg = color;
            } else {
                self.fg = color;
            }
            self.refresh_text();
            return;
        }
        match &mut self.gesture {
            Gesture::Curve {
                points, tracking, ..
            } => {
                if button == Mouse::Right {
                    self.cancel();
                    return;
                }
                // CURVEDP.C: each successive drag inserts a new control
                // immediately before the final endpoint, up to MAXCVPTS=4.
                if !*tracking {
                    points.insert(points.len() - 1, pt);
                    *tracking = true;
                    self.track(pt, mods, false);
                }
                return;
            }
            Gesture::Polygon {
                points, tracking, ..
            } => {
                if button == Mouse::Right {
                    self.cancel();
                    return;
                }
                if count >= 2 {
                    self.finish();
                    return;
                }
                if !*tracking {
                    points.push(pt);
                    *tracking = true;
                    self.track(pt, mods, false);
                }
                return;
            }
            _ => {}
        }
        self.finish();
        if matches!(self.tool, Tool::Lasso | Tool::Pick) {
            if self.pick != Pick::Normal && self.selection.is_some() {
                if button == Mouse::Right {
                    self.pick = Pick::Normal;
                } else {
                    self.gesture = Gesture::Stretch {
                        anchor: pt,
                        edge: pt,
                    };
                }
                return;
            }
            if let Some(from) = self.selection.as_ref().filter(|s| s.contains(pt)) {
                let stamp = from.capture(&self.doc.page);
                self.doc.begin();
                self.gesture = Gesture::Moving {
                    from: from.clone(),
                    stamp,
                    start: pt,
                    copy: mods.shortcut() || button == Mouse::Right,
                };
            } else {
                self.selection = None;
                self.gesture = if self.tool == Tool::Pick {
                    Gesture::Pick(pt)
                } else {
                    Gesture::Lasso(vec![pt])
                };
            }
            return;
        }
        self.selection = None;
        let pen = self.pen(button);
        self.doc.begin();
        self.gesture = match self.tool {
            Tool::Roller => {
                raster::flood(&mut self.doc.page, pt, pen.ink);
                self.doc.commit();
                Gesture::Idle
            }
            Tool::Brush | Tool::ColorEraser | Tool::Eraser | Tool::Airbrush => {
                raster::freehand(&mut self.doc.page, pt, pt, self.tool, pen);
                Gesture::Stroke {
                    last: pt,
                    axis: None,
                    pen,
                }
            }
            Tool::Curve => Gesture::Curve {
                points: vec![pt, pt],
                pen,
                tracking: true,
            },
            Tool::FilledPolygon | Tool::Polygon => Gesture::Polygon {
                points: vec![pt, pt],
                pen,
                tracking: true,
            },
            Tool::Text => Gesture::Text {
                origin: pt,
                text: String::new(),
            },
            _ => Gesture::Shape { start: pt, pen },
        };
    }

    pub(super) fn track(&mut self, pt: Pt, m: Mods, up: bool) {
        match &mut self.gesture {
            Gesture::Idle | Gesture::Text { .. } => return,
            Gesture::Stroke { last, axis, pen } => {
                let end = raster::constrain_brush(*last, pt, m.shift, axis);
                if end != *last {
                    raster::freehand(&mut self.doc.page, *last, end, self.tool, *pen);
                }
                *last = end;
            }
            Gesture::Shape { start, pen } => {
                self.doc.restore_preview();
                let end = raster::constrain(*start, pt, m.shift, self.tool == Tool::Line);
                raster::shape(&mut self.doc.page, *start, end, self.tool, *pen);
            }
            Gesture::Curve {
                points,
                pen,
                tracking,
            } => {
                if !*tracking {
                    return;
                }
                let n = points.len();
                let idx = if n == 2 { 1 } else { n - 2 };
                points[idx] = pt;
                self.doc.restore_preview();
                raster::curve(&mut self.doc.page, points, *pen);
                if up {
                    *tracking = false;
                }
                if n < 4 {
                    return;
                }
            }
            Gesture::Polygon {
                points,
                pen,
                tracking,
            } => {
                if !*tracking {
                    return;
                }
                let n = points.len();
                let prev = points[n - 2];
                let end = raster::constrain(prev, pt, m.shift, true);
                points[n - 1] = (
                    end.0.clamp(0, self.doc.page.w - 1),
                    end.1.clamp(0, self.doc.page.h - 1),
                );
                self.doc.restore_preview();
                raster::polygon(&mut self.doc.page, points, *pen, false, false);
                if up {
                    *tracking = false;
                    // POLYDP.C PolyDP: close within POLYSLOP (2) on both
                    // axes or when the point table reaches MAXpts (1000).
                    let close =
                        (points[0].0 - end.0).abs() <= 2 && (points[0].1 - end.1).abs() <= 2;
                    if close {
                        points.pop();
                    }
                    if (close && n > 3) || n >= 1000 {
                        self.finish();
                    }
                }
                return;
            }
            Gesture::Stretch { anchor, edge } => {
                let Some(sel) = &self.selection else {
                    return;
                };
                *edge = self.pick.edge(*anchor, pt, sel.area, m.shift);
                if up {
                    let (a, b) = (*anchor, *edge);
                    self.gesture = Gesture::Idle;
                    self.stretch_pick(a, b);
                }
                return;
            }
            Gesture::Pick(origin) => {
                self.selection = if *origin == pt {
                    None
                } else {
                    Some(Selection::rectangle(raster::bounds(*origin, pt)))
                };
            }
            Gesture::Lasso(points) => {
                if points.last() != Some(&pt) && points.len() < 10000 {
                    points.push(pt);
                }
                if up {
                    self.selection = Selection::lasso(points);
                }
            }
            Gesture::Moving {
                from,
                stamp,
                start,
                copy,
            } => {
                self.doc.restore_preview();
                let page = &mut self.doc.page;
                let (x, y) = (
                    (from.area.x + pt.0 - start.0).clamp(0, page.w - stamp.w),
                    (from.area.y + pt.1 - start.1).clamp(0, page.h - stamp.h),
                );
                if !*copy {
                    from.transform(page, |_| self.bg);
                }
                page.blit(x, y, stamp.w, stamp.h, &stamp.pixels);
                if let Some(selection) = &mut self.selection {
                    selection.area.x = x;
                    selection.area.y = y;
                }
            }
        }
        if up {
            self.finish();
        }
    }

    pub(super) fn finish(&mut self) {
        if let Gesture::Polygon { points, pen, .. } = std::mem::take(&mut self.gesture) {
            self.doc.restore_preview();
            raster::polygon(
                &mut self.doc.page,
                &points,
                pen,
                self.tool == Tool::FilledPolygon,
                true,
            );
        }
        self.doc.commit();
    }

    pub(super) fn cancel(&mut self) {
        self.doc.cancel();
        if self.pick != Pick::Normal {
            self.gesture = Gesture::Idle;
            self.pick = Pick::Normal;
            return;
        }
        self.selection = if let Gesture::Moving { from, .. } = std::mem::take(&mut self.gesture) {
            Some(from)
        } else {
            None
        };
    }

    /// TEXTDP.C Text2DP WM_CHAR. Keep the original 2500-character bound
    /// while allowing UTF-8. Backspacing across a line restores its baseline.
    pub(super) fn input_text(&mut self, chars: &str) {
        if let Gesture::Text { text, .. } = &mut self.gesture {
            let mut n = text.chars().count();
            for ch in chars.chars() {
                match ch {
                    '\u{8}' => {
                        if text.pop().is_some() {
                            n -= 1;
                        }
                    }
                    '\n' | '\t' if n < 2500 => {
                        text.push(ch);
                        n += 1;
                    }
                    v if !v.is_control() && n < 2500 => {
                        text.push(v);
                        n += 1;
                    }
                    _ => {}
                }
            }
            self.refresh_text();
        }
    }

    pub(super) fn refresh_text(&mut self) {
        if let Gesture::Text { origin, text } = &self.gesture {
            self.doc.restore_preview();
            self.style
                .make_text(&mut self.doc.page, *origin, text, self.fg, self.bg);
        }
    }
}
