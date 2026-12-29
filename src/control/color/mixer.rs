//! CPCOLOR2.C RainbowDlg, RGBtoHLS, HLStoRGB and HueToRGB.
//! The controls keep their original 0..240 HLS and 0..255 RGB units.
use super::super::widgets::number;
use crate::{
    api::*,
    gdi::*,
    notepad::dialogs::{LABEL, Position, button, frame, label},
};
use std::sync::LazyLock;

fn rgb_to_hls([r, g, b]: [i32; 3]) -> [i32; 3] {
    let hi = r.max(g).max(b);
    let lo = r.min(g).min(b);
    let sum = hi + lo;
    let diff = hi - lo;
    let l = (sum * 240 + 255) / 510;
    if diff == 0 {
        return [160, 0, l];
    }
    let d = if l <= 120 { sum } else { 510 - sum };
    let s = (diff * 240 + d / 2) / d;
    let delta = |v| ((hi - v) * 40 + diff / 2) / diff;
    let h = if hi == r {
        delta(b) - delta(g)
    } else if hi == g {
        80 + delta(r) - delta(b)
    } else {
        160 + delta(g) - delta(r)
    };
    [h.rem_euclid(240), s, l]
}

fn hls_to_rgb([h, s, l]: [i32; 3]) -> [i32; 3] {
    if s == 0 {
        return [l * 255 / 240; 3];
    }
    let hi = if l <= 120 {
        (l * (240 + s) + 120) / 240
    } else {
        l + s - (l * s + 120) / 240
    };
    let lo = 2 * l - hi;
    let hue = |h: i32| {
        let h = h.rem_euclid(240);
        let v = match h {
            0..40 => lo + ((hi - lo) * h + 20) / 40,
            40..120 => hi,
            120..160 => lo + ((hi - lo) * (160 - h) + 20) / 40,
            _ => lo,
        };
        (v * 255 + 120) / 240
    };
    [hue(h + 80), hue(h), hue(h - 80)]
}
fn packed([r, g, b]: [i32; 3]) -> Color {
    u32::from_be_bytes([0, r as u8, g as u8, b as u8])
}

const RAINBOW: Rect = Rect::new(15, 28, 198, 180);
const LUM: Rect = Rect::new(235, 27, 14, 182);
const PURE: Rect = Rect::new(51, 223, 36, 40);
const ADD: Rect = Rect::new(14, 303, 79, 23);
const CLOSE: Rect = Rect::new(98, 303, 79, 23);
const HELP: Rect = Rect::new(182, 303, 79, 23);

static BITMAP: LazyLock<Vec<Color>> = LazyLock::new(|| {
    // InitRainbow paints into its own compatible DC. Each cell gets
    // a VGA color brush anchored to that DC, even across stripe edges.
    let mut c = Canvas::new(RAINBOW.w, RAINBOW.h);
    for dy in (0..240).step_by(8) {
        let y = dy * RAINBOW.h / 240;
        for hue in (0..239).step_by(4) {
            let x = hue * RAINBOW.w / 240;
            let rect = Rect::new(
                x,
                y,
                (hue + 4) * RAINBOW.w / 240 - x,
                (dy + 8) * RAINBOW.h / 240 - y,
            );
            let rgb = packed(hls_to_rgb([hue, 240 - dy, 120]));
            c.pattern_blt(rect, &color_dither(rgb), (0, 0), Rop3::PATCOPY);
        }
    }
    c.pixels
});

pub(super) enum Result {
    Add(Color),
    Close,
    Pending,
}
pub(super) struct Mixer {
    pos: Position,
    hls: [i32; 3],
    rgb: [i32; 3],
    field: usize,
    typing: Option<String>,
    dragging: Option<Rect>,
    help: bool,
}
impl Mixer {
    pub(super) fn new(color: Color) -> Self {
        let [_, r, g, b] = color.to_be_bytes();
        let rgb = [i32::from(r), i32::from(g), i32::from(b)];
        let mut pos = Position::default();
        pos.open(Rect::new(0, -20, 273, 330));
        Self {
            pos,
            hls: rgb_to_hls(rgb),
            rgb,
            field: 0,
            typing: None,
            dragging: None,
            help: false,
        }
    }
    fn value(&self, index: usize) -> i32 {
        if index < 3 {
            self.hls[index]
        } else {
            self.rgb[index - 3]
        }
    }
    fn set(&mut self, n: i32) {
        if self.field < 3 {
            self.hls[self.field] = n.clamp(0, if self.field == 0 { 239 } else { 240 });
            self.rgb = hls_to_rgb(self.hls);
        } else if self.field < 6 {
            self.rgb[self.field - 3] = n.clamp(0, 255);
            self.hls = rgb_to_hls(self.rgb);
        }
    }
    fn field_rect(i: usize) -> Rect {
        Rect::new(
            if i < 3 { 130 } else { 221 },
            222 + ((i % 3) as i32 * 91) / 4,
            44,
            20,
        )
    }
    fn drag(&mut self, rc: Rect, x: i32, y: i32) {
        let x = (x - rc.x).clamp(0, rc.w - 1);
        let y = (y - rc.y).clamp(0, rc.h - 1);
        if rc == RAINBOW {
            self.hls[0] = x * 239 / rc.w;
            self.hls[1] = 240 - y * 240 / rc.h
        } else {
            self.hls[2] = 240 - y * 240 / rc.h
        }
        self.rgb = hls_to_rgb(self.hls);
    }
    pub(super) fn event(&mut self, e: &Event) -> Result {
        if self.pos.drag(e) {
            return Result::Pending;
        }
        if self.help {
            if matches!(e, Event::Key(..) | Event::Down(..)) {
                self.help = false
            }
            return Result::Pending;
        }
        let r = self.pos.rect();
        match e {
            Event::Down(x, y, Mouse::Left, _, n) => {
                let (x, y) = (x - r.x, y - r.y);
                self.typing = None;
                if ADD.contains(x, y) {
                    return Result::Add(packed(self.rgb));
                }
                if CLOSE.contains(x, y) || *n >= 2 && Rect::new(5, 1, 20, 19).contains(x, y) {
                    return Result::Close;
                }
                if HELP.contains(x, y) {
                    self.help = true
                }
                if PURE.contains(x, y) {
                    let [_, red, green, blue] = nearest_color(packed(self.rgb)).to_be_bytes();
                    self.rgb = [red as i32, green as i32, blue as i32];
                    self.hls = rgb_to_hls(self.rgb);
                }
                for rc in [RAINBOW, LUM] {
                    if rc.contains(x, y) || (rc == LUM && rc.offset(9, 0).contains(x, y)) {
                        self.dragging = Some(rc);
                        self.drag(rc, x, y);
                    }
                }
                for i in 0..6 {
                    let field = Self::field_rect(i);
                    if field.contains(x, y) {
                        self.field = i;
                        if x >= field.right() - 13 {
                            self.set(self.value(i) + if y < field.y + 10 { 1 } else { -1 })
                        }
                    }
                }
            }
            Event::Move(x, y, _) => {
                if let Some(rc) = self.dragging {
                    self.drag(rc, x - r.x, y - r.y)
                }
            }
            Event::Up(..) | Event::Blur => self.dragging = None,
            Event::Key(Key::Escape, _) => return Result::Close,
            Event::Key(Key::Enter | Key::Space, _) if self.field >= 6 => match self.field {
                6 => return Result::Add(packed(self.rgb)),
                7 => return Result::Close,
                _ => self.help = true,
            },
            Event::Key(Key::Enter, _) => return Result::Close,
            Event::Key(Key::F(1), _) => self.help = true,
            Event::Key(Key::Tab, m) => {
                self.typing = None;
                self.field = (self.field + if m.shift { 8 } else { 1 }) % 9;
            }
            Event::Key(Key::Char('a'), m) if m.alt => return Result::Add(packed(self.rgb)),
            Event::Key(k, _) if self.field < 6 => {
                let step = if self.field < 3 { 40 } else { 32 };
                let value = self.value(self.field);
                let next = match k {
                    Key::Up => value + 1,
                    Key::Down => value - 1,
                    Key::PageUp => value + step,
                    Key::PageDown => value - step,
                    Key::Home => 0,
                    Key::End => 255,
                    Key::Backspace => {
                        let s = self.typing.get_or_insert_default();
                        s.pop();
                        let n = s.parse().unwrap_or(0);
                        self.set(n);
                        return Result::Pending;
                    }
                    _ => return Result::Pending,
                };
                self.typing = None;
                self.set(next);
            }
            Event::Text(s) if self.field < 6 => {
                // Windows consumes the character that activates a button.
                // macOS can also deliver that space as text after focus
                // moves to the Hue edit. Only digits can replace its value.
                if !s.bytes().any(|b| b.is_ascii_digit()) {
                    return Result::Pending;
                }
                let text = self.typing.get_or_insert_default();
                text.extend(
                    s.chars()
                        .filter(|ch| ch.is_ascii_digit())
                        .take(3 - text.len()),
                );
                let n = text.parse().unwrap_or(0);
                self.set(n);
            }
            _ => {}
        }
        Result::Pending
    }
    pub(super) fn draw(&self, c: &mut Canvas, client: Rect) {
        let r = self.pos.place(c, client);
        let at = |rect: Rect| rect.offset(r.x, r.y);
        // WS_BORDER rather than DS_MODALFRAME.
        let bounds = Rect::new(r.x + 6, r.y, 265, 330);
        c.push_clip(bounds);
        frame(
            c,
            Rect::new(bounds.x - 5, r.y - 4, bounds.w + 10, r.h + 9),
            "Custom Color Selector",
            true,
        );
        c.frame(bounds, BLACK);
        c.pop_clip();
        if self.help {
            for (i, line) in [
                "Choose hue and saturation in the grid.",
                "Use the right strip for brightness.",
                "Click Add Color to save a custom swatch.",
                "Click Close to return to Color.",
                "Press a key or click to return.",
            ]
            .iter()
            .enumerate()
            {
                label(c, r.x + 12, r.y + 34 + i as i32 * 19, line);
            }
            return;
        }
        let rainbow = at(RAINBOW);
        c.frame(rainbow.inset(-1), BLACK);
        c.blit(rainbow.x, rainbow.y, rainbow.w, rainbow.h, &BITMAP);
        let [h, s, l] = self.hls;
        let x = rainbow.x + h * rainbow.w / 239;
        let y = rainbow.y + (240 - s) * (rainbow.h - 1) / 240;
        c.push_clip(rainbow);
        for d in [-9, 5] {
            c.fill(Rect::new(x - 1, y + d, 3, 5), BLACK);
            c.fill(Rect::new(x + d, y - 1, 5, 3), BLACK);
        }
        c.pop_clip();
        c.preserve_rgb(rainbow);
        let lum = at(LUM);
        c.frame(lum.inset(-1), BLACK);
        let mut bottom = lum.bottom();
        for value in (0..=240).step_by(8) {
            let top = match value {
                0 => lum.bottom() - 4,
                240 => lum.y,
                _ => lum.bottom() + 4 - ((value + 8) * lum.h + 239) / 240,
            };
            let rgb = packed(hls_to_rgb([h, s, value]));
            c.pattern_blt(
                Rect::new(lum.x, top, lum.w, bottom - top),
                &color_dither(rgb),
                (r.x + 7, r.y + 20),
                Rop3::PATCOPY,
            );
            bottom = top;
        }
        c.preserve_rgb(lum);
        let (x, y) = (lum.right() + 2, lum.y + (240 - l) * (lum.h - 1) / 240);
        c.line(x, y, x + 6, y - 6, BLACK);
        c.line(x, y, x + 6, y + 6, BLACK);
        c.line(x + 6, y - 6, x + 6, y + 6, BLACK);
        let pure = at(PURE);
        let value = packed(self.rgb);
        c.frame(at(Rect::new(14, 222, 74, 42)), BLACK);
        c.fill(pure, nearest_color(value));
        c.pattern_blt(
            pure.offset(-36, 0),
            &color_dither(value),
            (r.x + 7, r.y + 20),
            Rop3::PATCOPY,
        );
        c.preserve_rgb(pure);
        c.preserve_rgb(pure.offset(-36, 0));
        label(c, r.x + 18, r.y + 267, "Color|");
        label(c, r.x + 51, r.y + 267, "S&olid");
        for (i, name) in ["H&ue:", "&Sat:", "&Lum:", "&Red:", "&Green:", "&Blue:"]
            .iter()
            .enumerate()
        {
            let b = at(Self::field_rect(i));
            let text = self.value(i).to_string();
            number(c, b, &text, self.field == i);
            label(
                c,
                b.x - 4 - LABEL.width(&name.replace('&', "")),
                b.y + 3 + i32::from(i % 3 == 1),
                name,
            );
        }
        for (i, (rect, title)) in [(ADD, "&Add Color"), (CLOSE, "&Close"), (HELP, "&Help")]
            .into_iter()
            .enumerate()
        {
            button(c, at(rect), title, i == 1, true, self.field == 6 + i);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn presentation_keeps_the_spectrum_luminance_and_sample_colors() {
        let mixer = Mixer::new(0xc0c0c0);
        let client = Rect::new(26, 64, 422, 194);
        let mut reference = Canvas::new(640, 480);
        mixer.draw(&mut reference, client);
        let mut themed = Canvas::new(640, 480);
        themed.theming = true;
        mixer.draw(&mut themed, client);
        let origin = mixer.pos.rect().offset(client.x, client.y);
        for rect in [RAINBOW, LUM, PURE, PURE.offset(-36, 0)] {
            let rect = rect.offset(origin.x, origin.y);
            for y in rect.y..rect.bottom() {
                for x in rect.x..rect.right() {
                    let value = themed.get_pixel(x, y).unwrap();
                    assert_eq!(
                        Some(crate::control::brand_color(value)),
                        reference.get_pixel(x, y)
                    );
                }
            }
        }
    }

    #[test]
    fn nondigits_do_not_erase_the_selected_mixer_value() {
        let mut mixer = Mixer::new(0xc0c0c0);
        for text in [" ", "abc", ""] {
            mixer.event(&Event::Text(text.into()));
            assert_eq!(mixer.hls, [160, 0, 181]);
            assert!(mixer.typing.is_none());
        }
        for text in ["1", " ", "2", "x3"] {
            mixer.event(&Event::Text(text.into()));
        }
        assert_eq!(mixer.hls[0], 123);
    }

    #[test]
    fn hls_primaries_and_achromatic_default() {
        assert_eq!(rgb_to_hls([192; 3]), [160, 0, 181]);
        assert_eq!(hls_to_rgb([0, 0, 120]), [127; 3]);
        for (rgb, hue) in [
            ([255, 0, 0], 0),
            ([0, 255, 0], 80),
            ([0, 0, 255], 160),
            ([255, 0, 255], 200),
        ] {
            assert_eq!(rgb_to_hls(rgb), [hue, 240, 120]);
            assert_eq!(hls_to_rgb([hue, 240, 120]), rgb);
        }
    }
}
