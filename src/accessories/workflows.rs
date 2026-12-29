//! Exercise the accessory clients through the same USER dispatcher as macOS.
//! Only source-built fixture data enters the original-file round trip.
use super::compare_reference;
use crate::{api::*, desktop::Desktop, gdi::Rect};
use std::path::PathBuf;

fn key(d: &mut Desktop, k: Key) {
    d.event(Input::Key(k, Mods::default()));
}

fn command(d: &mut Desktop, ch: char) -> Vec<HostAction> {
    d.event(Input::Key(
        Key::Char(ch),
        Mods {
            cmd: true,
            ..Mods::default()
        },
    ))
}

fn copy(d: &mut Desktop) -> String {
    command(d, 'c')
        .into_iter()
        .find_map(|a| match a {
            HostAction::SetClipboard(s) => Some(s),
            _ => None,
        })
        .expect("host clipboard action")
}

#[test]
fn original_calendar_file_dispatches_to_day_and_notes() {
    let sample =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/accessories/calendar/sample.cal");
    let mut desktop = Desktop::new(640, 480);
    desktop.event(Input::Drop(sample));
    assert_eq!(desktop.active_kind(), Some(Kind::Calendar));
    key(&mut desktop, Key::F(4));
    desktop.event(Input::Text("12/28/2026".into()));
    key(&mut desktop, Key::Enter);
    command(&mut desktop, 'a');
    assert_eq!(copy(&mut desktop), "hello");
    key(&mut desktop, Key::Tab);
    command(&mut desktop, 'a');
    assert_eq!(copy(&mut desktop), "notes");
}

#[test]
fn modal_calendar_keys_use_original_resources() {
    let mut d = Desktop::standalone(Kind::Calendar);
    for (keycode, rect, reference) in [
        (4, Rect::new(64, 73, 262, 101), "calshow_clean"),
        (6, Rect::new(40, 107, 238, 185), "calmark_clean"),
        (7, Rect::new(64, 73, 308, 101), "calspecial_clean"),
    ] {
        key(&mut d, Key::F(keycode));
        compare_reference(d.render(), rect, reference);
        key(&mut d, Key::Escape);
    }
}

#[test]
fn font_dialog_escapes_without_toggling_the_clock_frame() {
    let mut desktop = Desktop::standalone(Kind::Clock);
    let client = desktop.active_client().unwrap();
    desktop.event(Input::Key(
        Key::Char('s'),
        Mods {
            alt: true,
            ..Default::default()
        },
    ));
    key(&mut desktop, Key::Char('f'));
    desktop.event(Input::Text("f".into()));
    compare_reference(
        desktop.render(),
        Rect::new(48, 155, 309, 239),
        "clockfont_clean",
    );
    key(&mut desktop, Key::Escape);
    assert_eq!(desktop.active_client(), Some(client));
    key(&mut desktop, Key::Escape);
    assert!(desktop.active_client().unwrap().h > client.h);
    key(&mut desktop, Key::Escape);
    assert_eq!(desktop.active_client(), Some(client));
}

#[test]
fn symbolic_text_copies_as_unicode_through_user() {
    let mut desktop = Desktop::standalone(Kind::Charmap);
    desktop.event(Input::Text("p".into()));
    assert_eq!(copy(&mut desktop), "π");
}
