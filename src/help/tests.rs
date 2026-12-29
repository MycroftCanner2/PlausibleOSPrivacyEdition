use super::*;

const CLIENT: Rect = Rect::new(217, 44, 417, 430);
fn send(h: &mut Help, e: Event) -> Action {
    h.event(e, CLIENT.w, CLIENT.h)
}
fn key(h: &mut Help, k: Key) -> Action {
    send(h, Event::Key(k, Mods::default()))
}
fn draw(h: &Help, now: u64) -> Canvas {
    let mut c = Canvas::new(640, 480);
    c.push_clip(CLIENT);
    h.draw(&mut c, CLIENT, true, now);
    c.pop_clip();
    h.overlay(&mut c, CLIENT, now);
    c
}
fn checksum(c: &Canvas, r: Rect) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    for y in r.y..r.bottom() {
        for x in r.x..r.right() {
            hash = (hash ^ u64::from(c.get_pixel(x, y).unwrap())).wrapping_mul(0x100000001b3);
        }
    }
    hash
}

// Packed RGB hashes from the lossless original WinHelp VGA frames. Compare
// the complete client, including the toolbar, scrollbar and link underlines.
#[test]
fn original_contents_and_topic_pixels() {
    for (kind, tabs, enter, expected) in [
        (Kind::Notepad, 0, false, 0x1d4e35b9fc445468),
        (Kind::Manager, 0, false, 0x7c0ad19533f26ba6),
        (Kind::Calc, 0, false, 0x99171343da265614),
        (Kind::Calc, 1, true, 0xc8e28f09e5d9ebae),
        (Kind::Paint, 1, true, 0x99553f7c59f6cfdb),
        (Kind::Paint, 0, false, 0xe05ba59051333960),
        (Kind::Notepad, 1, false, 0xe96c8cb7768d1c33),
        (Kind::Notepad, 2, true, 0xa4dbb108cef95674),
        (Kind::Help, 0, false, 0xb306ebdd561e7784),
    ] {
        let mut h = Help::new(kind);
        for _ in 0..tabs {
            key(&mut h, Key::Tab);
        }
        if enter {
            key(&mut h, Key::Enter);
        }
        assert_eq!(checksum(&draw(&h, 0), CLIENT), expected, "{kind:?} {tabs}");
    }
}
#[test]
fn original_dialog_pixels() {
    for (cmd, r, t, expected) in [
        (
            "search",
            Rect::new(240, 48, 399, 331),
            0,
            0x9ba250f4142d37e1,
        ),
        (
            "history",
            Rect::new(213, 160, 213, 160),
            0,
            0x8b6062f28357bd97,
        ),
        (
            "define",
            Rect::new(248, 48, 369, 185),
            750,
            0xfccaca32e2cd5e3a,
        ),
        ("copy", Rect::new(168, 67, 470, 225), 0, 0xa8b39fbbf49a20e2),
    ] {
        let mut h = Help::new(Kind::Notepad);
        draw(&h, 0);
        send(&mut h, Event::Command(cmd));
        assert_eq!(checksum(&draw(&h, t), r), expected, "{cmd}");
    }
}
#[test]
fn original_startup_search_pixels() {
    let r = Rect::new(32, 4, 399, 331);
    for (kind, expected) in [
        (Kind::Manager, 0x3efefafe70aaa131),
        (Kind::Notepad, 0x7fd23a539e09f93b),
    ] {
        let mut h = Help::new(kind);
        send(&mut h, Event::Command("search"));
        assert!(h.overlay_only());
        let mut c = Canvas::new(640, 480);
        h.overlay(&mut c, CLIENT, 750);
        assert_eq!(checksum(&c, r), expected);
        if kind == Kind::Notepad {
            send(&mut h, Event::Text("date".into()));
            key(&mut h, Key::Enter);
            h.overlay(&mut c, CLIENT, 0);
            assert_eq!(checksum(&c, r), 0xeb5d653eee5f2f79);
            key(&mut h, Key::Enter);
            assert!(!h.overlay_only());
        }
    }
}
#[test]
fn author_keywords_and_full_text_search() {
    let mut h = Help::new(Kind::Notepad);
    send(&mut h, Event::Command("search"));
    send(&mut h, Event::Text("date".into()));
    key(&mut h, Key::Enter);
    assert!(h.inactive_title());
    key(&mut h, Key::Enter);
    assert_eq!(h.current.current().id, "atdf_how_np");
    assert!(!h.inactive_title());
    key(&mut h, Key::Char('s'));
    send(&mut h, Event::Text("s".into()));
    send(&mut h, Event::Text("approximately 50K".into()));
    key(&mut h, Key::Enter);
    key(&mut h, Key::Enter);
    assert_eq!(h.current.current().id, "fm_cmd_np");
    key(&mut h, Key::Backspace);
    assert_eq!(h.current.current().id, "atdf_how_np");
    key(&mut h, Key::Char('t'));
    key(&mut h, Key::Enter);
    assert_eq!(h.current.current().id, "fm_cmd_np");
    let mut fresh = Help::new(Kind::Notepad);
    send(&mut fresh, Event::Command("search"));
    assert!(matches!(key(&mut fresh, Key::Escape), Action::Close));
}
#[test]
fn pointer_and_keyboard_can_open_dismiss_and_return() {
    let mut h = Help::new(Kind::Notepad);
    assert_eq!(h.cursor(22, 88), Cursor::Hand);
    key(&mut h, Key::Tab);
    key(&mut h, Key::Enter);
    assert!(h.inactive_title());
    draw(&h, 250);
    key(&mut h, Key::Escape);
    assert!(!h.inactive_title());
    send(
        &mut h,
        Event::Down(30, 160, Mouse::Left, Mods::default(), 1),
    );
    send(&mut h, Event::Up(30, 160, Mouse::Left, Mods::default()));
    assert_eq!(h.current.current().id, "atdf_how_np");
    key(&mut h, Key::Backspace);
    assert_eq!(h.current.topic, h.current.book.contents);
    key(&mut h, Key::End);
    assert_eq!(h.current.scroll, 0);
    key(&mut h, Key::F(1));
    assert_eq!(h.current.book.id, "winhelp");
    key(&mut h, Key::End);
    assert!(h.current.scroll > 0);
    let old = h.current.scroll;
    h.command("glossary");
    h.command("back");
    assert_eq!(h.current.scroll, old);
    send(&mut h, Event::Command("contents"));
    assert_eq!(h.current.book.id, "notepad");
}
#[test]
fn embedded_open_copy_notes_and_bookmarks() {
    let mut h = Help::new(Kind::Notepad);
    h.command("define");
    key(&mut h, Key::Enter);
    assert_eq!(h.bookmarks.len(), 1);
    h.command("open");
    send(&mut h, Event::Text("CALC.HLP".into()));
    key(&mut h, Key::Enter);
    assert_eq!(h.current.book.id, "calc");
    h.command("bookmarks");
    key(&mut h, Key::Enter);
    assert_eq!(h.current.book.id, "notepad");
    h.command("copy");
    assert!(
        matches!(key(&mut h,Key::Enter), Action::Copy(s) if s.contains("Contents for Notepad Help"))
    );
    h.command("annotate");
    send(&mut h, Event::Text("Example".into()));
    send(
        &mut h,
        Event::Key(
            Key::Char('s'),
            Mods {
                alt: true,
                ..Mods::default()
            },
        ),
    );
    assert_eq!(&h.notes[&h.current.key()], "Example");
    h.command("always_on_top");
    assert!(h.always_on_top());
}

#[test]
fn all_topics_layout_and_draw_with_narrow_reflow() {
    let mut c = Canvas::new(303, 199);
    for book in topics::books() {
        for topic in &book.topics {
            let page = Page::build(topic, c.w);
            assert!(page.height > 0, "{} {}", book.id, topic.id);
            let area = Rect::new(0, 0, c.w, c.h);
            page.paint(&mut c, area, 0, None);
            for (i, t) in page.links.iter().enumerate() {
                assert!(target(t).is_some());
                assert!(page.bounds(i).is_some(), "{} {} {i}", book.id, topic.id);
            }
        }
    }
}

#[test]
fn print_commands_without_native_interception_keep_setup_fallback() {
    for command in ["print", "print_setup"] {
        let mut help = Help::new(Kind::Notepad);
        let start = help.current.key();
        send(&mut help, Event::Command(command));
        assert!(help.print.visible());
        key(&mut help, Key::Escape);
        assert!(!help.print.visible());
        assert_eq!(help.current.key(), start);
    }
}

#[test]
fn print_active_topic_from_start_without_changing_view_or_history() {
    let mut help = Help::new(Kind::Notepad);
    // Exercise a real cross-project jump to a long, linked topic.
    let destination = topics::books()
        .iter()
        .filter(|book| book.id != help.original.id)
        .find_map(|book| {
            let topic = book.topics.iter().position(|topic| {
                let page = Page::build(topic, crate::printing::PAGE_W - 2 * crate::printing::DPI);
                page.height > crate::printing::PAGE_H && !page.links.is_empty()
            })?;
            Some(Place {
                book,
                topic,
                scroll: 0,
            })
        })
        .unwrap();
    help.jump(destination, true);
    let before = help.print_job().unwrap();
    assert!(before.len() > 1);
    assert!(help.page.borrow().is_none());
    let doc = before.finish().unwrap();
    assert_eq!(doc.title, destination.current().title);

    help.current.scroll = 106;
    help.focused = Some(0);
    help.notes.insert(help.current.key(), "Private note".into());
    let view = draw(&help, 0);
    // Borrowing the cache also checks that printing never replaces it.
    let cached = help.page.borrow();
    let after = help.print_job().unwrap().finish().unwrap();
    assert_eq!(after.pdf.len(), doc.pdf.len());
    assert!(after.pdf == doc.pdf);
    drop(cached);
    assert_eq!(help.current.key(), destination.key());
    assert_eq!(help.current.scroll, 106);
    assert_eq!(help.focused, Some(0));
    assert_eq!(help.back.len(), 1);
    assert_eq!(help.history.len(), 2);
    assert_eq!(checksum(&view, CLIENT), checksum(&draw(&help, 0), CLIENT));
}
