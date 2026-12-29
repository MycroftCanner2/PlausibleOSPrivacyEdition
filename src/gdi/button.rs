//! The public pushbutton styles needed by the desktop. Source paths:
//! CORE/USER/WMSYSERR.C DrawPushButton, BTNCTL.C CalcBtnRect and
//! DrawBtnText, WMPSTEXT.C GetPrefixCount, PSMTextOut, PSMGetTextExtent.

use super::{BLACK, Canvas, Color, DARK, Font, GRAY, Rect, Rop3, WHITE};
use std::borrow::Cow;

#[derive(Copy, Clone, Debug)]
pub struct ButtonStyle {
    pub pressed: bool,
    pub default: bool,
    pub focused: bool,
    pub disabled: bool,
    pub font: Font,
}

impl Default for ButtonStyle {
    fn default() -> Self {
        Self {
            pressed: false,
            default: false,
            focused: false,
            disabled: false,
            font: Font::NormalBold,
        }
    }
}

fn prefix(label: &str) -> (Cow<'_, str>, Option<usize>) {
    if !label.contains('&') {
        return (Cow::Borrowed(label), None);
    }
    let mut output = String::with_capacity(label.len());
    let mut mnemonic = None;
    let mut chars = label.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '&' {
            if chars.peek() == Some(&'&') {
                chars.next();
                output.push('&');
            } else {
                mnemonic = Some(output.len());
            }
        } else {
            output.push(ch);
        }
    }
    (Cow::Owned(output), mnemonic)
}

impl Canvas {
    /// PSMTextOut strips the prefix character, except doubled ampersands,
    /// and underlines the last mnemonic at the font's ascent plus one.
    pub fn label(&mut self, x: i32, y: i32, label: &str, font: Font, color: Color) {
        let (s, prefix) = prefix(label);
        self.text(x, y, &s, font, color);
        if let Some(pos) = prefix
            && let Some(ch) = s[pos..].chars().next()
        {
            let offset = if pos == 0 {
                0
            } else {
                font.width(&s[..pos]) - font.overhang()
            };
            let width = font.advance(ch) + font.overhang();
            self.fill(
                Rect::new(x + offset, y + font.ascent() + 1, width, 1),
                color,
            );
        }
    }

    /// CORE/USER/WINRECT.ASM IDrawFocusRect / LRCCFrame, using the
    /// 0x55/0xaa checker brush initialized in INLOADW.C LW_BrushInit.
    /// The four separate blits intentionally hit corners twice.
    pub fn focus_rect(&mut self, rect: Rect) {
        self.focus_rect_from(rect, 0, 0);
    }

    /// Pattern brushes align to the target control's device context.
    pub fn focus_rect_from(&mut self, rect: Rect, origin_x: i32, origin_y: i32) {
        if rect.is_empty() {
            return;
        }
        const BRUSH: [Color; 64] = {
            let mut cells = [BLACK; 64];
            let mut i = 0;
            while i < 64 {
                if (i ^ (i >> 3)) & 1 != 0 {
                    cells[i] = WHITE;
                }
                i += 1;
            }
            cells
        };
        for edge in [
            Rect::new(rect.x, rect.y, rect.w, 1),
            Rect::new(rect.x, rect.bottom() - 1, rect.w, 1),
            Rect::new(rect.x, rect.y, 1, rect.h),
            Rect::new(rect.right() - 1, rect.y, 1, rect.h),
        ] {
            self.pattern_blt(edge, &BRUSH, (origin_x, origin_y), Rop3::PATINVERT);
        }
    }

    /// CORE/USER/MNGRAY.C IGrayString. Draw into a scratch monochrome
    /// surface, apply the DPO checker at the *text* origin and transfer only
    /// surviving ink pixels. This also preserves patterned backgrounds.
    pub fn gray_label(&mut self, x: i32, y: i32, label: &str, font: Font, color: Color) {
        let width = font.width(&prefix(label).0);
        let visible = Rect::new(x, y, width, font.height()).intersect(self.clip);
        if visible.is_empty() {
            return;
        }
        let mut mask = Self::new(visible.w, visible.h);
        mask.clear(WHITE);
        mask.label(x - visible.x, y - visible.y, label, font, BLACK);
        for row in 0..visible.h {
            for col in 0..visible.w {
                let dx = visible.x + col;
                let dy = visible.y + row;
                if (dx ^ dy ^ x ^ y) & 1 == 0 && mask.pixels[mask.index(col, row)] == BLACK {
                    self.pixel(dx, dy, color);
                }
            }
        }
    }

    pub fn button(&mut self, r: Rect, label: &str, pressed: bool, focused: bool) {
        self.button_with(
            r,
            label,
            ButtonStyle {
                pressed,
                focused,
                default: focused,
                ..ButtonStyle::default()
            },
        );
    }

    pub fn button_with(&mut self, r: Rect, label: &str, style: ButtonStyle) {
        if r.w < 5 || r.h < 5 || r.intersect(self.clip).is_empty() {
            return;
        }
        // DrawPushButton: square outer frame with four one-pixel notches.
        self.fill(Rect::new(r.x + 1, r.y, r.w - 2, r.h), BLACK);
        self.fill(Rect::new(r.x, r.y + 1, r.w, r.h - 2), BLACK);
        let face = r.inset(if style.default && !style.disabled {
            2
        } else {
            1
        });
        self.fill(face, GRAY);
        if style.pressed {
            self.line(face.x, face.y, face.right() - 1, face.y, DARK);
            self.line(face.x, face.y, face.x, face.bottom() - 1, DARK);
        } else {
            self.edges(face, WHITE, DARK);
            self.edges(face.inset(1), WHITE, DARK);
        }

        // CalcBtnRect reserves two pixels for shadows. DrawBtnText centers
        // by ascent rather than line height and shifts a depressed label.
        let font = style.font;
        let width = font.width(&prefix(label).0);
        let shift = i32::from(style.pressed);
        let x = r.x + (r.w - 2 - width) / 2 + shift;
        let y = r.y + (r.h - 2 - font.ascent()) / 2 + shift;
        self.push_clip(face);
        if style.disabled {
            self.gray_label(x, y, label, font, BLACK);
        } else {
            self.label(x, y, label, font, BLACK);
        }
        if style.focused && !style.disabled {
            let top = (y - 1).max(r.y + 3 + shift);
            let bottom = (y + font.height() + 2).min(r.bottom() - 4 + shift);
            self.focus_rect_from(
                Rect::new(x - 2, top, width.saturating_add(4), bottom - top),
                r.x,
                r.y,
            );
        }
        self.pop_clip();
    }
}
