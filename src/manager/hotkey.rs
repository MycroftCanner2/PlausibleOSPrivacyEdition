//! PROGMAN/HOTKEY.C HotKeyWndProc and PaintHotKey, PMGROUP.C CheckHotKey.
//! Model the original two-byte shortcut word directly. Host keyboard events
//! carry logical keys, so both keypads map to the same virtual key.
use super::*;

const SHIFT: u16 = 0x0100;
const CONTROL: u16 = 0x0200;
const ALT: u16 = 0x0400;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct HotKey(pub u16);

impl HotKey {
    fn vk(key: Key) -> Option<u16> {
        Some(match key {
            Key::Char(c) if c.is_ascii_alphanumeric() => c.to_ascii_uppercase() as u16,
            Key::F(n @ 1..=12) => 0x6f + u16::from(n),
            Key::Home => 0x24,
            Key::End => 0x23,
            Key::PageUp => 0x21,
            Key::PageDown => 0x22,
            Key::Left => 0x25,
            Key::Up => 0x26,
            Key::Right => 0x27,
            Key::Down => 0x28,
            Key::Insert => 0x2d,
            _ => return None,
        })
    }

    fn modifiers(m: Mods) -> u16 {
        (u16::from(m.ctrl) * CONTROL) | (u16::from(m.alt) * ALT) | (u16::from(m.shift) * SHIFT)
    }

    pub(super) fn pressed(key: Key, m: Mods) -> Option<Self> {
        let mods = Self::modifiers(m);
        if mods.count_ones() < 2 {
            return None;
        }
        Some(Self(mods | Self::vk(key)?))
    }

    pub(super) fn edit(value: &mut Option<Self>, key: Key, m: Mods) {
        if matches!(key, Key::Delete | Key::Backspace | Key::Space) {
            *value = None;
            return;
        }
        let mut mods = Self::modifiers(m);
        if mods == ALT {
            return;
        }
        if let Some(code) = Self::vk(key) {
            // HotKeyWndProc adds Control and Alt when fewer than two
            // modifiers are present. Shift, when held, is preserved.
            if mods.count_ones() < 2 {
                mods |= CONTROL | ALT
            }
            *value = Some(Self(mods | code));
        }
    }

    pub(super) fn from_profile(s: &str) -> Option<Self> {
        let h = Self(s.parse().ok()?);
        let mods = h.0 >> 8;
        (mods <= 7 && mods.count_ones() >= 2 && h.key_name().is_some()).then_some(h)
    }

    fn key_name(self) -> Option<String> {
        let vk = self.0 as u8;
        if vk.is_ascii_uppercase() || vk.is_ascii_digit() {
            return Some(char::from(vk).to_string());
        }
        if (0x70..=0x7b).contains(&vk) {
            return Some(format!("F{}", vk - 0x6f));
        }
        Some(
            match vk {
                0x21 => "Page Up",
                0x22 => "Page Down",
                0x23 => "End",
                0x24 => "Home",
                0x25 => "Left",
                0x26 => "Up",
                0x27 => "Right",
                0x28 => "Down",
                0x2d => "Insert",
                _ => return None,
            }
            .into(),
        )
    }

    pub(super) fn title(self) -> String {
        let mut name = String::new();
        for (flag, label) in [(CONTROL, "Ctrl"), (SHIFT, "Shift"), (ALT, "Alt")] {
            if self.0 & flag != 0 {
                name.push_str(label);
                name.push_str(" + ")
            }
        }
        name.push_str(&self.key_name().unwrap_or_default());
        name
    }
}
