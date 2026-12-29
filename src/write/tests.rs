use super::*;

fn send(app: &mut Write, e: Event) -> Action {
    app.event(e, 600, 340)
}
fn cmd(app: &mut Write, s: &'static str) -> Action {
    send(app, Event::Command(s))
}
fn key(app: &mut Write, key: Key) {
    send(app, Event::Key(key, Mods::default()));
}
fn ctrl(app: &mut Write, c: char) {
    send(
        app,
        Event::Key(
            Key::Char(c),
            Mods {
                ctrl: true,
                ..Mods::default()
            },
        ),
    );
}
fn type_text(app: &mut Write, s: &str) {
    send(app, Event::Text(s.into()));
}
fn click(app: &mut Write, x: i32, y: i32, n: u8) {
    send(app, Event::Down(x, y, Mouse::Left, Mods::default(), n));
    send(app, Event::Up(x, y, Mouse::Left, Mods::default()));
}
fn plain(app: &Write) -> String {
    app.state.doc.text(0..app.state.doc.len())
}

// FNV-1a over 24-bit VGA words, clipped to the complete client at 32,64.
// The reference is a lossless 640x480 capture of the supplied WIN31 build.
// No screenshot data or original executable is needed by the application.
fn client_hash(app: &Write, ms: u64) -> u32 {
    let mut c = Canvas::new(640, 480);
    let r = Rect::new(32, 64, 600, 340);
    c.clear(GRAY);
    c.push_clip(r);
    app.draw(&mut c, r, !app.inactive_title(), ms);
    c.pop_clip();
    app.overlay(&mut c, r, ms);
    let mut hash = 0x811c9dc5u32;
    for y in r.y..r.bottom() {
        for x in r.x..r.right() {
            hash = (hash ^ c.get_pixel(x, y).unwrap()).wrapping_mul(0x01000193)
        }
    }
    hash
}

#[test]
fn vga_untitled_typing_and_ruler() {
    let mut app = Write::default();
    assert_eq!(client_hash(&app, 0), 0xe1948cc2);
    ctrl(&mut app, 'r');
    assert_eq!(client_hash(&app, 500), 0x4787921b);
    ctrl(&mut app, 'r');
    type_text(&mut app, "hello world");
    key(&mut app, Key::Enter);
    type_text(&mut app, "test");
    assert_eq!(client_hash(&app, 0), 0x9a346844);
}
#[test]
fn vga_dialogs() {
    for (which, ms, expected) in [
        ("page", 0, 0x852ae5a4),
        ("indents", 0, 0x1e1122ee),
        ("goto", 500, 0xb4c32c7c),
        ("find", 0, 0x18d71211),
        ("replace", 0, 0xade0e8f7),
        ("tabs", 0, 0xbc393f74),
        ("fonts", 0, 0x5d6f41f7),
    ] {
        let mut app = Write::default();
        if matches!(which, "goto" | "find" | "replace") {
            type_text(&mut app, "a")
        }
        cmd(&mut app, which);
        assert!(app.inactive_title());
        assert_eq!(client_hash(&app, ms), expected, "{which}");
        key(&mut app, Key::Escape);
        assert!(!app.inactive_title())
    }
}

#[test]
fn character_menu_and_trailing_spaces() {
    let mut app = Write::default();
    type_text(&mut app, "abc def");
    click(&mut app, 22, 12, 2);
    assert_eq!(app.selection(), 0..4);
    key(&mut app, Key::F(6));
    assert!(app.state.doc.units[..3].iter().all(|u| u.style.bold()));
    assert!(!app.state.doc.style(3).bold());
    ctrl(&mut app, 'a');
    ctrl(&mut app, 'b');
    assert!(app.state.doc.units.iter().all(|u| u.style.bold()));
    ctrl(&mut app, 'i');
    key(&mut app, Key::F(8));
    cmd(&mut app, "sub");
    let ch = app.state.doc.style(0);
    assert!(ch.bold() && ch.italic() && ch.underline() && ch.script() < 0);
    assert_eq!(ch.hps(), 16);
    cmd(&mut app, "super");
    assert_eq!(app.state.doc.style(0).hps(), 16);
    key(&mut app, Key::F(5));
    assert!(
        app.state
            .doc
            .units
            .iter()
            .all(|u| u.style == Chp::default())
    );
}
#[test]
fn typing_undo_clipboard_and_dirty_revisions() {
    let mut app = Write::default();
    ctrl(&mut app, 'u');
    type_text(&mut app, "on");
    type_text(&mut app, "e");
    assert!(app.dirty());
    ctrl(&mut app, 'z');
    assert_eq!(plain(&app), "");
    assert!(!app.dirty());
    ctrl(&mut app, 'y');
    ctrl(&mut app, 'a');
    let Action::Copy(text) = cmd(&mut app, "cut") else {
        panic!()
    };
    assert_eq!(text, "one");
    assert_eq!(plain(&app), "");
    assert!(matches!(cmd(&mut app, "paste"), Action::Paste));
    send(&mut app, Event::Paste(text));
    assert_eq!(plain(&app), "one");
    assert!(app.state.doc.style(0).underline());
    key(&mut app, Key::Enter);
    type_text(&mut app, "two");
    assert_eq!(app.plain_text(), b"one\r\ntwo")
}
#[test]
fn paragraphs_navigation_and_ruler_marks() {
    let mut a = Write::document("demo", "first\nsecond\nthird");
    a.select(0, 6);
    cmd(&mut a, "center");
    cmd(&mut a, "double");
    assert_eq!(a.state.doc.pap(0).align(), 1);
    assert_eq!(a.state.doc.pap(0).spacing(), 480);
    assert_eq!(a.state.doc.pap(6).align(), 0);
    a.select(7, 7);
    ctrl(&mut a, 'r');
    click(&mut a, SEL + 96, 32, 1);
    assert!(
        a.state
            .doc
            .paras
            .iter()
            .all(|p| p.pap.tabs().collect::<Vec<_>>() == [(1440, false)])
    );
    send(
        &mut a,
        Event::Down(SEL + 96, 32, Mouse::Left, Mods::default(), 1),
    );
    send(
        &mut a,
        Event::Up(SEL + 120, 75, Mouse::Left, Mods::default()),
    );
    assert!(a.pap().tabs().next().is_none());
    key(&mut a, Key::Home);
    assert_eq!(a.state.cp, 6);
    key(&mut a, Key::End);
    assert_eq!(a.state.cp, 12);
    key(&mut a, Key::Down);
    assert_eq!(a.state.cp, a.state.doc.len());
}
#[test]
fn search_replace_wildcards_and_capitalization() {
    let mut app = Write::document("demo", "Cat cats CAT\ncat CAT");
    ctrl(&mut app, 'f');
    type_text(&mut app, "c?t");
    key(&mut app, Key::Enter);
    assert_eq!(app.selection(), 0..3);
    key(&mut app, Key::Escape);
    key(&mut app, Key::F(3));
    assert_eq!(app.selection(), 4..7);
    ctrl(&mut app, 'h');
    type_text(&mut app, "cat");
    key(&mut app, Key::Tab);
    type_text(&mut app, "dog");
    click(&mut app, 72, 154, 1);
    click(&mut app, 379, 143, 1);
    key(&mut app, Key::Escape);
    assert_eq!(plain(&app), "Dog cats DOG\ndog DOG");
    ctrl(&mut app, 'z');
    assert_eq!(plain(&app), "Cat cats CAT\ncat CAT");
    app.find = "^pcat^w".into();
    app.whole = false;
    app.find_next(false);
    assert_eq!(app.selection(), 12..17);
}
#[test]
fn raw_wri_fkp_boundaries_and_ansi_round_trip() {
    let mut doc = Doc::default();
    for i in 1..=84 {
        doc.face_index(&format!("Test Font {i}")).unwrap();
    }
    doc.replace(
        0..0,
        Write::units(&"Hello €“å”\n".repeat(500), Chp::default()),
    )
    .unwrap();
    for (i, u) in doc.units.iter_mut().enumerate() {
        u.style.apply(CharLook::Font(i % 85, (i % 20 + 11) as u8));
        u.style.apply(CharLook::Italic(i % 2 != 0));
    }
    for (i, p) in doc.paras.iter_mut().enumerate() {
        p.pap.apply(ParaLook::Align((i % 4) as u8));
        p.pap.apply(ParaLook::Tab(0, 720 + i as i32, true));
        p.pap.apply(ParaLook::Indents(720, -360, 360));
    }
    doc.set_page(9, 1440, 1440, 720, 720);
    let bytes = wri::save(&doc).unwrap();
    assert_eq!(bytes.len() % 128, 0);
    assert_eq!(&bytes[..6], &[0x31, 0xbe, 0, 0, 0, 0xab]);
    assert_eq!(&bytes[128..140], b"Hello \x80\x93\xe5\x94\r\n");
    assert_eq!(wri::open(&bytes).unwrap(), doc);
    assert_eq!(
        wri::open(&wri::save(&Doc::default()).unwrap()).unwrap(),
        Doc::default()
    );
}
#[test]
fn damaged_unsupported_and_unrepresentable_files_are_rejected() {
    let doc = Write::document("test.wri", "hello\nworld").state.doc;
    let full = wri::save(&doc).unwrap();
    for cut in 0..full.len() {
        assert!(wri::open(&full[..cut]).is_err())
    }
    for offset in [
        0,
        4,
        14,
        18,
        20,
        22,
        24,
        26,
        28,
        96,
        98,
        256 + 127,
        384 + 127,
    ] {
        let mut b = full.clone();
        b[offset] = 255;
        assert!(wri::open(&b).is_err(), "offset {offset}");
    }
    let mut ole = full.clone();
    ole[0] = 0x32;
    assert!(wri::open(&ole).is_err());
    let unencodable = Write::document("demo", "🇦🇺").state.doc;
    assert!(wri::save(&unencodable).is_err());
}
#[test]
fn bundled_markers_only_apply_to_readme() {
    let mut app = Write::document("README.WRI", "# Title\n## Heading\nBody");
    assert_eq!(plain(&app), "Title\nHeading\nBody");
    assert_eq!(app.state.doc.style(0).hps(), 24);
    assert_eq!(app.state.doc.style(6).hps(), 22);
    assert!(!app.state.doc.style(14).bold());
    assert!(!app.dirty());
    assert!(app.path().is_none());
    app.new_document();
    type_text(&mut app, "# text");
    assert_eq!(plain(&app), "# text")
}
#[test]
fn file_save_failure_and_undo_are_transactional() {
    let dir = std::env::temp_dir().join(format!(
        "write-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&dir).unwrap();
    let (good, bad, txt) = (
        dir.join("doc.wri"),
        dir.join("bad.wri"),
        dir.join("doc.txt"),
    );
    let mut a = Write::default();
    ctrl(&mut a, 'b');
    type_text(&mut a, "sample");
    a.save(&good).unwrap();
    assert!(!a.dirty());
    let bytes = std::fs::read(&good).unwrap();
    a.load(&good).unwrap();
    a.save(&good).unwrap();
    assert_eq!(std::fs::read(&good).unwrap(), bytes);
    std::fs::write(&bad, [0u8; 128]).unwrap();
    assert!(a.load(&bad).is_err());
    assert_eq!(plain(&a), "sample");
    assert_eq!(a.path(), Some(good.as_path()));
    assert!(a.save(&txt).is_err());
    assert!(!txt.exists());
    a.export("write_text", &txt).unwrap();
    assert_eq!(std::fs::read(&txt).unwrap(), b"sample");
    type_text(&mut a, "😀");
    assert!(a.save(&good).is_err());
    assert_eq!(std::fs::read(&good).unwrap(), bytes);
    assert!(a.dirty());
    ctrl(&mut a, 'z');
    assert!(!a.dirty());
    assert_eq!(plain(&a), "sample");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn vga_running_heads_and_header_round_trip() {
    let mut a = Write::default();
    for (cmd_name, ms, hash) in [("header", 500, 0x050b92e6), ("footer", 0, 0x78e7686a)] {
        cmd(&mut a, cmd_name);
        assert_eq!(client_hash(&a, ms), hash, "{cmd_name}");
        key(&mut a, Key::Escape);
        assert!(!a.dirty())
    }
    type_text(&mut a, "body");
    a.select(1, 3);
    cmd(&mut a, "header");
    type_text(&mut a, "Title");
    key(&mut a, Key::Enter);
    type_text(&mut a, "Sheet ");
    click(&mut a, 169, 220, 1); // insert page number
    click(&mut a, 381, 194, 1); // first page
    click(&mut a, 400, 221, 1); // return
    assert_eq!(a.selection(), 1..3);
    cmd(&mut a, "footer");
    type_text(&mut a, "footer");
    click(&mut a, 400, 221, 1);
    assert_eq!(plain(&a), "body");
    let doc = &a.state.doc;
    assert_eq!(doc.heads.len(), 2);
    let h = doc.head(false).unwrap();
    assert!(h.first_page());
    assert!(h.units.iter().copied().any(is_page_number));
    let raw = wri::save(doc).unwrap();
    let result = wri::open(&raw).unwrap();
    assert_eq!(&result, doc);
    ctrl(&mut a, 'z');
    assert!(a.state.doc.head(true).is_none());
    ctrl(&mut a, 'y');
    assert!(a.state.doc.head(true).is_some());
}

pub(super) fn sample_picture() -> Doc {
    // PICINFOX for a two-color 4x3 image. Include multiple CHPs within
    // the raw row data, a layout also found in APPS/WRITE/FILESPEC.WRI.
    let mut raw = vec![0; 46];
    for (i, v) in [
        (0, 227u16),
        (14, 6),
        (18, 4),
        (20, 3),
        (22, 2),
        (24, 0x0101),
        (30, 40),
        (32, 6),
        (36, 1000),
        (38, 1000),
    ] {
        raw[i..i + 2].copy_from_slice(&v.to_le_bytes())
    }
    raw[40..].copy_from_slice(&[0x6f, 255, 0x9f, 255, 0x6f, 255]);
    let ch = Chp::default();
    let mut other = ch;
    other.apply(CharLook::Bold(true));
    let pic = Picture {
        raw,
        runs: vec![(40, ch), (46, other)],
        offset: 0,
        width: 4,
        height: 3,
        stride: 2,
        bits: 40,
        dx: 4,
        dy: 3,
    };
    let mut d = Doc {
        pictures: vec![pic].into(),
        ..Doc::default()
    };
    d.replace(
        0..0,
        vec![Unit {
            ch: '\u{fffc}',
            picture: 1,
            style: ch,
        }],
    )
    .unwrap();
    d.replace(1..1, Write::units("after", ch)).unwrap();
    d
}
#[test]
fn bitmap_is_atomic_and_payload_survives_intervening_text_edits() {
    let original = sample_picture();
    let raw = wri::save(&original).unwrap();
    let doc = wri::open(&raw).unwrap();
    assert_eq!(doc, original);
    let mut a = Write::from_doc(doc, "bitmap.wri".into());
    let mut c = Canvas::new(600, 340);
    a.draw(&mut c, Rect::new(0, 0, 600, 340), false, 0);
    assert_eq!(c.get_pixel(SEL, TOP), Some(BLACK));
    assert_eq!(c.get_pixel(SEL + 1, TOP), Some(WHITE));
    assert_eq!(c.get_pixel(SEL, TOP + 1), Some(WHITE));
    assert_eq!(c.get_pixel(SEL + 1, TOP + 1), Some(BLACK));
    assert!(matches!(
        send(&mut a, Event::Text("middle".into())),
        Action::Message(..)
    ));
    assert!(!a.dirty());
    type_text(&mut a, "before\n");
    let saved = wri::save(&a.state.doc).unwrap();
    let loaded = wri::open(&saved).unwrap();
    assert_eq!(a.state.doc, loaded);
    assert_eq!(loaded.pictures[0], original.pictures[0]);
    let mut damaged = raw.clone();
    damaged[128 + 24] = 4;
    assert!(wri::open(&damaged).is_err());
    damaged = raw;
    damaged[128 + 32] = 255;
    assert!(wri::open(&damaged).is_err())
}
#[test]
fn picture_commands_change_only_the_header_and_are_undoable() {
    let mut a = Write::from_doc(sample_picture(), "demo".into());
    click(&mut a, SEL + 1, TOP + 1, 1);
    assert!(a.selected_picture().is_some());
    cmd(&mut a, "move");
    key(&mut a, Key::Right);
    key(&mut a, Key::Enter);
    assert_eq!(a.selected_picture().unwrap().offset, 120);
    cmd(&mut a, "size");
    key(&mut a, Key::Right);
    key(&mut a, Key::Enter);
    assert_eq!(a.selected_picture().unwrap().dx, 12);
    assert_eq!(
        wri::open(&wri::save(&a.state.doc).unwrap()).unwrap(),
        a.state.doc
    );
    ctrl(&mut a, 'z');
    assert_eq!(a.selected_picture().unwrap().dx, 4);
    ctrl(&mut a, 'z');
    assert_eq!(a.state.doc, sample_picture())
}
#[test]
fn wrapped_end_and_home_preserve_the_visual_line() {
    let mut a = Write::document("demo", &"word ".repeat(100));
    assert!(a.layout.lines.len() > 2);
    key(&mut a, Key::End);
    assert_eq!(a.state.cp, a.layout.lines[0].end);
    assert_eq!(a.caret_index(), 0);
    key(&mut a, Key::Home);
    assert_eq!(a.state.cp, 0);
    key(&mut a, Key::Down);
    assert_eq!(a.state.cp, a.layout.lines[1].start)
}
#[test]
fn clipboard_font_table_remapping_survives_undo() {
    let mut a = Write::default();
    type_text(&mut a, "a");
    cmd(&mut a, "fonts");
    type_text(&mut a, "Times New Roman");
    key(&mut a, Key::Enter);
    type_text(&mut a, "b");
    a.select(1, 2);
    let Action::Copy(text) = cmd(&mut a, "copy") else {
        panic!()
    };
    ctrl(&mut a, 'z');
    ctrl(&mut a, 'z');
    assert_eq!(a.state.doc.fonts.len(), 1);
    send(&mut a, Event::Paste(text));
    assert_eq!(
        a.state.doc.fonts[a.state.doc.style(0).font()].name,
        "Times New Roman"
    )
}
#[test]
fn decimal_stops_and_page_numbers_are_preserved() {
    let mut a = Write::document("report.wri", "\t12.34\n\t1.0\x0cnext");
    cmd(&mut a, "tabs");
    type_text(&mut a, "1.50");
    click(&mut a, 140, 108, 1);
    key(&mut a, Key::Enter);
    assert_eq!(a.layout.lines[0].screen_x(3), 144);
    assert_eq!(a.layout.lines[1].screen_x(9), 144);
    cmd(&mut a, "page");
    type_text(&mut a, "7");
    key(&mut a, Key::Enter);
    assert_eq!(a.layout.lines[0].page, 7);
    assert_eq!(a.layout.lines[2].page, 8);
    key(&mut a, Key::F(4));
    type_text(&mut a, "8");
    key(&mut a, Key::Enter);
    assert_eq!(a.state.cp, a.layout.lines[2].start);
    assert_eq!(
        wri::open(&wri::save(&a.state.doc).unwrap()).unwrap(),
        a.state.doc
    )
}

#[test]
fn sparse_page_table_remaps_crlf_graphics_and_body_offsets() {
    let mut a = Write::document("demo", "A\nB\x0cC\nD");
    cmd(&mut a, "header");
    type_text(&mut a, "Top");
    a.finish_running(false).unwrap();
    cmd(&mut a, "repaginate");
    assert_eq!(a.state.doc.pages, vec![(1, 0), (2, 4)]);
    a.select(0, 0);
    type_text(&mut a, "line\n");
    assert_eq!(a.state.doc.pages, vec![(1, 0), (2, 9)]);
    let bytes = wri::save(&a.state.doc).unwrap();
    assert_eq!(wri::open(&bytes).unwrap(), a.state.doc);
    let mut doc = sample_picture();
    doc.pages = vec![(1, 0), (5, 1), (8, 4)];
    assert_eq!(wri::open(&wri::save(&doc).unwrap()).unwrap(), doc)
}

#[test]
fn cursor_hit_testing_and_scroll_repeat() {
    let mut a = Write::document("demo", &"line\n".repeat(200));
    assert_eq!(a.cursor(29, 20), Cursor::Text);
    assert_eq!(a.cursor(590, 20), Cursor::Arrow);
    assert_eq!(a.cursor(29, 335), Cursor::Arrow);
    send(
        &mut a,
        Event::Down(590, 319, Mouse::Left, Mods::default(), 1),
    );
    assert_eq!(a.y, 16);
    send(&mut a, Event::Tick(500));
    assert_eq!(a.y, 32);
    send(&mut a, Event::Up(590, 319, Mouse::Left, Mods::default()));
    send(&mut a, Event::Tick(600));
    assert_eq!(a.y, 32)
}

#[test]
fn vga_rich_document_written_by_rust_opened_by_original_write() {
    // Generated via Write::save and opened in the supplied Windows 3.1
    // build. Its full client had the following hash with the caret on.
    let mut a = Write::document(
        "RICH.WRI",
        "# PlausibleOS\n\n## Back in Write\nThis document came from the native Rust port.\n",
    );
    cmd(&mut a, "center");
    let bytes = wri::save(&a.state.doc).unwrap();
    let reopened = Write::from_doc(wri::open(&bytes).unwrap(), "RICH.WRI".into());
    assert_eq!(client_hash(&reopened, 0), 0xc16f33de);
}
