//! WinFile's WM_SIZE / listbox geometry, in logical VGA pixels.
//! Both hit testing and painting call these routines.
use super::*;

pub(super) const ITEM: i32 = 16;
pub(super) const DRIVE_W: i32 = 27;
pub(super) const DRIVE_H: i32 = 14;
pub(super) const STATUS: i32 = 23;
pub(super) const BAR: i32 = 16;
pub(super) const SPLIT: i32 = 3;
pub(super) const FONT: Font = Font::Normal;

/// WFINIT.C GetTextStuff, with a one-pixel SM_CYBORDER.
fn drive_size() -> (i32, i32) {
    (
        DRIVE_W + FONT.advance('M') + 8,
        (DRIVE_H + 8).max(FONT.height()),
    )
}

/// WFDRIVES.C GetDriveRect. Negative hit margins in DriveFromPoint are
/// applied to the same rectangle that DrawDrive uses.
pub(super) fn drive_rect(bar: Rect, n: usize) -> Rect {
    let (w, h) = drive_size();
    let per_row = (bar.w / w).max(1);
    Rect::new(
        bar.x + n as i32 % per_row * w,
        bar.y + n as i32 / per_row * h,
        w,
        h,
    )
}

pub(super) fn drive_from_point(bar: Rect, x: i32, y: i32) -> Option<usize> {
    (0..DRIVES.len()).find(|&n| drive_rect(bar, n).inset(1).contains(x, y))
}

/// WFTREE.C CompactPath. Preserve the final component and retreat one
/// character at a time, with a measured ellipsis between prefix and suffix.
pub(super) fn compact_path(path: &str, width: i32) -> String {
    let f = Font::System;
    if f.width(path) <= width {
        return path.into();
    }
    let (prefix, tail) = path.split_at(path.rfind('\\').unwrap_or(path.len()));
    let mut available = width - f.width(tail) - f.width("...");
    let cut = prefix
        .char_indices()
        .find_map(|(i, ch)| {
            available -= f.advance(ch);
            (available < 0).then_some(i)
        })
        .unwrap_or(prefix.len());
    format!("{}...{}", &prefix[..cut], tail)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Axis {
    TreeX,
    TreeY,
    ListX,
    ListY,
}
impl Axis {
    pub fn vertical(self) -> bool {
        matches!(self, Self::TreeY | Self::ListY)
    }
}

#[derive(Debug, Copy, Clone)]
pub(super) struct Scroll {
    pub axis: Axis,
    pub rect: Rect,
    pub pos: i32,
    pub max: i32,
    pub page: i32,
    pub step: i32,
}
impl Scroll {
    fn new(axis: Axis, rect: Rect, dim: (i32, i32), step: i32, f: &Files) -> Self {
        let (total, page) = dim;
        let max = (total - page).max(0);
        Self {
            axis,
            rect,
            pos: f.offset[axis as usize].clamp(0, max),
            max,
            page,
            step,
        }
    }
    pub fn relative(self, x: i32, y: i32) -> i32 {
        if self.axis.vertical() {
            y - self.rect.y
        } else {
            x - self.rect.x
        }
    }
    pub fn length(self) -> i32 {
        if self.axis.vertical() {
            self.rect.h
        } else {
            self.rect.w
        }
    }
    pub fn travel(self) -> i32 {
        (self.length() - 3 * BAR - 1).max(0)
    }
    pub fn thumb(self) -> i32 {
        BAR + ((i64::from(self.travel()) * i64::from(self.pos) + i64::from(self.max / 2))
            / i64::from(self.max.max(1))) as i32
    }
    pub fn drag_to(self, coord: i32) -> i32 {
        let travel = self.travel().max(1);
        ((i64::from((coord - BAR).clamp(0, travel)) * i64::from(self.max) + i64::from(travel) / 2)
            / i64::from(travel)) as i32
    }
}

#[derive(Debug)]
pub(super) struct Layout {
    pub desktop: Rect,
    pub child: Rect,
    pub status: Rect,
    pub drives: Rect,
    pub tree: Rect,
    pub divider: Rect,
    pub files: Rect,
    pub bars: [Scroll; 4],
    pub rows: i32,
    pub column: i32,
}

impl Layout {
    /// WFTREE.C ResizeWindows. The 16-pixel scrollbars share one edge
    /// with the client border. Name-only listboxes flow vertically first.
    pub fn new(f: &Files, r: Rect) -> Self {
        let status_h = if f.status { STATUS } else { 0 };
        let desktop = Rect::new(r.x, r.y, r.w, (r.h - status_h).max(0));
        let status = Rect::new(r.x, desktop.bottom(), r.w, status_h);
        let width = desktop.w.min(f.normal.w);
        let height = desktop.h.min(f.normal.h);
        let child = if f.state == State::Maximized {
            desktop
        } else {
            Rect::new(
                r.x + f.normal.x.clamp(0, desktop.w - width),
                r.y + f.normal.y.clamp(0, desktop.h - height),
                width,
                height,
            )
        };
        let body = if f.mdi_maximized() {
            desktop
        } else {
            chrome::client(child, false)
        };
        let (dw, dh) = drive_size();
        let drive_h = (DRIVES.len() as i32 / (body.w / dw).max(1) + 1) * dh + 1;
        let drives = Rect::new(body.x, body.y, body.w, drive_h);
        let top = drives.bottom();
        let h = (body.bottom() - top - BAR - 1).max(0);
        let split = match f.view {
            View::Directory => 0,
            View::Tree => body.w,
            View::Both => f
                .split
                .unwrap_or(f.normal.w.min(desktop.w) / 2)
                .clamp(54, (body.w - 54).max(54)),
        };
        // With only one pane, ResizeWindows leaves a three-pixel grab
        // handle at the left edge so a drag can restore the second pane.
        let offset = if f.view == View::Tree { SPLIT + 1 } else { 0 };
        let tree = Rect::new(
            body.x + offset,
            top + 1,
            (split - BAR - 1 - offset).max(0),
            h,
        );
        let divider_x = if f.view == View::Both {
            body.x + split
        } else {
            body.x
        };
        let divider = Rect::new(divider_x, top, SPLIT, h + BAR + 1);
        let list_start = body.x + split + SPLIT + 1;
        let files = Rect::new(
            list_start,
            top + 1,
            (body.right() - list_start - if f.details { BAR } else { 0 }).max(0),
            h,
        );
        let rows = (h / ITEM).max(1);
        let col = f.list.column_width.min(files.w.max(1));
        let columns = (files.w / col).max(1);
        let count = f.list.count() as i32;
        let list_x = if f.details {
            (f.details_width(), files.w)
        } else {
            ((count + rows - 1) / rows, columns)
        };
        let bar_w = |area: Rect| Rect::new(area.x - 1, area.bottom(), area.w + 2, BAR + 1);
        let bar_h = |area: Rect| Rect::new(area.right(), area.y - 1, BAR + 1, area.h + 2);
        let empty = Rect::default();
        use Axis::*;
        let bars = [
            Scroll::new(
                TreeX,
                if tree.is_empty() { empty } else { bar_w(tree) },
                (f.list.tree_width, tree.w),
                FONT.advance('M'),
                f,
            ),
            Scroll::new(
                TreeY,
                if tree.is_empty() { empty } else { bar_h(tree) },
                (f.tree_len() as i32, rows),
                1,
                f,
            ),
            Scroll::new(
                ListX,
                if files.is_empty() {
                    empty
                } else {
                    bar_w(files)
                },
                list_x,
                if f.details { FONT.advance('M') } else { 1 },
                f,
            ),
            Scroll::new(
                ListY,
                if f.details && !files.is_empty() {
                    bar_h(files)
                } else {
                    empty
                },
                (count, rows),
                1,
                f,
            ),
        ];
        Self {
            desktop,
            child,
            status,
            drives,
            tree,
            divider,
            files,
            bars,
            rows,
            column: col,
        }
    }

    pub fn pos(&self, axis: Axis) -> i32 {
        self.bars[axis as usize].pos
    }

    pub fn file_at(&self, x: i32, y: i32, details: bool) -> Option<usize> {
        if !self.files.contains(x, y) {
            return None;
        }
        let row = (y - self.files.y) / ITEM;
        if details {
            return Some((self.pos(Axis::ListY) + row) as usize);
        }
        if row >= self.rows {
            return None;
        }
        let col = (x - self.files.x) / self.column + self.pos(Axis::ListX);
        Some((col * self.rows + row) as usize)
    }
}
