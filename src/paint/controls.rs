//! Native controls for MESSAGES/USA/PBRUSH.DLG and TEXTDP.C.
use super::*;
use crate::notepad::dialogs::{Field, Position};
use std::cell::RefCell;

#[path = "dialog_view.rs"]
mod dialog_view;
#[path = "fonts.rs"]
mod fonts;

pub(super) struct TextStyle {
    font: Font,
    family: &'static str,
    points: i32,
    strikeout: bool,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub outline: bool,
    pub shadow: bool,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self {
            font: Font::System,
            family: "System",
            points: 12,
            strikeout: false,
            bold: false,
            italic: false,
            underline: false,
            outline: false,
            shadow: false,
        }
    }
}

impl TextStyle {
    pub fn regular(&self) -> bool {
        !(self.bold || self.italic || self.underline || self.shadow || self.outline)
    }
    pub fn toggle(&mut self, cmd: &str) {
        match cmd {
            "regular" => {
                *self = Self {
                    family: self.family,
                    points: self.points,
                    ..Self::default()
                }
            }
            "bold" => self.bold = !self.bold,
            "italic" => self.italic = !self.italic,
            "underline" => self.underline = !self.underline,
            "shadow" => {
                self.shadow = !self.shadow;
                self.outline = false;
            }
            "outline" => {
                self.outline = !self.outline;
                self.shadow = false;
            }
            _ => {}
        }
        self.select_strike();
    }
    pub fn caret(&self, origin: Pt, text: &str) -> Pt {
        let n = text.bytes().filter(|&b| b == b'\n').count() as i32;
        (
            origin.0 + self.width(text.rsplit('\n').next().unwrap_or("")),
            origin.1 + n * self.height(),
        )
    }
    /// TEXTDP.C MakeText constructs a mono glyph mask. Composite five
    /// diagonal passes for a shadow or the 3x3 outline before the ink.
    pub fn make_text(&self, c: &mut Canvas, origin: Pt, text: &str, fg: Color, bg: Color) {
        for (i, line) in text.split('\n').enumerate() {
            let (x, y) = (origin.0, origin.1 + i as i32 * self.height());
            if y >= c.h {
                break;
            }
            let width = self.width(line).min(c.w - x);
            if width <= 0 {
                continue;
            }
            let (h, source_h) = (self.height(), self.font.height());
            let source_w = self
                .font
                .width(line)
                .min((width * source_h + h - 1) / h)
                .max(1);
            let mut mask = Canvas::new(source_w, source_h);
            mask.text(0, 0, line, self.font, WHITE);
            if self.underline {
                mask.line(0, source_h - 2, source_w - 1, source_h - 2, WHITE);
            }
            if self.strikeout {
                mask.line(0, source_h / 2, source_w - 1, source_h / 2, WHITE);
            }
            let mut stamp = |dx: i32, dy: i32, color: Color| {
                for row in 0..h {
                    let shear = if self.italic && self.font != Font::Times15Italic {
                        (h - 1 - row) / 4
                    } else {
                        0
                    };
                    for col in 0..width {
                        let source = ((col * source_h / h).min(source_w - 1), row * source_h / h);
                        if raster::color_at(&mask, source) != BLACK {
                            c.pixel(x + col + dx + shear, y + row + dy, color);
                            if self.simulate_bold() {
                                c.pixel(x + col + dx + shear + 1, y + row + dy, color);
                            }
                        }
                    }
                }
            };
            if self.shadow {
                for i in 0..5 {
                    stamp(i - 3, 3 - i, bg);
                }
            } else if self.outline {
                for i in -1..=1 {
                    for j in -1..=1 {
                        stamp(i, j, bg);
                    }
                }
            }
            stamp(0, 0, fg);
        }
    }
}

const TIPS: [Tip; 6] = [
    Tip::Square,
    Tip::Round,
    Tip::Horizontal,
    Tip::Vertical,
    Tip::Slash,
    Tip::Backslash,
];

#[derive(Clone, Copy, PartialEq)]
enum Panel {
    Brush,
    Fonts,
    Attributes,
    Page,
    Colors(usize),
}

/// CLEARDLG.C keeps the last measurement choice across dialogs.
#[derive(Clone, Copy, Default, PartialEq)]
pub(super) enum Unit {
    #[default]
    Inches,
    Centimeters,
    Pels,
}

/// FIXEDPT.C StrToNum, for the nonnegative dimensions accepted by
/// Image Attributes and Page Setup. Keep at most two fractional digits.
pub(super) fn hundredths(value: &str) -> Option<i32> {
    let text = value.trim().replace(',', "");
    let (whole, frac) = text.split_once('.').unwrap_or((&text, ""));
    if text.is_empty()
        || !whole
            .bytes()
            .chain(frac.bytes())
            .all(|c| c.is_ascii_digit())
    {
        return None;
    }
    let integer = if whole.is_empty() {
        0i32
    } else {
        whole.parse::<i32>().ok()?
    };
    let mut digits = frac.bytes().map(|c| i32::from(c - b'0'));
    let fract = digits.next().unwrap_or(0) * 10 + digits.next().unwrap_or(0);
    integer.checked_mul(100)?.checked_add(fract)
}

/// FIXEDPT.C uses hundredths internally. Keep calculations integral so
/// switching units does not depend on the host's floating-point formatting.
impl Unit {
    fn format(self, pels: i32) -> String {
        if self == Unit::Pels {
            return if pels > 1000 {
                format!("{},{:03}", pels / 1000, pels % 1000)
            } else {
                pels.to_string()
            };
        }
        let inches = (pels * 100 + 48) / 96;
        let n = if self == Unit::Inches {
            inches
        } else {
            (inches * 254 + 50) / 100
        };
        format!("{}.{:02}", n / 100, n % 100)
    }
    fn pels(self, value: &str) -> Option<i32> {
        if self == Unit::Pels {
            return value.replace(',', "").parse().ok();
        }
        let n = i64::from(hundredths(value)?);
        let inches = if self == Unit::Inches {
            n
        } else {
            (n * 100 + 127) / 254
        };
        i32::try_from((inches * 96 + 50) / 100).ok()
    }
}

pub(super) struct Dialog {
    panel: Panel,
    title: &'static str,
    labels: &'static [&'static str],
    values: Vec<Field>,
    active: usize,
    error: Option<&'static str>,
    position: RefCell<Position>,
    pressed: Option<usize>,
    unit: Unit,
    mono: bool,
    focus_field: bool,
    drag_slider: Option<(usize, i32)>,
    font: fonts::FontControls,
}

fn edit(text: &str) -> Field {
    let mut field = Field::default();
    field.set_text(text);
    field
}

impl Dialog {
    fn base(
        panel: Panel,
        title: &'static str,
        labels: &'static [&'static str],
        numbers: &[i32],
    ) -> Self {
        Self {
            panel,
            title,
            labels,
            values: numbers.iter().map(|n| edit(&n.to_string())).collect(),
            active: 0,
            error: None,
            position: RefCell::default(),
            pressed: None,
            unit: Unit::default(),
            mono: false,
            focus_field: !matches!(panel, Panel::Colors(_)),
            drag_slider: None,
            font: fonts::FontControls::default(),
        }
    }
    pub fn brush(tip: Tip) -> Self {
        Self {
            active: TIPS.iter().position(|&t| t == tip).unwrap(),
            ..Self::base(Panel::Brush, "Brush Shapes", &[], &[])
        }
    }
    pub fn attributes(w: i32, h: i32, unit: Unit, mono: bool) -> Self {
        Self {
            values: vec![edit(&unit.format(w)), edit(&unit.format(h))],
            unit,
            mono,
            ..Self::base(
                Panel::Attributes,
                "Image Attributes",
                &["&Width:", "&Height:"],
                &[],
            )
        }
    }
    pub fn page(fields: &[String; 6]) -> Self {
        Self {
            values: fields.iter().map(|s| edit(s)).collect(),
            ..Self::base(
                Panel::Page,
                "Page Setup",
                &[
                    "&Top:", "&Bottom:", "&Left:", "&Right:", "&Header:", "&Footer:",
                ],
                &[],
            )
        }
    }
    pub fn cursor(&self, x: i32, y: i32) -> Cursor {
        let frame = self.position.borrow().rect();
        if (0..self.values.len()).any(|i| self.field(frame, i).contains(x, y)) {
            Cursor::Text
        } else {
            Cursor::Arrow
        }
    }
    fn focus(&mut self, i: usize) {
        self.active = i;
        self.focus_field = true;
        if let Some(field) = self.values.get_mut(i) {
            field.select_all();
        }
    }
    fn edit_event(&mut self, e: &Event, frame: Rect, now: u64) -> Action {
        let text = (self.panel == Panel::Page && self.active >= 4)
            || (self.panel == Panel::Fonts && self.active < 2);
        let color = self.color_open();
        let rect = self.field(frame, self.active);
        let limit = if text {
            79
        } else if color {
            3
        } else {
            7
        };
        let allow_decimal = !color && self.unit != Unit::Pels;
        let Some(field) = self.values.get_mut(self.active) else {
            return Action::None;
        };
        let filtered;
        let event = match e {
            Event::Text(s) | Event::Paste(s) if !text => {
                filtered = Event::Text(
                    s.chars()
                        .filter(|c| c.is_ascii_digit() || (allow_decimal && *c == '.'))
                        .collect(),
                );
                &filtered
            }
            _ => e,
        };
        let action = field.event(event, rect, limit, now);
        if color && field.text().parse::<i32>().unwrap_or_default() > 255 {
            field.set_text("255");
        }
        if matches!(e, Event::Key(..) | Event::Text(..) | Event::Paste(..)) {
            self.error = None;
            self.focus_field = true;
        }
        action
    }
    pub fn color_open(&self) -> bool {
        matches!(self.panel, Panel::Colors(_))
    }
    fn radio_select(&mut self, i: usize) {
        if i < 3 {
            let unit = [Unit::Inches, Unit::Centimeters, Unit::Pels][i];
            if unit != self.unit {
                for value in &mut self.values {
                    value.set_text(
                        &unit.format(self.unit.pels(value.text()).unwrap_or(0).clamp(0, 9999)),
                    );
                }
                self.unit = unit;
            }
        } else {
            self.mono = i == 3;
        }
        self.focus_field = false;
    }
    pub fn color(index: usize, c: Color) -> Self {
        Self::base(
            Panel::Colors(index),
            "Edit Colors",
            &["&Red", "&Green", "&Blue"],
            &[(c >> 16) as i32, ((c >> 8) & 255) as i32, (c & 255) as i32],
        )
    }
    fn len(&self) -> usize {
        if self.panel == Panel::Brush {
            6
        } else {
            self.labels.len()
        }
    }
    fn number(&self, i: usize) -> i32 {
        self.values[i].text().parse().unwrap_or(-1)
    }
    fn rgb(&self) -> Color {
        (0..3).fold(0, |result, i| {
            result * 256 + self.number(i).clamp(0, 255) as Color
        })
    }
    fn accept(&self, p: &mut Paint) -> Result<(), &'static str> {
        match self.panel {
            Panel::Brush => {
                p.tip = TIPS[self.active];
                p.tool = Tool::Brush;
            }
            Panel::Fonts => {
                let mut style = self.chosen_font()?;
                style.shadow = p.style.shadow;
                style.outline = p.style.outline;
                p.style = style;
                p.refresh_text();
            }
            Panel::Colors(index) => {
                if (0..3).any(|i| !(0..=255).contains(&self.number(i))) {
                    return Err("Enter color values from 0 through 255.");
                }
                let old = p.palette[index];
                p.palette[index] = self.rgb();
                if p.bg == old {
                    p.bg = self.rgb();
                }
                if p.fg == old || p.bg != self.rgb() {
                    p.fg = self.rgb();
                }
                p.refresh_text();
            }
            Panel::Page => {
                // PRINTDLG.C PageSetDlg validates all four fields first.
                let settings = std::array::from_fn(|i| self.values[i].text().to_owned());
                print::compute_print_rect(&settings)?;
                p.page_setup = settings;
            }
            Panel::Attributes => {
                let w = self.unit.pels(self.values[0].text()).unwrap_or(0);
                let h = self.unit.pels(self.values[1].text()).unwrap_or(0);
                if !document::acceptable(w, h) {
                    return Err("Use 1 to 8192 pels and at most 12 megapixels.");
                }
                p.attr_unit = self.unit;
                let old = &p.doc.page;
                let mut next = blank(w, h, p.bg);
                next.blit(0, 0, old.w, old.h, &old.pixels);
                p.doc.begin();
                p.doc.page = next;
                p.doc.mono = self.mono;
                p.select_palette_mode();
                p.clear_transient();
                p.scroll = (0, 0);
                p.doc.commit();
            }
        }
        Ok(())
    }
}

impl Paint {
    pub(super) fn dialog_event(&mut self, e: Event, w: i32, h: i32) -> Action {
        let mut dlg = self.dialog.take().unwrap();
        let position = dlg.position.get_mut();
        if position.drag(&e) {
            self.dialog = Some(dlg);
            return Action::None;
        }
        let mut frame = position.rect();
        if frame.is_empty() {
            let (dw, dh) = dlg.size();
            frame = Rect::new((w - dw) / 2, (h - dh) / 2, dw, dh);
        }
        if dlg.panel == Panel::Fonts && dlg.font_event(&e, frame) {
            self.dialog = Some(dlg);
            return Action::None;
        }
        let mut button = None;
        let mut action = Action::None;
        match e {
            Event::Key(Key::Escape, _) => return Action::None,
            Event::Key(Key::Char('w'), m) if m.cmd => return Action::None,
            Event::Key(Key::F(4), m) if m.alt => return Action::None,
            Event::Key(Key::Enter, _) => button = Some(0),
            Event::Key(Key::Char(ch), m) if m.alt => match ch.to_ascii_lowercase() {
                'e' if dlg.color_open() => button = Some(2),
                'd' if dlg.panel == Panel::Attributes => button = Some(2),
                'u' if dlg.panel == Panel::Attributes => {
                    dlg.radio_select((dlg.unit as usize + 1) % 3)
                }
                'o' if dlg.panel == Panel::Attributes => {
                    dlg.radio_select(if dlg.mono { 4 } else { 3 })
                }
                _ => {
                    if let Some(i) = dlg
                        .labels
                        .iter()
                        .position(|s| s.to_ascii_lowercase().contains(&format!("&{ch}")))
                    {
                        dlg.focus(i);
                    }
                }
            },
            Event::Key(key @ (Key::Left | Key::Up | Key::Right | Key::Down | Key::Tab), mods)
                if !matches!(key, Key::Left | Key::Right) || dlg.values.is_empty() =>
            {
                let prev = matches!(key, Key::Left | Key::Up) || key == Key::Tab && mods.shift;
                dlg.focus((dlg.active + if prev { dlg.len() - 1 } else { 1 }) % dlg.len());
            }
            Event::Key(..) | Event::Text(_) | Event::Paste(_) if !dlg.values.is_empty() => {
                action = dlg.edit_event(&e, frame, self.now);
            }
            Event::Down(x, y, Mouse::Left, _, n) => {
                dlg.error = None;
                if n >= 2 && Rect::new(frame.x + 6, frame.y + 5, 18, 18).contains(x, y) {
                    return Action::None;
                }
                dlg.pressed =
                    (0..dlg.button_count()).find(|&i| dlg.button(frame, i).contains(x, y));
                if let Some(i) = (0..dlg.len()).find(|&i| dlg.field(frame, i).contains(x, y)) {
                    if dlg.focus_field && dlg.active == i && !dlg.values.is_empty() {
                        action = dlg.edit_event(&e, frame, self.now);
                    } else {
                        dlg.focus(i);
                    }
                    if n >= 2 && dlg.values.is_empty() {
                        button = Some(0);
                    }
                }
                if dlg.panel == Panel::Attributes {
                    if let Some(i) = (0..5).find(|&i| Dialog::radio(frame, i).contains(x, y)) {
                        dlg.radio_select(i);
                    }
                } else if dlg.color_open() {
                    // COLORDLG.C WM_HSCROLL increments by 1 or 10 and clips to a byte.
                    for i in 0..3 {
                        let bar = dlg.slider(frame, i);
                        if bar.rect.contains(x, y) {
                            dlg.focus_field = false;
                            let delta = match bar.hit(bar.along(x, y)) {
                                Part::Previous => -1,
                                Part::Next => 1,
                                Part::PageBack => -10,
                                Part::PageForward => 10,
                                Part::Thumb(grab) => {
                                    dlg.drag_slider = Some((i, grab));
                                    0
                                }
                            };
                            dlg.values[i]
                                .set_text(&(bar.position as i32 + delta).clamp(0, 255).to_string());
                        }
                    }
                }
            }
            Event::Move(x, y, _) => {
                if let Some((i, grab)) = dlg.drag_slider {
                    let bar = dlg.slider(frame, i);
                    dlg.values[i].set_text(&bar.drag(bar.along(x, y), grab).to_string());
                } else if dlg.focus_field && !dlg.values.is_empty() {
                    action = dlg.edit_event(&e, frame, self.now);
                }
            }
            Event::Up(x, y, Mouse::Left, _) => {
                if !dlg.values.is_empty() {
                    action = dlg.edit_event(&e, frame, self.now);
                }
                dlg.drag_slider = None;
                button = dlg
                    .pressed
                    .take()
                    .filter(|&i| dlg.button(frame, i).contains(x, y));
            }
            Event::Blur => {
                dlg.drag_slider = None;
                dlg.pressed = None;
            }
            _ => {}
        }
        if button == Some(1) {
            return Action::None;
        }
        if button == Some(2) {
            match dlg.panel {
                Panel::Colors(i) => {
                    let color = if self.doc.mono {
                        mono_palette()[i]
                    } else {
                        COLORS[i]
                    };
                    dlg.values = Dialog::color(i, color).values;
                }
                Panel::Attributes => {
                    dlg.values = vec![edit(&dlg.unit.format(640)), edit(&dlg.unit.format(480))];
                    dlg.mono = false;
                }
                _ => {}
            }
            dlg.error = None;
        }
        if button == Some(0) {
            match dlg.accept(self) {
                Ok(()) => return Action::None,
                Err(error) => dlg.error = Some(error),
            }
        }
        self.dialog = Some(dlg);
        action
    }
}
