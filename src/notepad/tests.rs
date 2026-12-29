use super::*;
use time::macros::datetime;

const MODS: Mods = Mods {
    ctrl: false,
    alt: false,
    cmd: false,
    shift: false,
};
const CTRL: Mods = Mods { ctrl: true, ..MODS };
const CMD: Mods = Mods { cmd: true, ..MODS };
const SHIFT: Mods = Mods {
    shift: true,
    ..MODS
};
const CLIENT: Rect = Rect::new(32, 64, 600, 340);

fn run(np: &mut Notepad, e: Event) -> Action {
    np.event(e, CLIENT.w, CLIENT.h)
}
fn key(np: &mut Notepad, k: Key, m: Mods) -> Action {
    run(np, Event::Key(k, m))
}

#[test]
fn original_log_and_date_rules() {
    let t = datetime!(1992-04-06 00:05 UTC);
    assert_eq!(date_time(t), "12:05AM  4/6/92");
    assert_eq!(
        date_time(datetime!(2007-12-31 12:00 UTC)),
        "12:00PM  12/31/07"
    );
    assert_eq!(date_time(datetime!(2026-01-09 21:35 UTC)), "9:35PM  1/9/26");
    let mut np = Notepad::default();
    np.install(Path::new("/Documents/Journal.txt"), b".LOG\r\nfirst", t)
        .unwrap();
    assert_eq!(np.title(), "Notepad - JOURNAL.TXT");
    assert_eq!(np.filename(), "Journal.txt");
    assert_eq!(np.ed.text, ".LOG\r\nfirst\r\n12:05AM  4/6/92\r\n");
    assert!(np.dirty());
    key(&mut np, Key::Char('z'), CTRL);
    assert!(!np.dirty());
    assert_eq!(np.ed.text, ".LOG\r\nfirst");
    np.install(Path::new("log.txt"), b".log", t).unwrap();
    assert_eq!(np.ed.text, ".log");
}

#[test]
fn edit_shortcuts_preserve_text_and_selection() {
    let mut np = Notepad::default();
    assert_eq!(np.title(), "Notepad - (Untitled)");
    assert!(matches!(
        key(&mut np, Key::Char('s'), CMD),
        Action::Message(..)
    ));
    run(&mut np, Event::Text("A".into()));
    key(&mut np, Key::Enter, MODS);
    run(&mut np, Event::Text("日本語".into()));
    key(&mut np, Key::Left, SHIFT);
    assert_eq!(np.ed.selected(), "語");
    assert!(matches!(key(&mut np,Key::Char('x'),CMD),Action::Copy(s) if s=="語"));
    assert_eq!(np.ed.text, "A\r\n日本");
    key(&mut np, Key::Char('z'), CTRL);
    assert_eq!(np.ed.selected(), "語");
    assert!(matches!(key(&mut np,Key::Insert,CTRL),Action::Copy(s) if s=="語"));
    assert!(matches!(key(&mut np, Key::Insert, SHIFT), Action::Paste));
    run(&mut np, Event::Paste("!\n🙂".into()));
    assert_eq!(np.ed.text, "A\r\n日本!\r\n🙂");
    key(&mut np, Key::Char('a'), CMD);
    assert!(matches!(key(&mut np,Key::Char('c'),CTRL),Action::Copy(s) if s=="A\n日本!\n🙂"));
    key(&mut np, Key::Delete, MODS);
    assert!(!np.dirty());
    key(&mut np, Key::Char('z'), CTRL);
    assert!(np.dirty());
    assert!(matches!(key(&mut np, Key::Char('s'), CMD), Action::Save));
    assert!(matches!(
        key(&mut np, Key::Char('s'), Mods { shift: true, ..CMD }),
        Action::SaveAs
    ));
}

#[test]
fn mouse_drag_selection_and_word_selection() {
    let mut np = Notepad::default();
    run(&mut np, Event::Text("first second".into()));
    run(&mut np, Event::Down(8, 4, Mouse::Left, MODS, 1));
    run(&mut np, Event::Move(48, 4, MODS));
    run(&mut np, Event::Up(48, 4, Mouse::Left, MODS));
    assert_eq!(np.ed.selected(), "first");
    run(&mut np, Event::Down(65, 4, Mouse::Left, MODS, 2));
    run(&mut np, Event::Up(65, 4, Mouse::Left, MODS));
    assert_eq!(np.ed.selected(), "second");
    let mut c = Canvas::new(640, 480);
    np.draw(&mut c, CLIENT, true, 750);
    assert_eq!(np.cursor(65, 4), Cursor::Text);
    assert_eq!(np.cursor(590, 27), Cursor::Arrow);
    assert_eq!(np.cursor(25, 335), Cursor::Arrow);
}

#[test]
fn scrolling_uses_original_fixed_thumb_and_word_wrap() {
    let mut np = Notepad::default();
    let body = (0..40)
        .map(|n| format!("Line {n}"))
        .collect::<Vec<_>>()
        .join("\n");
    run(&mut np, Event::Paste(body));
    key(&mut np, Key::Home, CTRL);
    assert_eq!(np.top, 0);
    run(&mut np, Event::Down(590, 19, Mouse::Left, MODS, 1));
    run(&mut np, Event::Move(590, 300, MODS));
    run(&mut np, Event::Up(590, 300, Mouse::Left, MODS));
    assert_eq!(np.top, 39);
    run(&mut np, Event::Scroll(20, 20, 0, 3, MODS));
    assert_eq!(np.top, 36);
    let original = np.ed.text.clone();
    run(&mut np, Event::Command("wrap"));
    assert_eq!(np.top, 0);
    assert!(np.wrap);
    assert_eq!(np.ed.text, original);
    assert!(np.menus()[1].1.last().unwrap().checked);
    np.new_document();
    assert!(np.wrap);
}

#[test]
fn find_next_starts_after_selection_and_stops_at_end() {
    let mut np = Notepad::default();
    run(&mut np, Event::Paste("Élan alpha\nélan".into()));
    key(&mut np, Key::Home, CTRL);
    key(&mut np, Key::F(3), MODS);
    assert!(np.inactive_title());
    run(&mut np, Event::Text("élan".into()));
    key(&mut np, Key::Enter, MODS);
    assert_eq!(np.ed.selected(), "Élan");
    key(&mut np, Key::F(3), MODS);
    assert_eq!(np.ed.selected(), "élan");
    assert!(matches!(key(&mut np,Key::F(3),MODS),Action::Message(_,s) if s.contains("élan")));
    key(&mut np, Key::F(3), SHIFT);
    assert_eq!(np.ed.selected(), "Élan");
    key(&mut np, Key::Escape, MODS);
    assert!(!np.inactive_title());
    key(&mut np, Key::F(3), MODS);
    assert_eq!(np.ed.selected(), "élan");
}

#[test]
fn real_file_roundtrip_undo_and_failure_are_atomic() {
    let dir = std::env::temp_dir().join(format!(
        "plausibleos-notepad-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    std::fs::create_dir(&dir).unwrap();
    let source = dir.join("Case-Test.txt");
    let copy = dir.join("Output.txt");
    let data = b"\x93hello\x94\r\nnext\n";
    std::fs::write(&source, data).unwrap();
    let mut np = Notepad::default();
    np.load(&source).unwrap();
    run(&mut np, Event::Command("wrap"));
    np.save(&copy).unwrap();
    assert_eq!(std::fs::read(&copy).unwrap(), data);
    assert!(!np.dirty());
    run(&mut np, Event::Text("你好".into()));
    assert!(np.save(&dir).is_err());
    assert!(np.load(&dir).is_err());
    assert!(np.dirty());
    assert_eq!(np.path(), Some(copy.as_path()));
    np.save(&copy).unwrap();
    let mut other = Notepad::default();
    other.load(&copy).unwrap();
    assert_eq!(other.ed.text, np.ed.text);
    assert!(other.ed.text.starts_with("你好"));
    assert_eq!(std::fs::read(&source).unwrap(), data);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn page_setup_validates_before_dismissing() {
    let mut np = Notepad::default();
    run(&mut np, Event::Command("page_setup"));
    key(&mut np, Key::Tab, MODS);
    key(&mut np, Key::Tab, MODS);
    run(&mut np, Event::Text("abc".into()));
    assert!(matches!(
        key(&mut np, Key::Enter, MODS),
        Action::Message(..)
    ));
    assert!(np.inactive_title());
    run(&mut np, Event::Text(".50".into()));
    key(&mut np, Key::Enter, MODS);
    assert!(!np.inactive_title());
}

// Packed RGB checksums measured on the original VGA build. The Print
// Setup capture alone has a mouse pointer, which is rendered by USER.
#[test]
fn original_vga_client_and_dialog_pixels() {
    let mut c = Canvas::new(640, 480);
    for (command, r, now, expected) in [
        ("empty", CLIENT, 750, 0x718b411848359940u64),
        ("typed", CLIENT, 750, 0x076d42b9ba1f42cf),
        ("wrap", CLIENT, 0, 0xb8fe89ba905544e0),
        (
            "find",
            Rect::new(80, 159, 423, 130),
            750,
            0x8b1776b10ab79619,
        ),
        (
            "page_setup",
            Rect::new(48, 56, 294, 183),
            750,
            0x1701941c65bfa3f4,
        ),
        (
            "print_setup",
            Rect::new(120, 156, 406, 169),
            750,
            0xf3db01faed1e103a,
        ),
    ] {
        let mut np = Notepad::default();
        match command {
            "empty" => {}
            "typed" => {
                run(&mut np, Event::Paste("hello world\ntest".into()));
            }
            _ => {
                run(&mut np, Event::Command(command));
            }
        }
        c.clear(BLACK);
        c.push_clip(CLIENT);
        np.draw(&mut c, CLIENT, true, now);
        c.pop_clip();
        np.overlay(&mut c, CLIENT, now);
        let mut actual = 0xcbf29ce484222325u64;
        for y in r.y..r.bottom() {
            for x in r.x..r.right() {
                if command == "print_setup" && Rect::new(320, 240, 12, 20).contains(x, y) {
                    continue;
                }
                actual = (actual ^ u64::from(c.pixels[(640 * y + x) as usize]))
                    .wrapping_mul(0x100000001b3);
            }
        }
        assert_eq!(actual, expected, "{command}");
    }
}

#[test]
fn dialog_close_shortcuts_and_paired_space_leave_document_intact() {
    let mut np = Notepad::default();
    for name in ["find", "page_setup", "print_setup"] {
        for (k, m) in [
            (Key::Char('w'), CMD),
            (Key::F(4), Mods { alt: true, ..MODS }),
        ] {
            run(&mut np, Event::Command(name));
            assert!(np.inactive_title());
            key(&mut np, k, m);
            assert!(!np.inactive_title());
        }
        run(&mut np, Event::Command(name));
        if name != "print_setup" {
            key(&mut np, Key::Tab, SHIFT);
        }
        key(&mut np, Key::Space, MODS);
        assert!(!np.inactive_title());
        run(&mut np, Event::Text(" ".into()));
        assert!(!np.dirty());
    }
    key(&mut np, Key::Space, MODS);
    run(&mut np, Event::Text(" ".into()));
    assert_eq!(np.ed.text, " ");
}

#[test]
fn selection_caret_inverts_vga_planes() {
    let mut field = dialogs::Field::default();
    let mut c = Canvas::new(640, 480);
    let query = Rect::new(167, 194, 224, 20);
    field.draw(&mut c, query, true, 0);
    for y in 197..211 {
        assert_eq!(c.get_pixel(169, y), Some(BLACK));
        assert_eq!(c.get_pixel(170, y), Some(WHITE));
    }
    field.set_text("*.*");
    let r = Rect::new(38, 109, 105, 20);
    for (tick, color) in [(0, 0xffff00), (500, NAVY)] {
        field.draw(&mut c, r, true, tick);
        for y in 112..126 {
            assert_eq!(c.get_pixel(55, y), Some(color));
            assert_eq!(c.get_pixel(56, y), Some(WHITE));
        }
    }
}

#[test]
fn literal_search_selects_whole_grapheme() {
    let mut np = Notepad::default();
    run(&mut np, Event::Text("cafe\u{301}".into()));
    key(&mut np, Key::Home, MODS);
    run(&mut np, Event::Command("find"));
    run(&mut np, Event::Text("\u{301}".into()));
    key(&mut np, Key::Char('c'), Mods { alt: true, ..MODS });
    key(&mut np, Key::Enter, MODS);
    assert_eq!(np.ed.selected(), "e\u{301}");
}

#[test]
fn original_edit_control_insert_delete_bindings() {
    let mut np = Notepad::default();
    run(&mut np, Event::Paste("A B C\nD".into()));
    key(&mut np, Key::Home, CTRL);
    key(&mut np, Key::Right, MODS);
    key(&mut np, Key::Delete, CTRL);
    assert_eq!(np.ed.text, "A\r\nD");
    key(&mut np, Key::Delete, SHIFT);
    assert_eq!(np.ed.text, "\r\nD");
    key(&mut np, Key::Delete, CTRL);
    assert_eq!(np.ed.text, "\r\nD");
    run(&mut np, Event::Command("find"));
    run(&mut np, Event::Text("paper clip".into()));
    key(&mut np, Key::Char('a'), CTRL);
    assert!(matches!(key(&mut np, Key::Insert,CTRL),Action::Copy(s) if s=="paper clip"));
    assert!(matches!(key(&mut np, Key::Delete,SHIFT),Action::Copy(s) if s=="paper clip"));
    assert_eq!(np.find.query(), "");
    key(&mut np, Key::Backspace, Mods { alt: true, ..MODS });
    assert_eq!(np.find.query(), "paper clip");
    assert!(matches!(key(&mut np, Key::Insert, SHIFT), Action::Paste));
    run(&mut np, Event::Paste("a b c".into()));
    key(&mut np, Key::Home, MODS);
    key(&mut np, Key::Right, MODS);
    key(&mut np, Key::Delete, CTRL);
    assert_eq!(np.find.query(), "a");
}

#[test]
fn multiline_selection_keeps_inverted_caret_and_skips_crlf_cells() {
    let mut np = Notepad::default();
    run(&mut np, Event::Paste("A\nB".into()));
    key(&mut np, Key::Home, CTRL);
    key(
        &mut np,
        Key::End,
        Mods {
            ctrl: true,
            ..SHIFT
        },
    );
    let mut c = Canvas::new(640, 480);
    np.draw(&mut c, CLIENT, true, 0);
    let (x, y) = (CLIENT.x + 8, CLIENT.y + 2);
    assert_eq!(c.get_pixel(x, y), Some(NAVY));
    assert_eq!(c.get_pixel(x + 8, y), Some(WHITE));
    assert_eq!(c.get_pixel(x + 8, y + ROW), Some(BLACK));
    key(&mut np, Key::End, CTRL);
    key(
        &mut np,
        Key::Home,
        Mods {
            ctrl: true,
            ..SHIFT
        },
    );
    np.draw(&mut c, CLIENT, true, 0);
    for i in 0..2 {
        assert_eq!(c.get_pixel(x + i, y), Some(0xffff00));
    }
    np.draw(&mut c, CLIENT, false, 0);
    assert_eq!(c.get_pixel(x, y), Some(WHITE));
}
