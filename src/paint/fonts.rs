//! APPS/PBRUSH/MESSAGES/USA/NEWDLG.DLG DLG_FONT, MENUCMD.C FONTS
//! and SDK/COMMDLG/FONT.C. Paintbrush supplies its own dialog template
//! with the color combobox outside the client and a live sample.
use super::dialog_view::{dlu, group};
use super::*;
use crate::notepad::{dialogs, scroll::Bar};

const FACES: &[&str] = &[
    "Arial",
    "Courier",
    "Courier New",
    "Fixedsys",
    "Modern",
    "MS Sans Serif",
    "MS Serif",
    "Roman",
    "Script",
    "Small Fonts",
    "Symbol",
    "System",
    "Terminal",
    "Times New Roman",
    "Wingdings",
];
const STYLES: &[&str] = &["Regular", "Bold", "Italic", "Bold Italic"];
const SIZES: &[&str] = &[
    "8", "9", "10", "11", "12", "14", "16", "18", "20", "22", "24", "26", "28", "36", "48", "72",
];

#[derive(Default)]
pub(super) struct FontControls {
    scroll: [usize; 3],
    drag: Option<(usize, i32)>,
    underline: bool,
    strikeout: bool,
    ink: Color,
}

fn scalable(name: &str) -> bool {
    matches!(
        name,
        "Arial" | "Courier New" | "Symbol" | "Times New Roman" | "Wingdings"
    )
}

impl TextStyle {
    fn face(&self) -> &'static str {
        self.family
    }

    pub(super) fn select_strike(&mut self) {
        self.font = match self.family {
            "System" => Font::System,
            "Arial" => match (self.points, self.bold) {
                (0..=8, false) => Font::Arial,
                (0..=8, true) => Font::ArialBold,
                (9..=10, false) => Font::Arial13,
                (9..=10, true) => Font::Arial13Bold,
                (11, true) => Font::Arial15Bold,
                (12, true) => Font::Arial16Bold,
                (0..=14, _) => Font::Arial19,
                (15, _) => Font::Arial20,
                (16..=18, _) => Font::Arial21,
                (19..=20, _) => Font::Arial27,
                _ => Font::Arial28,
            },
            "MS Sans Serif" | "Small Fonts" | "Modern" => match (self.points, self.bold) {
                (_, true) => Font::NormalBold,
                (0..=8, false) => Font::Normal,
                _ => Font::Sans10,
            },
            "Fixedsys" | "Terminal" | "Courier" => Font::Fixed,
            "Courier New" => Font::CourierNew,
            "Symbol" => Font::Symbol,
            "Wingdings" => Font::Wingdings,
            "Times New Roman" => match self.points {
                0..=8 => Font::Times,
                9..=10 => Font::Times13,
                _ if self.italic => Font::Times15Italic,
                _ => Font::Times15,
            },
            _ => Font::Serif,
        };
    }

    /// The VGA printer-independent font height excludes internal leading.
    /// Use a native strike when present, otherwise scale its integer mask.
    pub(in crate::paint) fn height(&self) -> i32 {
        if matches!(self.family, "System" | "Fixedsys" | "Terminal") {
            return self.font.height();
        }
        let pixels = (self.points * 4 + 1) / 3;
        let em = self.font.height() - self.font.internal_leading();
        ((pixels * self.font.height() + em / 2) / em).max(1)
    }
    pub(super) fn width(&self, text: &str) -> i32 {
        (self.font.width(text) * self.height() + self.font.height() / 2) / self.font.height()
    }
    pub(super) fn simulate_bold(&self) -> bool {
        self.bold
            && !matches!(
                self.font,
                Font::System
                    | Font::NormalBold
                    | Font::ArialBold
                    | Font::Arial13Bold
                    | Font::Arial15Bold
                    | Font::Arial16Bold
            )
    }
}

fn list(frame: Rect, i: usize) -> Rect {
    Rect::new(
        frame.x + [24, 202, 326][i],
        frame.y + 64,
        [157, 104, 48][i],
        67,
    )
}
fn effect(frame: Rect, i: usize) -> Rect {
    dlu(frame, 10, [82, 94][i], 51, 10)
}

impl Dialog {
    pub(in crate::paint) fn fonts(style: &TextStyle, ink: Color) -> Self {
        let face = style.face();
        let weight = usize::from(style.bold || face == "System");
        let name = STYLES[weight + 2 * usize::from(style.italic)];
        let mut dlg = Self {
            font: FontControls {
                underline: style.underline,
                strikeout: style.strikeout,
                ink,
                ..Default::default()
            },
            values: vec![edit(face), edit(name), edit(&style.points.to_string())],
            ..Self::base(
                Panel::Fonts,
                "Font",
                &["&Font:", "Font St&yle:", "&Size:"],
                &[],
            )
        };
        for i in 0..3 {
            dlg.font.scroll[i] = dlg
                .font_index(i)
                .unwrap_or(0)
                .min(dlg.choices(i).len().saturating_sub(5));
        }
        dlg
    }
    fn choices(&self, i: usize) -> &'static [&'static str] {
        let family = self.values[0].text();
        match i {
            0 => FACES,
            1 if family == "System" => &["Bold", "Bold Italic"],
            1 => STYLES,
            _ => match family {
                "System" => &["10"],
                "Terminal" => &["6", "8", "10", "12"],
                "Fixedsys" => &["9"],
                "MS Sans Serif" | "MS Serif" => &["8", "10", "12", "14", "18", "24"],
                _ => SIZES,
            },
        }
    }
    fn font_index(&self, i: usize) -> Option<usize> {
        self.choices(i)
            .iter()
            .position(|s| s.eq_ignore_ascii_case(self.values[i].text().trim()))
    }
    fn font_select(&mut self, i: usize, index: usize) {
        let Some(&choice) = self.choices(i).get(index) else {
            return;
        };
        self.values[i].set_text(choice);
        self.focus(i);
        self.error = None;
        self.font.scroll[i] = self.font.scroll[i].min(index).max(index.saturating_sub(4));
        if i == 0 {
            if self.font_index(1).is_none() {
                let choice = self.choices(1)[0];
                self.values[1].set_text(choice);
            }
            self.font.scroll[2] = self.font_index(2).unwrap_or(0).saturating_sub(4);
        }
    }
    fn font_bar(&self, r: Rect, i: usize) -> Option<Bar> {
        let count = self.choices(i).len();
        let b = list(r, i);
        (count > 5).then(|| Bar {
            rect: Rect::new(b.right() - 17, b.y, 17, b.h),
            vertical: true,
            position: self.font.scroll[i].min(count - 5),
            max: count - 5,
        })
    }
    pub(super) fn chosen_font(&self) -> Result<TextStyle, &'static str> {
        let family = FACES[self.font_index(0).ok_or("Select a font from the list.")?];
        let style = self.choices(1)[self
            .font_index(1)
            .ok_or("Select an available font style.")?];
        let points = self.values[2]
            .text()
            .trim()
            .parse::<i32>()
            .ok()
            .filter(|v| (1..=127).contains(v))
            .ok_or("Select a size from 1 to 127 points.")?;
        let mut style = TextStyle {
            family,
            points,
            bold: style.contains("Bold"),
            italic: style.contains("Italic"),
            underline: self.font.underline,
            strikeout: self.font.strikeout,
            ..TextStyle::default()
        };
        style.select_strike();
        Ok(style)
    }
    pub(super) fn font_event(&mut self, e: &Event, r: Rect) -> bool {
        match *e {
            Event::Down(x, y, Mouse::Left, _, _) => {
                for i in 0..3 {
                    let b = list(r, i);
                    if !b.contains(x, y) {
                        continue;
                    }
                    if let Some(bar) = self.font_bar(r, i).filter(|bar| bar.rect.contains(x, y)) {
                        let delta = match bar.hit(bar.along(x, y)) {
                            Part::Previous => -1,
                            Part::Next => 1,
                            Part::PageBack => -5,
                            Part::PageForward => 5,
                            Part::Thumb(grab) => {
                                self.font.drag = Some((i, grab));
                                0
                            }
                        };
                        self.font.scroll[i] =
                            bar.position.saturating_add_signed(delta).min(bar.max);
                    } else if y > b.y && y < b.bottom() - 1 {
                        self.font_select(i, self.font.scroll[i] + ((y - b.y - 1) / 13) as usize);
                    }
                    return true;
                }
                if effect(r, 0).contains(x, y) {
                    self.font.strikeout ^= true;
                    return true;
                }
                if effect(r, 1).contains(x, y) {
                    self.font.underline ^= true;
                    return true;
                }
            }
            Event::Key(Key::Char('k'), m) if m.alt => {
                self.font.strikeout ^= true;
                return true;
            }
            Event::Key(Key::Char('u'), m) if m.alt => {
                self.font.underline ^= true;
                return true;
            }
            Event::Key(k @ (Key::Up | Key::Down | Key::PageUp | Key::PageDown), _) => {
                let delta = match k {
                    Key::Up => -1,
                    Key::Down => 1,
                    Key::PageUp => -5,
                    _ => 5,
                };
                let i = self.active;
                let index = self
                    .font_index(i)
                    .unwrap_or(0)
                    .saturating_add_signed(delta)
                    .min(self.choices(i).len() - 1);
                self.font_select(i, index);
                return true;
            }
            Event::Scroll(x, y, _, dy, _) => {
                for i in 0..3 {
                    if let Some(bar) = self.font_bar(r, i).filter(|_| list(r, i).contains(x, y)) {
                        self.font.scroll[i] = bar
                            .position
                            .saturating_add_signed(-(dy as isize))
                            .min(bar.max);
                        return true;
                    }
                }
            }
            Event::Move(x, y, _) => {
                if let Some((i, grab)) = self.font.drag
                    && let Some(bar) = self.font_bar(r, i)
                {
                    self.font.scroll[i] = bar.drag(bar.along(x, y), grab);
                    return true;
                }
            }
            Event::Up(..) | Event::Blur => self.font.drag = None,
            _ => {}
        }
        false
    }

    pub(super) fn font_lists(&self, c: &mut Canvas, r: Rect) {
        for i in 0..3 {
            let b = list(r, i);
            let bar = self.font_bar(r, i);
            let width = b.w - if bar.is_some() { 18 } else { 2 };
            c.frame(b, BLACK);
            c.push_clip(Rect::new(b.x + 1, b.y + 1, width, b.h - 2));
            let start = self.font.scroll[i];
            for (index, &name) in self.choices(i).iter().enumerate().skip(start).take(5) {
                let y = b.y + 1 + 13 * (index - start) as i32;
                let selected = self.font_index(i) == Some(index);
                if selected {
                    c.fill(Rect::new(b.x + 1, y, width, 13), NAVY);
                }
                if i == 0 && scalable(name) {
                    crate::write::tt_symbol(c, b.x + 1, y, selected);
                }
                c.text(
                    b.x + [21, 3, 2][i],
                    y,
                    name,
                    dialogs::LABEL,
                    if selected { WHITE } else { BLACK },
                );
            }
            c.pop_clip();
            if let Some(bar) = bar {
                bar.draw(c, None);
            }
        }
        group(c, dlu(r, 6, 72, 84, 49), "Effects");
        for (i, (label, checked)) in [
            ("Stri&keout", self.font.strikeout),
            ("&Underline", self.font.underline),
        ]
        .into_iter()
        .enumerate()
        {
            let b = effect(r, i);
            let y = b.y + (b.h - 13) / 2;
            c.frame(Rect::new(b.x, y, 13, 13), BLACK);
            if checked {
                c.line(b.x + 2, y + 2, b.x + 10, y + 10, BLACK);
                c.line(b.x + 10, y + 2, b.x + 2, y + 10, BLACK);
            }
            dialogs::label(c, b.x + 18, y + 1, label);
        }
        group(c, dlu(r, 98, 72, 160, 49), "Sample");
        if let Ok(style) = self.chosen_font() {
            let sample = dlu(r, 104, 81, 149, 37);
            let text = "AaBbYyZz";
            let x = sample.x + (sample.w - style.width(text)) / 2;
            let y = sample.y + (sample.h - style.height()) / 2;
            c.push_clip(sample);
            style.make_text(c, (x, y), text, vga(self.font.ink), WHITE);
            c.pop_clip();
        }
    }
}
