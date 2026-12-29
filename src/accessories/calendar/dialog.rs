//! CALCMD2.C FnDate, FnMark, FnControls, FnSpecialTime and FnDaySettings.
//! CALREM.C FnRemove/GetRangeOfDates. Dialog settings are staged until
//! successful validation. USER's standard edit fields and movable modal
//! frames are shared with the Notepad and common file dialogs.
use super::{Calendar, file::*};
use crate::{
    api::{Action, Cursor, Event, Key, Mouse},
    gdi::*,
    notepad::dialogs::{self, Field, Position},
};
use time::{Date, Month};

mod resources;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum DialogKind {
    Date,
    Mark,
    Remove,
    Special,
    Alarm,
    Settings,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Control {
    Label,
    Edit(usize),
    Mark(u16),
    Sound,
    Interval(u16),
    AmPm(bool),
    Hour(bool),
    Accept,
    Insert,
    Delete,
    Cancel,
}
use Control::*;

impl Control {
    fn button(self) -> bool {
        matches!(self, Accept | Insert | Delete | Cancel)
    }
    fn radio(self) -> bool {
        matches!(self, Interval(_) | AmPm(_) | Hour(_))
    }
}

struct Item(Control, &'static str, [i32; 4]);
struct Form {
    title: &'static str,
    units: [i32; 4],
    items: &'static [Item],
}

fn dx(units: i32) -> i32 {
    (units * 7 + 2) / 4
}
fn dy(units: i32) -> i32 {
    (units * 13 + 4) / 8
}

impl Item {
    fn rect(&self, r: Rect) -> Rect {
        let [x, y, w, h] = self.2;
        Rect::new(r.x + 5 + dx(x), r.y + 24 + dy(y), dx(w), dy(h))
    }
}

pub(super) struct Dialog {
    kind: DialogKind,
    form: &'static Form,
    position: Position,
    fields: [Field; 2],
    focus: Control,
    pressed: Option<Control>,
    interval: u16,
    hour24: bool,
    afternoon: bool,
    marks: u16,
    sound: bool,
    ticks: u64,
}

pub(super) enum Response {
    Continue(Action),
    Cancel,
    Submit { delete: bool },
}

// CAL2.C FD3FromDateSz and COMMON/DATEIN.C ParseDateString. Preserve
// 80..99 for 1980..1999. The Mac port also accepts 00..79 for 2000..2079
// so the two-digit year emitted by Remove on current dates is valid.
fn parse_date(value: &str) -> Option<Date> {
    let mut parts = value.trim().split(['/', '-']);
    let month = Month::try_from(parts.next()?.parse::<u8>().ok()?).ok()?;
    let day = parts.next()?.parse().ok()?;
    let mut year = parts.next()?.parse::<i32>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    if (0..100).contains(&year) {
        year += if year < 80 { 2000 } else { 1900 };
    }
    Date::from_calendar_date(year, month, day)
        .ok()
        .filter(|d| (EPOCH..=LAST).contains(d))
}

// CAL2.C FGetTmFromTimeSz accepts [h]h[:mm][a|am|p|pm]. The Special
// Time radio group overrides the AM/PM suffix in twelve-hour mode.
fn parse_time(value: &str, radio: Option<bool>) -> Option<u16> {
    let input = value.trim().to_ascii_lowercase();
    let split = input.find(['a', 'p']).unwrap_or(input.len());
    let suffix = match &input[split..] {
        "" => None,
        "a" | "am" => Some(false),
        "p" | "pm" => Some(true),
        _ => return None,
    };
    let digits = input[..split].trim_end();
    let (hour, minute) = digits.split_once(':').unwrap_or((digits, "00"));
    if hour.len() > 2
        || minute.len() != 2
        || !hour
            .bytes()
            .chain(minute.bytes())
            .all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let hour: u16 = hour.parse().ok()?;
    let minute: u16 = minute.parse().ok()?;
    if hour >= 24
        || minute >= 60
        || (hour == 0 && suffix == Some(true))
        || (hour > 12 && suffix == Some(false))
    {
        return None;
    }
    let h = match radio.or(suffix) {
        Some(pm) => hour % 12 + u16::from(pm) * 12,
        None => hour,
    };
    Some(h * 60 + minute)
}

impl Dialog {
    pub(super) fn new(kind: DialogKind, app: &Calendar) -> Self {
        let form = resources::form(kind);
        let [x, y, w, h] = form.units;
        let mut position = Position::default();
        // The owner client starts 24 pixels below the resource's vertical
        // origin. VGA aligns top-level dialogs to eight-pixel boundaries.
        position.open(Rect::new(
            (x * 7 / 4 / 8) * 8,
            dy(y) - 24,
            dx(w) + 10,
            dy(h) + 29,
        ));
        let mut fields = [Field::default(), Field::default()];
        let focus = match kind {
            DialogKind::Mark => Mark(MARK_BOX),
            DialogKind::Settings => {
                let start = app.book.start;
                let (h, suffix) = if app.book.hour24 {
                    (start / 60, "")
                } else {
                    (
                        (start / 60 + 11) % 12 + 1,
                        if start < 720 { " AM" } else { " PM" },
                    )
                };
                fields[0].set_text(&format!("{h:2}:{:02}{suffix}", start % 60));
                Interval(app.book.interval)
            }
            DialogKind::Special => {
                if !app.time.is_multiple_of(app.book.interval) {
                    let hour = if app.book.hour24 {
                        app.time / 60
                    } else {
                        (app.time / 60 + 11) % 12 + 1
                    };
                    fields[0].set_text(&format!("{hour:2}:{:02}", app.time % 60));
                }
                Edit(0)
            }
            DialogKind::Remove => {
                let d = app.date;
                let year = if d.year() >= 2080 {
                    d.year()
                } else {
                    d.year() % 100
                };
                fields[0].set_text(&format!("{:02}/{:02}/{year:02}", d.month() as u8, d.day()));
                Edit(0)
            }
            DialogKind::Alarm => {
                fields[0].set_text(&app.book.early.to_string());
                Edit(0)
            }
            DialogKind::Date => Edit(0),
        };
        Self {
            kind,
            form,
            position,
            fields,
            focus,
            pressed: None,
            interval: app.book.interval,
            hour24: app.book.hour24,
            afternoon: app.time >= 720,
            marks: app.book.days.get(&app.date).map_or(0, |day| day.marks),
            sound: app.book.sound,
            ticks: 0,
        }
    }

    fn checked(&self, id: Control) -> bool {
        match id {
            Mark(mask) => self.marks & mask != 0,
            Interval(n) => self.interval == n,
            Hour(military) => self.hour24 == military,
            AmPm(pm) => self.afternoon == pm && !self.hour24,
            Sound => self.sound,
            _ => false,
        }
    }

    fn enabled(&self, id: Control) -> bool {
        match id {
            Label => false,
            AmPm(_) => !self.hour24,
            Insert | Delete => !self.fields[0].text().is_empty(),
            _ => true,
        }
    }

    fn tab_stop(&self, id: Control) -> bool {
        self.enabled(id) && (!id.radio() || self.checked(id))
    }

    fn hit(&self, x: i32, y: i32) -> Option<Control> {
        self.form
            .items
            .iter()
            .find(|item| self.enabled(item.0) && item.rect(self.position.rect()).contains(x, y))
            .map(|item| item.0)
    }

    pub(super) fn cursor(&self, x: i32, y: i32) -> Cursor {
        if matches!(self.hit(x, y), Some(Edit(_))) {
            Cursor::Text
        } else {
            Cursor::Arrow
        }
    }

    fn select(&mut self, id: Control) {
        self.focus = id;
        if let Edit(i) = id {
            self.fields[i].select_all();
        }
    }

    fn activate(&mut self, id: Control) -> Response {
        if self.enabled(id) {
            self.select(id);
            match id {
                Accept | Insert | Delete => {
                    return Response::Submit {
                        delete: id == Delete,
                    };
                }
                Cancel => return Response::Cancel,
                Mark(mask) => self.marks ^= mask,
                Interval(n) => self.interval = n,
                Hour(military) => self.hour24 = military,
                AmPm(pm) => self.afternoon = pm,
                Sound => self.sound = !self.sound,
                _ => {}
            }
        }
        Response::Continue(Action::None)
    }

    pub(super) fn event(&mut self, event: Event) -> Response {
        let pending = Response::Continue(Action::None);
        if self.position.drag(&event) {
            return pending;
        }
        let items = self.form.items;
        match event {
            Event::Tick(now) => self.ticks = now,
            Event::Key(Key::Escape, _) => return Response::Cancel,
            Event::Key(Key::Enter, _) => {
                let id = if self.focus.button() {
                    self.focus
                } else if self.kind == DialogKind::Special {
                    Insert
                } else {
                    Accept
                };
                return self.activate(id);
            }
            Event::Key(Key::Tab, m) => {
                let n = items.len();
                let here = items
                    .iter()
                    .position(|item| item.0 == self.focus)
                    .unwrap_or(0);
                for step in 1..=n {
                    let i = if m.shift {
                        here + n - step
                    } else {
                        here + step
                    };
                    let id = items[i % n].0;
                    if self.tab_stop(id) {
                        self.select(id);
                        break;
                    }
                }
                return pending;
            }
            Event::Key(Key::Space, _) if !matches!(self.focus, Edit(_)) => {
                return self.activate(self.focus);
            }
            Event::Key(Key::Char(key), m) if m.alt => {
                for (i, item) in items.iter().enumerate() {
                    if let Some((_, suffix)) = item.1.split_once('&')
                        && suffix
                            .chars()
                            .next()
                            .is_some_and(|c| c.eq_ignore_ascii_case(&key))
                    {
                        if item.0 == Label {
                            if let Some(next) = items[i + 1..].iter().find(|x| self.tab_stop(x.0)) {
                                self.select(next.0);
                            }
                            return pending;
                        }
                        return self.activate(item.0);
                    }
                }
                return pending;
            }
            Event::Key(k @ (Key::Left | Key::Up | Key::Right | Key::Down), _)
                if self.focus.radio() =>
            {
                let id = match self.focus {
                    Interval(n) => {
                        let index = [15, 30, 60].iter().position(|&v| v == n).unwrap();
                        let delta = if matches!(k, Key::Left | Key::Up) {
                            2
                        } else {
                            1
                        };
                        Interval([15, 30, 60][(index + delta) % 3])
                    }
                    Hour(value) => Hour(!value),
                    AmPm(value) => AmPm(!value),
                    _ => unreachable!(),
                };
                return self.activate(id);
            }
            Event::Down(x, y, Mouse::Left, _, clicks) => {
                let r = self.position.rect();
                if clicks > 1 && Rect::new(r.x + 5, r.y + 5, 19, 18).contains(x, y) {
                    return Response::Cancel;
                }
                let Some(id) = self.hit(x, y) else {
                    return pending;
                };
                self.focus = id;
                if !matches!(id, Edit(_)) {
                    self.pressed = Some(id);
                    return pending;
                }
            }
            Event::Up(x, y, Mouse::Left, _) => {
                if let Some(id) = self.pressed.take()
                    && Some(id) == self.hit(x, y)
                {
                    return self.activate(id);
                }
            }
            Event::Blur => self.pressed = None,
            _ => {}
        }
        if let Edit(i) = self.focus {
            let item = items.iter().find(|item| item.0 == self.focus).unwrap();
            let limit = if self.kind == DialogKind::Alarm {
                2
            } else {
                12
            };
            return Response::Continue(self.fields[i].event(
                &event,
                item.rect(self.position.rect()),
                limit,
                self.ticks,
            ));
        }
        pending
    }

    pub(super) fn draw(&self, c: &mut Canvas, r: Rect, now: u64) {
        let area = self.position.place(c, r);
        dialogs::frame(c, area, self.form.title, true);
        for item in self.form.items {
            let Item(id, text, _) = *item;
            let rect = item.rect(area);
            let focused = id == self.focus;
            let enabled = self.enabled(id);
            match id {
                Label => dialogs::label(c, rect.x, rect.y, text),
                Edit(i) => self.fields[i].draw(c, rect, focused, now),
                _ if id.button() => {
                    let default = if self.focus.button() {
                        focused
                    } else {
                        matches!(id, Accept | Insert)
                    };
                    c.button_with(
                        rect,
                        text,
                        ButtonStyle {
                            default: default && enabled,
                            pressed: self.pressed == Some(id),
                            disabled: !enabled,
                            focused,
                            ..Default::default()
                        },
                    );
                }
                _ => {
                    let selected = self.checked(id);
                    let y = rect.y + (rect.h - 13) / 2;
                    let color = if enabled { BLACK } else { DARK };
                    if id.radio() {
                        draw_radio(c, rect.x, y, selected, color);
                    } else {
                        c.frame(Rect::new(rect.x, y, 13, 13), color);
                        if selected {
                            c.line(rect.x + 1, y + 1, rect.x + 11, y + 11, color);
                            c.line(rect.x + 1, y + 11, rect.x + 11, y + 1, color);
                        }
                    }
                    let x = rect.x + 18;
                    let y = y + 1;
                    c.label(x, y, text, dialogs::LABEL, color);
                    if focused {
                        let width = dialogs::LABEL.width(&text.replace('&', ""));
                        c.focus_rect_from(Rect::new(x - 2, y - 1, width + 4, 16), rect.x, rect.y);
                    }
                }
            }
        }
    }

    pub(super) fn commit(&mut self, app: &mut Calendar, delete: bool) -> Result<(), String> {
        let value = self.fields[0].text().trim();
        match self.kind {
            DialogKind::Date => {
                let date =
                    parse_date(value).ok_or("Enter a date between 1/1/1980 and 12/31/2099.")?;
                app.select(date);
            }
            DialogKind::Remove => {
                // CALREM.C Remove drops every descriptor, including marks,
                // notes and alarms, within the inclusive validated range.
                let from = parse_date(value).ok_or("Enter a valid starting date.")?;
                let end = self.fields[1].text().trim();
                let to = if end.is_empty() {
                    from
                } else {
                    parse_date(end).ok_or("Enter a valid ending date.")?
                };
                if to < from {
                    return Err("The ending date precedes the starting date.".into());
                }
                let old = app.book.days.len();
                app.book.days.retain(|date, _| !(from..=to).contains(date));
                app.dirty |= old != app.book.days.len();
                app.select(app.date);
            }
            DialogKind::Alarm => {
                let minutes = value
                    .parse::<u16>()
                    .ok()
                    .filter(|n| *n <= 10)
                    .ok_or("Enter an early ring value from 0 to 10.")?;
                app.dirty |= app.book.sound != self.sound || app.book.early != minutes;
                app.book.early = minutes;
                app.book.sound = self.sound;
                app.last_check = None;
            }
            DialogKind::Settings => {
                let start = parse_time(value, None).ok_or("Enter a valid starting time.")?;
                app.dirty |= (app.book.interval, app.book.hour24, app.book.start)
                    != (self.interval, self.hour24, start);
                app.book.interval = self.interval;
                app.book.hour24 = self.hour24;
                app.book.start = start;
                app.select(app.date);
            }
            DialogKind::Mark => {
                let mut day = app.book.days.get(&app.date).cloned().unwrap_or_default();
                day.marks = self.marks;
                app.set_day(day)?;
            }
            DialogKind::Special => {
                let tm = parse_time(value, (!self.hour24).then_some(self.afternoon))
                    .ok_or("Enter a valid special time.")?;
                if tm.is_multiple_of(self.interval) {
                    return Err("This is a regular appointment time.".into());
                }
                let mut day = app.book.days.get(&app.date).cloned().unwrap_or_default();
                if delete {
                    if day.times.remove(&tm).is_none() {
                        return Err("This special time does not exist.".into());
                    }
                } else {
                    if day.times.contains_key(&tm) {
                        return Err("This special time already exists.".into());
                    }
                    day.times.entry(tm).or_default().special = true;
                }
                app.set_day(day)?;
                app.time = if delete {
                    tm / self.interval * self.interval
                } else {
                    tm
                };
                app.view(false);
            }
        }
        Ok(())
    }
}

fn draw_radio(c: &mut Canvas, x: i32, y: i32, checked: bool, color: Color) {
    for (row, radius) in [1, 3, 4, 5, 5, 6, 6, 6, 5, 5, 4, 3, 1]
        .into_iter()
        .enumerate()
    {
        let cy = y + row as i32;
        let cx = x + 6;
        if row == 0 || row == 12 {
            c.line(cx - 1, cy, cx + 1, cy, color);
        } else {
            c.pixel(cx - radius, cy, color);
            c.pixel(cx + radius, cy, color);
            if row == 1 || row == 11 {
                c.pixel(cx - 2, cy, color);
                c.pixel(cx + 2, cy, color);
            }
        }
        if checked && (3..=9).contains(&row) {
            let t = [1, 2, 3, 3, 3, 2, 1][row - 3];
            c.line(cx - t, cy, cx + t, cy, color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::App;
    use time::macros::date;

    #[test]
    fn original_calendar_dialogs() {
        let app = Calendar::with_book(Book::default(), date!(2026 - 12 - 28));
        let client = Rect::new(32, 64, 419, 367);
        for (kind, name, expected) in [
            (
                DialogKind::Date,
                "calshow_clean",
                Rect::new(64, 73, 262, 101),
            ),
            (
                DialogKind::Mark,
                "calmark_clean",
                Rect::new(40, 107, 238, 185),
            ),
            (
                DialogKind::Special,
                "calspecial_clean",
                Rect::new(64, 73, 308, 101),
            ),
            (
                DialogKind::Alarm,
                "calalarm_clean",
                Rect::new(64, 99, 280, 94),
            ),
            (
                DialogKind::Remove,
                "calremove_clean",
                Rect::new(64, 73, 227, 127),
            ),
            (
                DialogKind::Settings,
                "calday_clean",
                Rect::new(72, 99, 297, 122),
            ),
        ] {
            let dialog = Dialog::new(kind, &app);
            let mut c = Canvas::new(640, 480);
            dialog.draw(&mut c, client, 0);
            let r = dialog.position.rect().offset(client.x, client.y);
            assert_eq!(r, expected);
            crate::accessories::compare_reference(&c, r, name);
        }
    }

    #[test]
    fn original_calendar_parsers() {
        assert_eq!(parse_date("2/29/92"), Some(date!(1992 - 02 - 29)));
        assert_eq!(parse_date("12/28/26"), Some(date!(2026 - 12 - 28)));
        assert_eq!(parse_date("02-29-2000"), Some(date!(2000 - 02 - 29)));
        assert_eq!(parse_date("2-29-1993"), None);
        assert_eq!(parse_date("1/1/2100"), None);
        assert_eq!(parse_time("0", None), Some(0));
        assert_eq!(parse_time("12am", None), Some(0));
        assert_eq!(parse_time("12:45 Pm", None), Some(765));
        assert_eq!(parse_time("3:03", Some(true)), Some(903));
        assert_eq!(parse_time("17:09", None), Some(1029));
        assert_eq!(parse_time("17am", None), None);
        assert_eq!(parse_time("0pm", None), None);
        assert_eq!(parse_time("2:7", None), None);
    }

    #[test]
    fn remove_validates_range_then_erases_inclusive_dates() {
        let date = date!(2026 - 12 - 28);
        let mut app = Calendar::with_book(Book::default(), date);
        for day in 27..=30 {
            app.book
                .days
                .entry(date.replace_day(day).unwrap())
                .or_default()
                .marks = MARK_BOX;
        }
        let mut dialog = Dialog::new(DialogKind::Remove, &app);
        dialog.fields[1].set_text("12/27/26");
        assert!(dialog.commit(&mut app, false).is_err());
        assert!(!app.dirty());
        dialog.fields[1].set_text("12/29/26");
        dialog.commit(&mut app, false).unwrap();
        assert!(app.dirty());
        assert_eq!(
            app.book.days.keys().map(|d| d.day()).collect::<Vec<_>>(),
            [27, 30]
        );
    }

    #[test]
    fn special_times_cannot_replace_regular_or_existing_appointments() {
        let mut app = Calendar::with_book(Book::default(), date!(2026 - 12 - 28));
        let mut dialog = Dialog::new(DialogKind::Special, &app);
        dialog.fields[0].set_text("8");
        assert!(dialog.commit(&mut app, false).is_err());
        dialog.fields[0].set_text("8:30");
        dialog.activate(AmPm(true));
        dialog.commit(&mut app, false).unwrap();
        assert_eq!(app.time, 1230);
        assert!(app.slots().contains(&1230));
        assert!(dialog.commit(&mut app, false).is_err());
        app.book.interval = 30;
        let mut dialog = Dialog::new(DialogKind::Special, &app);
        dialog.fields[0].set_text("8:30");
        assert!(dialog.commit(&mut app, true).is_err());
        app.book.interval = 60;
        let mut dialog = Dialog::new(DialogKind::Special, &app);
        dialog.commit(&mut app, true).unwrap();
        assert!(!app.slots().contains(&1230));
    }

    #[test]
    fn alarm_control_stages_changes_before_ok() {
        let mut app = Calendar::with_book(Book::default(), date!(2026 - 12 - 28));
        let mut dialog = Dialog::new(DialogKind::Alarm, &app);
        dialog.activate(Sound);
        dialog.fields[0].set_text("11");
        assert!(dialog.commit(&mut app, false).is_err());
        assert!(app.audible() && !app.dirty());
        dialog.fields[0].set_text("10");
        dialog.commit(&mut app, false).unwrap();
        assert!(!app.audible() && app.dirty());
        assert_eq!(app.book.early, 10);
    }
}
