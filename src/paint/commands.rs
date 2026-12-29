//! Native dispatch for the PBRUSH.RC pbrush2 menu and pbrush accelerators.
//! The original Ctrl+N / Ctrl+O zoom keys coexist with Mac Cmd+N / Cmd+O.
use super::*;

impl Paint {
    pub(super) fn app_menus(&self) -> Vec<Menu> {
        let sel = self.selection.is_some();
        let i = Item::new;
        let sep = Item::sep;
        let style = &self.style;
        let mut menus = vec![
            (
                "&File",
                vec![
                    i("&New", "new"),
                    i("&Open...", "open"),
                    i("&Save\tCtrl+S", "save"),
                    i("Save &As...", "save_as"),
                    sep(),
                    i("Page Se&tup...", "page_setup"),
                    i("&Print...", "print").enabled(false),
                    i("P&rint Setup...", "print_setup"),
                    sep(),
                    i("E&xit", "exit"),
                ],
            ),
            (
                "&Edit",
                vec![
                    i("&Undo\tCtrl+Z", "undo").enabled(self.doc.can_undo()),
                    sep(),
                    i("Cu&t\tCtrl+X", "cut").enabled(sel),
                    i("&Copy\tCtrl+C", "copy").enabled(sel),
                    i("&Paste\tCtrl+V", "paste"),
                    sep(),
                    i("C&opy To...", "copy_to").enabled(sel),
                    i("Paste &From...", "paste_from"),
                ],
            ),
            (
                "&View",
                vec![
                    i("Zoom &In\tCtrl+N", "in")
                        .enabled(self.mode == Zoom::Normal || self.mode.overview()),
                    i("Zoom &Out\tCtrl+O", "out").enabled(!self.mode.overview()),
                    i("&View Picture\tCtrl+P", "picture"),
                    sep(),
                    i("&Tools and Linesize", "tools").checked(self.show_tools),
                    i("&Palette", "palette").checked(self.show_palette),
                    sep(),
                    i("&Cursor Position", "position").checked(self.show_position),
                ],
            ),
            (
                "&Text",
                vec![
                    i("&Regular", "regular").checked(style.regular()),
                    sep(),
                    i("&Bold\tCtrl+B", "bold").checked(style.bold),
                    i("&Italic\tCtrl+I", "italic").checked(style.italic),
                    i("&Underline\tCtrl+U", "underline").checked(style.underline),
                    sep(),
                    i("&Outline", "outline").checked(style.outline),
                    i("&Shadow", "shadow").checked(style.shadow),
                    sep(),
                    i("&Fonts...", "fonts"),
                ],
            ),
            (
                "&Pick",
                vec![
                    i("Flip &Horizontal", "flip_h").enabled(sel),
                    i("Flip &Vertical", "flip_v").enabled(sel),
                    i("&Inverse", "invert").enabled(sel),
                    sep(),
                    i("&Shrink + Grow", "scale")
                        .enabled(sel)
                        .checked(self.pick == Pick::Scale),
                    i("&Tilt", "tilt")
                        .enabled(sel)
                        .checked(self.pick == Pick::Tilt),
                    sep(),
                    i("&Clear", "clear_pick")
                        .enabled(sel)
                        .checked(self.clear_pick),
                ],
            ),
            (
                "&Options",
                vec![
                    i("&Image Attributes...", "attributes"),
                    i("&Brush Shapes...", "brush"),
                    i("&Edit Colors...", "colors"),
                    i("&Get Colors...", "get_colors"),
                    i("&Save Colors...", "save_colors"),
                    i("&Omit Picture Format", "omit_picture").checked(self.omit_picture),
                ],
            ),
            (
                "&Help",
                vec![
                    i("&Contents", "help"),
                    i("&Search for Help On...", "help_search"),
                    i("&How to Use Help", "help_usage"),
                    sep(),
                    i("&About Paintbrush...", "about"),
                ],
            ),
        ];
        if self.mode != Zoom::Normal {
            for index in [0, 3, 4, 5] {
                // MENUCMD.C MiZoInEn2 disables the heading by position.
                menus[index].1.clear();
            }
            if !self.mode.overview() {
                for item in &mut menus[2].1 {
                    if !matches!(item.command, "out" | "") {
                        item.enabled = false;
                    }
                }
                for item in &mut menus[1].1 {
                    if matches!(item.command, "paste_from" | "paste") {
                        item.enabled = false;
                    }
                }
            }
        }
        if self.dialog.as_ref().is_some_and(Dialog::color_open) {
            // MENUCMD.C MiEdCoEn leaves Help available.
            for (_, items) in &mut menus[..6] {
                items.clear();
            }
        }
        menus
    }

    pub(super) fn key(&mut self, key: Key, m: Mods, w: i32, h: i32) -> Action {
        let text = matches!(self.gesture, Gesture::Text { .. });
        let cmd = match key {
            Key::Char(ch) if m.shortcut() => match ch {
                's' if m.shift => "save_as",
                's' => "save",
                'n' if m.cmd => "new",
                'o' if m.cmd => "open",
                'n' => "in",
                'o' => "out",
                '+' | '=' => "larger",
                '-' => "smaller",
                'p' => "picture",
                'z' if m.shift => "redo",
                'z' => "undo",
                'y' => "redo",
                'x' => "cut",
                'c' => "copy",
                'v' => "paste",
                'a' => "all",
                'b' => "bold",
                'i' => "italic",
                'u' => "underline",
                _ => return Action::None,
            },
            Key::Backspace if m.alt => "undo",
            Key::Insert if m.shift => "paste",
            Key::Insert if m.ctrl => "copy",
            Key::Delete if m.shift => "cut",
            Key::Escape => {
                self.cancel();
                return Action::None;
            }
            Key::Enter if text => {
                self.input_text("\n");
                return Action::None;
            }
            Key::Tab if text => {
                self.input_text("\t");
                return Action::None;
            }
            Key::Backspace if text => {
                self.input_text("\u{8}");
                return Action::None;
            }
            Key::Enter => {
                self.finish();
                return Action::None;
            }
            Key::Tab | Key::Insert => return self.pointer_key(key, m, w, h),
            Key::Delete if self.selection.is_none() && !text => {
                return self.pointer_key(key, m, w, h);
            }
            Key::Left | Key::Right | Key::Up | Key::Down if !m.shift || self.key_dragging() => {
                return self.pointer_key(key, m, w, h);
            }
            Key::Home | Key::End | Key::PageUp | Key::PageDown if self.key_dragging() => {
                return Action::None;
            }
            Key::F(1) => "help",
            Key::Delete | Key::Backspace => "clear",
            Key::Left
            | Key::Right
            | Key::Up
            | Key::Down
            | Key::PageUp
            | Key::PageDown
            | Key::Home
            | Key::End => {
                let l = calc_wnds(self, w, h);
                match key {
                    Key::Left => self.scroll.0 -= 8,
                    Key::Right => self.scroll.0 += 8,
                    Key::Up => self.scroll.1 -= 10,
                    Key::Down => self.scroll.1 += 10,
                    Key::PageUp => self.scroll.1 -= l.paper.h,
                    Key::PageDown => self.scroll.1 += l.paper.h,
                    Key::Home => self.scroll = (0, 0),
                    Key::End => {
                        self.scroll = (self.doc.page.w * self.zoom, self.doc.page.h * self.zoom)
                    }
                    _ => {}
                }
                self.scroll = calc_wnds(self, w, h).offset;
                return Action::None;
            }
            _ => return Action::None,
        };
        self.command(cmd, w, h)
    }

    pub(super) fn set_zoom(&mut self, inward: bool, w: i32, h: i32) {
        let l = calc_wnds(self, w, h);
        let center = self.hover.unwrap_or_else(|| {
            l.point(
                l.paper.x + l.paper.w / 2,
                l.paper.y + l.paper.h / 2,
                &self.doc.page,
            )
        });
        self.zoom = if inward {
            (self.zoom * 2).min(8)
        } else {
            (self.zoom / 2).max(1)
        };
        let l = calc_wnds(self, w, h);
        self.scroll = (
            center.0 * self.zoom - l.paper.w / 2,
            center.1 * self.zoom - l.paper.h / 2,
        );
        self.scroll = calc_wnds(self, w, h).offset;
        self.hover = None;
    }

    pub(super) fn command(&mut self, cmd: &str, w: i32, h: i32) -> Action {
        if matches!(cmd, "in" | "out") {
            self.zoom_command(cmd == "in", w, h);
            self.update_hover(w, h);
            return Action::None;
        }
        if self.mode != Zoom::Normal
            && !matches!(
                cmd,
                "position"
                    | "undo"
                    | "redo"
                    | "copy"
                    | "cut"
                    | "paste"
                    | "copy_to"
                    | "paste_from"
                    | "help"
                    | "help_search"
                    | "help_usage"
                    | "about"
            )
        {
            self.leave_zoom();
        }
        match cmd {
            "regular" | "bold" | "italic" | "underline" | "shadow" | "outline" => {
                self.style.toggle(cmd);
                self.refresh_text();
                return Action::None;
            }
            "fonts" => {
                self.dialog = Some(Dialog::fonts(&self.style, self.fg));
                return Action::None;
            }
            "paste" if matches!(self.gesture, Gesture::Text { .. }) => return Action::Paste,
            "undo" if !matches!(self.gesture, Gesture::Idle) => {
                self.cancel();
                return Action::None;
            }
            _ => {}
        }
        self.finish();
        self.hover = None;
        match cmd {
            "new" => return Action::New,
            "open" => return Action::Open,
            "save" => return Action::Save,
            "save_as" => return Action::SaveAs,
            "page_setup"=>self.dialog=Some(Dialog::page(&self.page_setup)),
            "print_setup"=>self.print_setup.show(false),
            "exit" => return Action::Close,
            "undo" | "redo" => {
                if cmd == "redo" && !self.doc.can_redo() {
                    return Action::None;
                }
                self.doc.step(cmd == "redo");
                self.select_palette_mode();
                self.clear_transient();
            }
            "all" => {
                self.pick = Pick::Normal;
                self.selection = Some(self.entire());
                self.tool = Tool::Pick;
            }
            "paste" => return Action::PasteBitmap,
            "position" => {self.show_position = !self.show_position; self.update_hover(w,h);},
            "get_colors" => return Action::Import("paint_palette"),
            "save_colors" => return Action::Export("paint_palette", "Colors.pal".into()),
            "paste_from" => return Action::Import("paint_selection"),
            "copy_to" if self.selection.is_some() => {
                return Action::Export("paint_selection", "Selection.bmp".into());
            }
            "larger" | "smaller" => self.set_zoom(cmd == "larger", w, h),
            "picture" => self.view_picture = true,
            "tools" => self.show_tools = !self.show_tools,
            "palette" => self.show_palette = !self.show_palette,
            "attributes" => {
                self.dialog = Some(Dialog::attributes(
                    self.doc.page.w,
                    self.doc.page.h,
                    self.attr_unit,
                    self.doc.mono,
                ))
            }
            "brush" => self.dialog = Some(Dialog::brush(self.tip)),
            "colors" => {
                self.dialog = Some(Dialog::color(
                    self.palette
                        .iter()
                        .position(|&p| p == self.fg)
                        .unwrap_or(27),
                    self.fg,
                ))
            }
            "omit_picture" => self.omit_picture = !self.omit_picture,
            "reset_colors" => {
                self.palette = if self.doc.mono {
                    mono_palette()
                } else {
                    COLORS
                };
                self.bg = WHITE;
                self.fg = BLACK;
            }
            "about" => return Action::About,
            "help" => return Action::Message("Paintbrush Help".into(), HELP.into()),
            "help_search" => return Action::Message("Paintbrush Help".into(), "Brush shapes, colors and image size are under Options.\nUse Pick for flips, scaling and tilting a selection.\nUse View to show the cursor position or magnify a picture.".into()),
            "help_usage" => return Action::Message("How to Use Help".into(), "Press F1 for Paintbrush shortcuts.\nChoose Help, then Contents to review drawing controls.\nPress Enter or Escape to return to the picture.".into()),
            _ if self.selection.is_some() => {
                self.pick_command(cmd);
                if matches!(cmd, "cut" | "copy")
                    && let Some(bitmap) = clipboard_bitmap()
                {
                    return Action::CopyBitmap(bitmap);
                }
            }
            _ => {}
        }
        Action::None
    }

    fn pick_command(&mut self, cmd: &str) {
        let Some(sel) = self.selection.as_ref() else {
            return;
        };
        match cmd {
            "cut" | "copy" => {
                clipboard::put(sel.capture(&self.doc.page), self.bg, !self.omit_picture);
                if cmd == "copy" {
                    return;
                }
            }
            "scale" | "tilt" => {
                let mode = if cmd == "scale" {
                    Pick::Scale
                } else {
                    Pick::Tilt
                };
                self.pick = if self.pick == mode {
                    Pick::Normal
                } else {
                    mode
                };
                return;
            }
            "clear_pick" => {
                self.clear_pick = !self.clear_pick;
                return;
            }
            "flip_h" | "flip_v" | "invert" | "clear" | "crop" => {}
            _ => return,
        }
        self.pick = Pick::Normal;
        self.doc.begin();
        let page = &mut self.doc.page;
        let r = sel.area;
        match cmd {
            "flip_h" | "flip_v" => {
                // FLIPPOLY.C FlipPoly reflects every selected pixel about
                // right-1 or bottom-1, including a free-form selection's mask.
                let mut stamp = sel.capture(page);
                sel.transform(page, |_| self.bg);
                if cmd == "flip_h" {
                    for row in stamp.pixels.chunks_exact_mut(r.w as usize) {
                        row.reverse();
                    }
                } else {
                    for y in 0..r.h / 2 {
                        for x in 0..r.w {
                            stamp
                                .pixels
                                .swap((y * r.w + x) as usize, ((r.h - 1 - y) * r.w + x) as usize);
                        }
                    }
                }
                page.blit(r.x, r.y, r.w, r.h, &stamp.pixels);
                self.selection = Some(Selection::from_stamp(&stamp, r.x, r.y, page.w, page.h));
            }
            "invert" => sel.transform(page, |c| WHITE ^ c),
            "crop" => {
                let mut result = sel.capture(page);
                for v in &mut result.pixels {
                    if *v == TRANSPARENT {
                        *v = self.bg;
                    }
                }
                *page = result;
                self.clear_transient();
                self.scroll = (0, 0);
            }
            _ => {
                sel.transform(page, |_| self.bg);
                self.selection = None;
            }
        }
        self.doc.commit();
    }
}

const HELP: &str = concat!(
    "Choose a tool and a line size on the left.\n",
    "Left-click a color for ink or right-click for the background.\n",
    "Option-click to sample a color. Hold Shift to constrain a stroke.\n",
    "Double-click to close a polygon. For curves, drag a line and two bends.\n",
    "Select with scissors. Drag to move or Ctrl-drag to duplicate.\n",
    "Press Esc to cancel a gesture.",
);
