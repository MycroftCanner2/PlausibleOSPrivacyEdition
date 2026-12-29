//! CORE/SHELL/TASKMAN and USER/MDIWIN.C run on PlausibleOS windows only.
use super::*;
use tasklist::{ResultAction as R, TaskList};
impl Desktop {
    pub(super) fn show_tasks(&mut self, at: Option<(i32, i32)>) {
        self.deactivate();
        let tasks = self
            .z
            .iter()
            .rev()
            .map(|&id| (id, self.win(id).app.title()))
            .collect();
        let mut t = TaskList::new(tasks, self.screen.w, self.screen.h);
        if let Some((x, y)) = at {
            t.place_at(x, y)
        }
        t.input(&Input::Tick(self.now));
        self.task_list = Some(t);
    }
    pub(super) fn task_input(&mut self, e: &Input) {
        let Some(t) = &mut self.task_list else { return };
        let result = t.input(e);
        if let R::Pending = result {
            return;
        }
        self.task_list = None;
        match result {
            R::Cancel | R::Pending => {}
            R::Switch(id) | R::End(id) => {
                if self.windows.get(id).is_none() {
                    return;
                }
                self.activate(id);
                if matches!(result, R::End(_)) {
                    self.close(id)
                }
            }
            R::Cascade | R::Arrange | R::Tile | R::TileShift => self.arrange(result),
        }
    }
    // MDIWIN.C ArrangeIconicWindows precedes both CascadeChildWindows
    // and TileChildWindows. Move fixed windows, keeping their client sizes.
    fn arrange(&mut self, command: R) {
        let (w, mut h) = self.bounds();
        let ids = self.z.clone();
        let mut normal = Vec::new();
        let mut count = 0;
        let spacing = crate::control::icon_spacing().clamp(36, w);
        let cols = w / spacing;
        for id in ids {
            if self.win(id).icon.is_some() {
                self.win_mut(id).icon = Some(Rect::new(
                    count % cols * spacing,
                    (h - 72 * (1 + count / cols)).max(0),
                    spacing,
                    72,
                ));
                count += 1
            } else {
                normal.push(id)
            }
        }
        if normal.is_empty() || matches!(command, R::Arrange) {
            return;
        }
        if count != 0 {
            h -= 72
        }
        if matches!(command, R::Cascade) {
            let depth = h / (3 * 22);
            for (i, id) in normal.into_iter().enumerate() {
                let shift = (i as i32 % (depth + 1)) * 22;
                self.place(id, Rect::new(shift, shift, w - depth * 22, h - depth * 22));
            }
            return;
        }
        let n = normal.len() as i32;
        let short = n.isqrt();
        let cols = if matches!(command, R::TileShift) {
            short
        } else {
            n / short
        };
        for i in 0..cols {
            let rows = n / cols + i32::from(cols - i <= n % cols);
            for j in 0..rows {
                let id = normal.pop().unwrap();
                self.place(
                    id,
                    Rect::new(i * (w / cols), j * (h / rows), w / cols, h / rows),
                );
            }
        }
    }
    fn place(&mut self, id: Handle, mut r: Rect) {
        let (w, h) = self.bounds();
        let frame = self.frame(id);
        let win = self.win_mut(id);
        if !frame.thick {
            r.w = win.normal.w;
            r.h = win.normal.h
        }
        if win.aligned() {
            r.x = ((r.x + 8) & !7) - 4
        }
        win.maxed = false;
        win.normal = r;
        win.clamp(w, h);
        win.app.save_placement(win.normal, false)
    }
}
