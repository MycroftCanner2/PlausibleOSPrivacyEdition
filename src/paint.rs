//! WIN31/APPS/PBRUSH, native Paintbrush. The original procedure names are
//! given at their Rust equivalents. Document snapshots replace the pair of
//! segmented work bitmaps. No Win16 code or guest process executes here.
use crate::notepad::scroll::Part;
use crate::{api::*, gdi::*};
use std::path::{Path, PathBuf};

mod clipboard;
mod commands;
mod controls;
mod document;
mod gesture;
mod keyboard;
mod layout;
mod msp;
mod pcx;
mod pick;
mod print;
mod raster;
#[cfg(test)]
mod tests;
mod view;
mod zoom;
use zoom::Zoom;

pub use clipboard::{clear_clipboard, clipboard_bitmap, clipboard_picture, set_clipboard_bitmap};
use controls::{Dialog, TextStyle};
use document::{Document, blank};
use gesture::Gesture;
use layout::{SIZES, calc_wnds};
use pick::Pick;
use raster::{Pen, Selection, Tip};
type Pt = (i32, i32);

/// PBRUSH.H SCISSORStool..POLYFILLtool, in bitmap and dispatch-table order.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Tool {
    Lasso,
    Pick,
    Airbrush,
    Text,
    ColorEraser,
    Eraser,
    Roller,
    Brush,
    Curve,
    Line,
    Rectangle,
    FilledRectangle,
    Rounded,
    FilledRounded,
    Ellipse,
    FilledEllipse,
    Polygon,
    FilledPolygon,
}

const TOOLS: [Tool; 18] = [
    Tool::Lasso,
    Tool::Pick,
    Tool::Airbrush,
    Tool::Text,
    Tool::ColorEraser,
    Tool::Eraser,
    Tool::Roller,
    Tool::Brush,
    Tool::Curve,
    Tool::Line,
    Tool::Rectangle,
    Tool::FilledRectangle,
    Tool::Rounded,
    Tool::FilledRounded,
    Tool::Ellipse,
    Tool::FilledEllipse,
    Tool::Polygon,
    Tool::FilledPolygon,
];

// WINDATA.C default 28-color palette. Each column is stored top then bottom.
const COLORS: [Color; 28] = [
    WHITE, BLACK, 0xc0c0c0, 0x808080, 0xff0000, 0x800000, 0xffff00, 0x808000, 0x00ff00, 0x008000,
    0x00ffff, 0x008080, 0x0000ff, 0x000080, 0xff00ff, 0x800080, 0xffff80, 0x808040, 0x00ff80,
    0x004040, 0x80ffff, 0x0080ff, 0x8080ff, 0x004080, 0xff0080, 0x400080, 0xff8040, 0x804000,
];

/// WINDATA.C defltBW is ordered by columns like defltColor.
fn mono_palette() -> [Color; 28] {
    [
        255, 0, 250, 9, 242, 18, 226, 33, 208, 50, 194, 64, 176, 82, 159, 97, 130, 72, 174, 81,
        165, 90, 156, 99, 147, 108, 138, 117,
    ]
    .map(|c| c * 0x010101)
}

/// DRIVERS/DISPLAY/4PLANE/DITHER.ASM dither, square-pel thresholds.
/// The monochrome brush replaces the unfavorable 1/4 and 3/4 gray
/// patterns with offset stripes, as in the VGA brush realization.
fn mono_pixel(c: Color, x: i32, y: i32) -> Color {
    const T: [[Color; 8]; 8] = [
        [0, 32, 8, 40, 2, 34, 10, 42],
        [48, 16, 56, 24, 50, 18, 58, 26],
        [12, 44, 4, 36, 14, 46, 6, 38],
        [60, 28, 52, 20, 62, 30, 54, 22],
        [3, 35, 11, 43, 1, 33, 9, 41],
        [51, 19, 59, 27, 49, 17, 57, 25],
        [15, 47, 7, 39, 13, 45, 5, 37],
        [63, 31, 55, 23, 61, 29, 53, 21],
    ];
    let luma = (30 * (c >> 16) + 59 * ((c >> 8) & 255) + 11 * (c & 255)) / 100;
    let white = match (luma + 1) / 4 {
        16 => (x + 2 * y) & 3 == 0,
        48 => (x + 2 * y) & 3 != 2,
        n => T[(y & 7) as usize][(x & 7) as usize] < n,
    };
    if white { WHITE } else { BLACK }
}

pub struct Paint {
    doc: Document,
    tool: Tool,
    tip: Tip,
    size: usize,
    fg: Color,
    bg: Color,
    palette: [Color; 28],
    other_palette: [Color; 28],
    palette_mono: bool,
    attr_unit: controls::Unit,
    show_tools: bool,
    show_palette: bool,
    show_position: bool,
    view_picture: bool,
    zoom: i32,
    mode: Zoom,
    scroll: Pt,
    scroll_drag: Option<(bool, Part)>,
    hover: Option<Pt>,
    pointer: keyboard::Pointer,
    gesture: Gesture,
    selection: Option<Selection>,
    pick: Pick,
    clear_pick: bool,
    omit_picture: bool,
    dialog: Option<Dialog>,
    page_setup: [String; 6],
    print_setup: crate::notepad::dialogs::Setup,
    now: u64,
    style: TextStyle,
}

impl Default for Paint {
    fn default() -> Self {
        // INITGLOB.C InitGlob initializes brush, size 2, foreground index 1
        // and background index 0. Use a VGA-sized document at startup.
        Self {
            doc: Document::default(),
            tool: Tool::Brush,
            tip: Tip::Square,
            size: 1,
            fg: BLACK,
            bg: WHITE,
            palette: COLORS,
            other_palette: mono_palette(),
            palette_mono: false,
            attr_unit: controls::Unit::default(),
            show_tools: true,
            show_palette: true,
            show_position: false,
            view_picture: false,
            zoom: 1,
            mode: Zoom::Normal,
            scroll: (0, 0),
            scroll_drag: None,
            hover: None,
            pointer: keyboard::Pointer::default(),
            gesture: Gesture::Idle,
            selection: None,
            pick: Pick::Normal,
            clear_pick: false,
            omit_picture: false,
            dialog: None,
            page_setup: std::array::from_fn(|i| if i < 4 { "0.50".into() } else { String::new() }),
            print_setup: crate::notepad::dialogs::Setup::default(),
            now: 0,
            style: TextStyle::default(),
        }
    }
}

pub fn clipboard_size_supported(w: i32, h: i32) -> bool {
    document::acceptable(w, h)
}

impl Paint {
    // SETTITLE.C SetTitle and MESSAGES/USA/PBRUSH.RC IDSuntitled.
    fn display_name(&self) -> &str {
        if self.doc.path.is_none() && self.doc.name == "Untitled.bmp" {
            "(Untitled)"
        } else {
            &self.doc.name
        }
    }

    fn place_clip(&mut self, clip: &Canvas) {
        let page = &self.doc.page;
        let x = (self.scroll.0 / self.zoom).min((page.w - clip.w).max(0));
        let y = (self.scroll.1 / self.zoom).min((page.h - clip.h).max(0));
        self.pick = Pick::Normal;
        self.selection = Some(Selection::from_stamp(clip, x, y, page.w, page.h));
        self.doc.begin();
        self.doc.page.blit(x, y, clip.w, clip.h, &clip.pixels);
        self.tool = Tool::Pick;
        self.doc.commit();
    }

    fn select_palette_mode(&mut self) {
        if self.doc.mono != self.palette_mono {
            self.palette_mono = self.doc.mono;
            std::mem::swap(&mut self.palette, &mut self.other_palette);
            self.fg = BLACK;
            self.bg = WHITE;
        }
    }

    fn replace(&mut self, doc: Document) {
        self.doc = doc;
        self.select_palette_mode();
        self.clear_transient();
        self.scroll = (0, 0);
        self.zoom = 1;
        self.mode = Zoom::Normal;
        self.view_picture = false;
        self.dialog = None;
    }

    fn clear_transient(&mut self) {
        self.gesture = Gesture::Idle;
        self.hover = None;
        self.scroll_drag = None;
        self.selection = None;
        self.pick = Pick::Normal;
    }

    fn entire(&self) -> Selection {
        Selection::rectangle(Rect::new(0, 0, self.doc.page.w, self.doc.page.h))
    }

    fn pen(&self, button: Mouse) -> Pen {
        let (ink, paper) = if button == Mouse::Right {
            (self.bg, self.fg)
        } else {
            (self.fg, self.bg)
        };
        if self.mode.grid() {
            return Pen {
                ink,
                paper,
                width: 1,
                tip: Tip::Square,
            };
        }
        Pen {
            ink,
            paper,
            width: SIZES[self.size],
            tip: self.tip,
        }
    }

    fn event_inner(&mut self, e: Event, w: i32, h: i32) -> Action {
        match e {
            Event::Move(x, y, _) | Event::Down(x, y, ..) | Event::Up(x, y, ..) => {
                self.pointer.location = Some((x, y));
                self.pointer.virtual_cursor = false;
                self.pointer.tool_cursor = false;
            }
            Event::Command("menu_enter") => {
                self.pointer.tool_cursor = false;
                return Action::None;
            }
            Event::Blur => self.pointer = keyboard::Pointer::default(),
            _ => {}
        }
        if let Event::Tick(now) = e {
            self.now = now;
        }
        if self.print_setup.visible() {
            return self.print_setup.event(&e, Rect::new(0, 0, w, h), self.now);
        }
        if self.view_picture {
            if matches!(e, Event::Down(..) | Event::Key(..) | Event::Command(_)) {
                self.view_picture = false;
            }
            return Action::None;
        }
        if self.dialog.is_some() {
            return self.dialog_event(e, w, h);
        }
        let l = calc_wnds(self, w, h);
        self.scroll = l.offset;
        if self.mode != Zoom::Normal && self.zoom_event(&e, &l) {
            return Action::None;
        }
        let origin = self.mode.origin();
        match e {
            Event::Down(x, y, button, mods, count) => {
                self.hover = None;
                if l.tools.contains(x, y) {
                    // TOOLWP.C ToolWP including the four double-click actions.
                    self.finish();
                    self.selection = None;
                    self.pick = Pick::Normal;
                    self.tool = l.tool(x, y);
                    if count == 2 {
                        match self.tool {
                            Tool::Eraser => return Action::New,
                            Tool::ColorEraser => {
                                self.doc.begin();
                                self.entire().transform(&mut self.doc.page, |c| {
                                    if c == self.fg { self.bg } else { c }
                                });
                                self.doc.commit();
                            }
                            Tool::Brush => self.dialog = Some(Dialog::brush(self.tip)),
                            Tool::Pick => self.view_picture = true,
                            _ => {}
                        }
                    }
                } else if l.sizes.contains(x, y) {
                    self.finish();
                    self.size = l.size(y);
                } else if l.colors.contains(x, y) {
                    // COLORWP.C WM_LBUTTONDOWN / WM_RBUTTONDOWN
                    if let Some(index) = l.swatch(x, y) {
                        if button == Mouse::Right {
                            self.bg = self.palette[index];
                        } else {
                            self.fg = self.palette[index];
                        }
                        if count == 2 {
                            self.dialog = Some(Dialog::color(index, self.palette[index]));
                        }
                    } else {
                        std::mem::swap(&mut self.fg, &mut self.bg);
                    }
                    self.refresh_text();
                } else if let Some(bar) =
                    l.bars.into_iter().flatten().find(|b| b.rect.contains(x, y))
                {
                    let part = bar.hit(bar.along(x, y));
                    self.scroll_drag = Some((bar.vertical, part));
                    let pos = l.scroll_step(bar, part);
                    if bar.vertical {
                        self.scroll.1 = origin.1 + pos;
                    } else {
                        self.scroll.0 = origin.0 + pos;
                    }
                } else if l.paper.contains(x, y) {
                    let pt = l.point(x, y, &self.doc.page);
                    self.hover = Some(pt);
                    self.begin_gesture(pt, button, mods, count);
                }
            }
            Event::Move(x, y, m) => {
                let pt = l.point(x, y, &self.doc.page);
                self.hover = l.paper.contains(x, y).then_some(pt);
                if let Some((vert, Part::Thumb(grab))) = self.scroll_drag {
                    if let Some(bar) = l.bars[vert as usize] {
                        let pos = bar.drag(bar.along(x, y), grab) as i32;
                        if vert {
                            self.scroll.1 = origin.1 + pos;
                        } else {
                            self.scroll.0 = origin.0 + pos;
                        }
                    }
                } else if self.scroll_drag.is_none() {
                    self.track(pt, m, false);
                }
            }
            Event::Up(x, y, _, mods) => {
                if self.scroll_drag.take().is_none() {
                    let pt = l.point(x, y, &self.doc.page);
                    self.hover = l.paper.contains(x, y).then_some(pt);
                    self.track(pt, mods, true);
                }
            }
            Event::Scroll(_, _, dx, dy, m) => {
                if m.shortcut() {
                    self.set_zoom(dy > 0, w, h);
                } else {
                    if m.shift && dx == 0 {
                        self.scroll.0 -= dy * 8;
                    } else {
                        self.scroll.0 -= dx * 8;
                        self.scroll.1 -= dy * 10;
                    }
                    self.scroll = calc_wnds(self, w, h).offset;
                }
            }
            Event::Key(key, mods) => return self.key(key, mods, w, h),
            Event::Command(cmd) => return self.command(cmd, w, h),
            Event::Text(s) | Event::Paste(s) => self.input_text(&s),
            Event::PasteBitmap(image) => {
                if clipboard_size_supported(image.w, image.h)
                    && image.pixels.len() == (image.w * image.h) as usize
                {
                    self.finish();
                    clipboard::receive(self, image);
                }
            }
            Event::Blur => {
                self.hover = None;
                self.scroll_drag = None;
                self.finish();
            }
            Event::Tick(_) => {}
        }
        Action::None
    }
}

impl App for Paint {
    fn title(&self) -> String {
        format!("Paintbrush - {}", self.display_name())
    }
    fn print_job(&self) -> Result<crate::printing::PrintJob, String> {
        // PRINTDLG.C PrintFileDlg defaults to IDWHOLE, 100%, one proof.
        self.print_image()
    }
    fn cursor(&self, x: i32, y: i32) -> Cursor {
        if self.pointer.virtual_cursor {
            return Cursor::Hidden;
        }
        if self.print_setup.visible() {
            return self.print_setup.cursor(x, y);
        }
        if let Some(dialog) = &self.dialog {
            return dialog.cursor(x, y);
        }
        self.pointer_shape()
    }
    fn inactive_title(&self) -> bool {
        self.dialog.is_some() || self.print_setup.visible()
    }
    fn overlay_hit(&self, _x: i32, _y: i32) -> bool {
        self.inactive_title()
    }
    fn overlay(&self, c: &mut Canvas, client: Rect, now: u64) {
        if self.show_position {
            self.position_box(c, client);
        }
        if let Some(dialog) = &self.dialog {
            dialog.draw(c, client, now);
        }
        self.print_setup.draw(c, client, now);
    }

    fn menus(&self) -> Vec<Menu> {
        self.app_menus()
    }
    fn draw(&self, c: &mut Canvas, r: Rect, active: bool, now: u64) {
        if self.view_picture {
            let p = &self.doc.page;
            c.fill(r, BLACK);
            c.blit(
                r.x + (r.w - p.w) / 2,
                r.y + (r.h - p.h) / 2,
                p.w,
                p.h,
                &p.pixels,
            );
            c.preserve_rgb(r);
        } else {
            self.paint_window(c, r, active, now);
            if self.pointer.virtual_cursor
                && let Some((x, y)) = self.pointer.location
            {
                self.draw_pointer(c, r.x + x, r.y + y);
            }
        }
    }
    fn event(&mut self, e: Event, w: i32, h: i32) -> Action {
        if self.pointer_input(&e) {
            return Action::None;
        }
        self.event_inner(e, w, h)
    }
    fn key_up(&mut self, key: Key, m: Mods, w: i32, h: i32) -> Action {
        self.release_button(key, m, w, h)
    }
    fn dirty(&self) -> bool {
        self.doc.dirty()
    }
    fn path(&self) -> Option<&Path> {
        self.doc.path.as_deref()
    }
    fn filename(&self) -> String {
        self.doc.name.clone()
    }
    fn extensions(&self) -> Vec<&'static str> {
        vec!["bmp", "png", "jpg", "jpeg", "pcx", "msp"]
    }
    fn save_extensions(&self) -> Vec<&'static str> {
        vec!["bmp", "png", "pcx", "msp"]
    }
    fn export(&self, op: &str, path: &Path) -> Result<(), String> {
        match op {
            "paint_palette" => document::save_palette(path, &self.palette),
            "paint_selection" => {
                // SAVECLIP.C SaveClip saves only the current pick. It never
                // updates the document name or clears its modified flag.
                let selected = self
                    .selection
                    .as_ref()
                    .ok_or("Select part of the picture first.")?;
                let mut clip = selected.capture(&self.doc.page);
                for value in &mut clip.pixels {
                    if *value == TRANSPARENT {
                        *value = self.bg;
                    }
                }
                document::write_image(path, &clip)
            }
            _ => Err("Unknown Paintbrush export.".into()),
        }
    }

    fn import(&mut self, op: &str, path: &Path) -> Result<(), String> {
        match op {
            "paint_palette" => {
                let new = document::read_palette(path)?;
                let lookup = |color| {
                    self.palette
                        .iter()
                        .position(|&value| value == color)
                        .map(|i| new[i])
                        .unwrap_or(color)
                };
                self.fg = lookup(self.fg);
                self.bg = lookup(self.bg);
                self.palette = new;
            }
            "paint_selection" => {
                let doc = Document::read(path)?;
                self.finish();
                self.place_clip(&doc.page);
            }
            _ => return Err("Unknown Paintbrush import.".into()),
        }
        Ok(())
    }

    fn load(&mut self, path: &Path) -> Result<(), String> {
        let doc = Document::read(path)?;
        self.replace(doc);
        Ok(())
    }
    fn save(&mut self, path: &Path) -> Result<(), String> {
        self.finish();
        self.doc.write(path)
    }
    fn new_document(&mut self) {
        let mut doc = Document::default();
        doc.page.clear(self.bg);
        self.replace(doc);
    }
}

impl Paint {
    fn pointer_shape(&self) -> Cursor {
        let Some(pt) = self.hover else {
            return Cursor::Arrow;
        };
        if self.view_picture || self.scroll_drag.is_some() {
            return Cursor::Arrow;
        }
        if self.mode == Zoom::Aim {
            return Cursor::Hidden;
        }
        if self.mode.grid() && self.tool == Tool::Brush {
            return Cursor::Arrow;
        }
        if self.mode.overview() {
            return Cursor::Hidden;
        }
        if self.pick != Pick::Normal {
            return Cursor::Cross;
        }
        if self.selection.as_ref().is_some_and(|s| s.contains(pt)) {
            return Cursor::Move;
        }
        match self.tool {
            Tool::Text => Cursor::Text,
            Tool::Roller => Cursor::Fill,
            Tool::Pick | Tool::Lasso => Cursor::Pick,
            Tool::Brush | Tool::Eraser | Tool::ColorEraser => Cursor::Hidden,
            _ => Cursor::Cross,
        }
    }
}
