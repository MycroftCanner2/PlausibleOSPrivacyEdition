use plausibleos::{api::*, desktop::Desktop, gdi::*};
fn save(c: &Canvas, path: &str) {
    let img = image::RgbImage::from_fn(c.w as u32, c.h as u32, |x, y| {
        let [_, r, g, b] = c.pixels[(x + y * c.w as u32) as usize].to_be_bytes();
        image::Rgb([r, g, b])
    });
    std::fs::create_dir_all("target/screens").unwrap();
    img.save(path).unwrap();
}
fn compare(d: &mut Desktop, name: &str) -> usize {
    compare_frame(d.render(), name)
}
fn compare_frame(c: &Canvas, name: &str) -> usize {
    let img = image::open(format!("tests/vga/{name}_clean.png"))
        .unwrap()
        .to_rgb8();
    assert_eq!((c.w, c.h), (640, 480));
    assert_eq!(img.dimensions(), (640, 480));
    let mut rect = (640, 480, 0, 0);
    let mut bad = 0;
    for (x, y, p) in img.enumerate_pixels() {
        let [_, r, g, b] = c.pixels[(y * 640 + x) as usize].to_be_bytes();
        if [r, g, b] != p.0 {
            bad += 1;
            rect = (rect.0.min(x), rect.1.min(y), rect.2.max(x), rect.3.max(y));
        }
    }
    println!("{name}: {bad} differing pixels {rect:?}");
    if bad > 0 || std::env::var_os("SAVE_SCREENS").is_some() {
        save(c, &format!("target/screens/{name}.png"))
    }
    bad
}
fn key(d: &mut Desktop, k: Key, m: Mods) {
    d.event(Input::Key(k, m));
}
fn alt(d: &mut Desktop, ch: char) {
    key(
        d,
        Key::Char(ch),
        Mods {
            alt: true,
            ..Default::default()
        },
    )
}
#[test]
fn vga() {
    let mut d = Desktop::new(640, 480);
    let mut n = compare(&mut d, "stockvga");
    for (ch, name) in [
        ('f', "stockfile"),
        ('o', "stockoptions"),
        ('w', "stockwindow"),
        ('h', "stockhelp"),
    ] {
        alt(&mut d, ch);
        n += compare(&mut d, name);
        key(&mut d, Key::Escape, Mods::default());
    }
    alt(&mut d, 'w');
    key(&mut d, Key::Char('3'), Mods::default());
    n += compare(&mut d, "stockacc");
    for (kind, name) in [
        (Kind::Notepad, "np"),
        (Kind::Paint, "paint"),
        (Kind::Calc, "calc"),
    ] {
        let mut d = Desktop::standalone(kind);
        if kind == Kind::Notepad {
            d.event(Input::Tick(550));
        }
        d.event(Input::Move(320, 240, Mods::default()));
        n += compare(&mut d, name);
        if kind == Kind::Calc {
            alt(&mut d, 'v');
            key(&mut d, Key::Char('s'), Mods::default());
            n += compare(&mut d, "sci")
        }
    }
    for (kind, name) in [
        (Kind::Notepad, "stocknp"),
        (Kind::Paint, "stockpaint"),
        (Kind::Calc, "stockcalculator"),
        (Kind::Control, "stockcontrol"),
        (Kind::Clipboard, "stockclip"),
    ] {
        let mut d = Desktop::new(640, 480);
        if !matches!(kind, Kind::Control | Kind::Clipboard) {
            alt(&mut d, 'w');
            key(&mut d, Key::Char('3'), Mods::default());
        }
        d.launch(kind);
        d.event(Input::Move(320, 240, Mods::default()));
        if kind == Kind::Notepad {
            d.event(Input::Tick(550));
        }
        n += compare(&mut d, name);
    }
    let mut d = Desktop::new(640, 480);
    alt(&mut d, 'f');
    key(&mut d, Key::Char('r'), Mods::default());
    n += compare(&mut d, "stockrun2");
    for (kind, name) in [
        (Kind::Pif, "pif"),
        (Kind::Print, "print"),
        (Kind::Clipboard, "clip"),
        (Kind::Control, "ctrlres"),
        (Kind::Cardfile, "cards"),
        (Kind::Recorder, "recorder"),
        (Kind::Terminal, "tty"),
        (Kind::Packager, "packfull"),
        (Kind::MediaPlayer, "wavemedia"),
        (Kind::SoundRecorder, "wavesound"),
    ] {
        let mut d = Desktop::standalone(kind);
        n += compare(&mut d, name);
    }
    for (kind, name) in [
        (Kind::Pif, "stockpif"),
        (Kind::Print, "stockprint"),
        (Kind::Write, "stockwm"),
    ] {
        let mut d = Desktop::new(640, 480);
        if kind == Kind::Write {
            alt(&mut d, 'w');
            key(&mut d, Key::Char('3'), Mods::default());
        }
        d.launch(kind);
        n += compare(&mut d, name);
    }
    let mut d = Desktop::standalone(Kind::Write);
    n += compare(&mut d, "write");
    let mut d = Desktop::new(640, 480);
    alt(&mut d, '-');
    n += compare(&mut d, "stocksystem");
    key(&mut d, Key::Char('x'), Mods::default());
    n += compare(&mut d, "stockmax");
    let mut d = Desktop::new(640, 480);
    key(
        &mut d,
        Key::Char('m'),
        Mods {
            cmd: true,
            ..Mods::default()
        },
    );
    n += compare(&mut d, "stockbkg");
    let mut d = Desktop::new(640, 480);
    alt(&mut d, 'f');
    key(&mut d, Key::Char('x'), Mods::default());
    n += compare(&mut d, "stockexit");
    let mut d = Desktop::standalone(Kind::Notepad);
    d.event(Input::Text("hi".into()));
    alt(&mut d, 'f');
    key(&mut d, Key::Char('x'), Mods::default());
    n += compare(&mut d, "npdirty");
    assert_eq!(n, 0)
}

#[test]
fn user_build_with_pointer() {
    let mut d = Desktop::new(640, 480);
    let c = &mut d.render().clone();
    plausibleos::pointer::draw_cursor(c, 320, 240, Cursor::Arrow);
    if std::env::var_os("SAVE_SCREENS").is_some() {
        save(c, "target/screens/desktop_pointer.png")
    }
    let img = image::open("tests/vga/desktop_pointer.png")
        .unwrap()
        .to_rgb8();
    assert_eq!(img.dimensions(), (640, 480));
    for (expected, &pixel) in img.pixels().zip(&c.pixels) {
        assert_eq!(expected.0, pixel.to_be_bytes()[1..]);
    }
}

// Match the original, silent WAV inputs without depending on external files
// or audio devices. The old SB2 driver accepted mono 11 kHz unsigned PCM.
fn silent_wave(path: &std::path::Path, rate: u32, bits: u16) {
    let bps = rate * u32::from(bits / 8);
    let size = 6 * bps;
    let mut buf = Vec::with_capacity(44 + size as usize);
    buf.extend_from_slice(b"RIFF");
    buf.extend_from_slice(&(size + 36).to_le_bytes());
    buf.extend_from_slice(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    for n in [rate, bps] {
        buf.extend_from_slice(&n.to_le_bytes());
    }
    for n in [bits / 8, bits] {
        buf.extend_from_slice(&n.to_le_bytes());
    }
    buf.extend_from_slice(b"data");
    buf.extend_from_slice(&size.to_le_bytes());
    buf.resize(44 + size as usize, if bits == 8 { 128 } else { 0 });
    std::fs::write(path, buf).unwrap();
}

#[test]
fn loaded_media() {
    let root = std::env::temp_dir().join(format!("plausible-wave-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let mut n = 0;
    for (kind, file, rate, bits, name) in [
        (
            Kind::MediaPlayer,
            "CHECK.WAV",
            22050,
            16,
            "waveplayerloaded",
        ),
        (Kind::SoundRecorder, "CHECK11.WAV", 11025, 8, "waverec11"),
    ] {
        let path = root.join(file);
        silent_wave(&path, rate, bits);
        let mut d = Desktop::standalone(kind);
        key(
            &mut d,
            Key::Char('o'),
            Mods {
                ctrl: true,
                ..Mods::default()
            },
        );
        d.event(Input::Opened(Some(path.clone())));
        n += compare(&mut d, name);
        if kind == Kind::MediaPlayer {
            alt(&mut d, 's');
            n += compare(&mut d, "waveplayerscale");
            key(&mut d, Key::Char('t'), Mods::default());
            n += compare(&mut d, "waveplayertime");
        }
        std::fs::remove_file(path).unwrap();
    }
    std::fs::remove_dir(root).unwrap();
    assert_eq!(n, 0);
}

fn sequence(d: &mut Desktop, keys: &str) {
    for k in keys.split_whitespace() {
        if let Some(ch) = k.strip_prefix("alt-") {
            alt(d, ch.chars().next().unwrap());
            continue;
        }
        let keycode = match k {
            "space" => Key::Space,
            "insert" => Key::Insert,
            "delete" => Key::Delete,
            "home" => Key::Home,
            "end" => Key::End,
            "f4" => Key::F(4),
            "f6" => Key::F(6),
            "f7" => Key::F(7),
            "f8" => Key::F(8),
            "f10" => Key::F(10),
            "left" => Key::Left,
            "right" => Key::Right,
            "up" => Key::Up,
            "down" => Key::Down,
            "tab" => Key::Tab,
            "enter" => Key::Enter,
            "esc" => Key::Escape,
            s if s.len() == 1 => Key::Char(s.chars().next().unwrap()),
            _ => panic!("unrecognized key {k}"),
        };
        key(d, keycode, Mods::default());
        if let Key::Char(ch) = keycode {
            d.event(Input::Text(ch.to_string()));
        }
        if keycode == Key::Space {
            d.event(Input::Text(" ".into()));
        }
    }
}

#[test]
fn system_menus() {
    let mut n = 0;
    for (name, keys) in [
        ("npsystem", "f10 left down"),
        ("npmove", "f10 left down m right down"),
        ("npsize", "f10 left down s right right down down"),
        ("stockparentmove", "f10 left left down m right down"),
        ("stockparentupleft", "f10 left left down m left up"),
        ("stockparentsize", "f10 left left down s right right"),
        (
            "stocknpparentmove",
            "f10 w 3 n enter f10 left down m right down",
        ),
        (
            "stocknpparentsize",
            "f10 w 3 n enter f10 left down s right right",
        ),
        ("npmaxsys", "f10 left down x f10 left down"),
        ("npiconsys", "f10 left down n f10 down"),
        ("npswitch", "f10 left down w"),
        ("stockparentsys", "f10 left left down"),
        ("stockparenticon", "f10 left left down n f10 down"),
        ("stockparenttask", "f10 left left down w"),
        ("stockparentmoved", "f10 left left down m right down enter"),
        ("stocknpsystem", "f10 w 3 n enter f10 left down"),
        ("stocknpswitch", "f10 w 3 n enter f10 left down w"),
    ] {
        let mut d = if name.starts_with("stock") {
            Desktop::new(640, 480)
        } else {
            Desktop::standalone(Kind::Notepad)
        };
        sequence(&mut d, keys);
        if !name.starts_with("stocknpparent") {
            d.event(Input::Tick(550));
        }
        n += compare(&mut d, name);
    }
    assert_eq!(n, 0)
}

/// Additional original captures with a fixed keyboard sequence. The
/// timestamp selects the recorded caret phase. When Windows itself
/// displays a cursor, composite the live VGA pointer at its hotspot.
#[test]
fn keyboard_workflows() {
    let mut n = 0;
    for (kind, name, keys, ms, pointer) in [
        (
            Kind::Control,
            "ctrlresColorTuned",
            "enter tab space",
            0,
            false,
        ),
        (Kind::Control, "ctrlresDeskMenus", "f10 s", 0, false),
        (Kind::Control, "ctrlresMyColor", "enter", 0, false),
        (Kind::Control, "ctrlresMySound", "f10 s s", 0, false),
        (Kind::Control, "ctrlresRight", "f10 s right", 0, false),
        (Kind::Calc, "helpcalc", "f10 h c", 550, false),
        (Kind::Calc, "helpcalcsearch", "f10 h s", 550, false),
        (Kind::Calc, "helpcalctopic", "f10 h c tab enter", 550, false),
        (Kind::Paint, "helppaintsearch", "f10 h s", 550, true),
        (Kind::Notepad, "helphelp", "f10 h h", 550, false),
        (Kind::Notepad, "helpnp", "f10 h c", 550, false),
        (Kind::Notepad, "helpnpbook", "f10 h c f10 b", 550, false),
        (Kind::Notepad, "helpnpbookmark", "f10 h c f10 m", 550, false),
        (Kind::Notepad, "helpnpcopy", "f10 h c f10 e c", 550, false),
        (Kind::Notepad, "helpnpdefine", "f10 h c f10 m d", 550, false),
        (Kind::Notepad, "helpnpedit", "f10 h c f10 e", 550, false),
        (Kind::Notepad, "helpnpfile", "f10 h c f10 f", 550, false),
        (Kind::Notepad, "helpnpfirsthist", "f10 h c t", 550, false),
        (
            Kind::Notepad,
            "helpnphist",
            "f10 h c tab tab enter t",
            550,
            false,
        ),
        (
            Kind::Notepad,
            "helpnphistory",
            "f10 h c tab tab enter y",
            550,
            false,
        ),
        (Kind::Notepad, "helpnphmenu", "f10 h c f10 h", 550, false),
        (Kind::Notepad, "helpnpsearch", "f10 h s", 550, false),
        (
            Kind::Notepad,
            "helpnpsearchdate",
            "f10 h s d a t e enter",
            550,
            false,
        ),
        (Kind::Notepad, "helpnptab", "f10 h c tab", 550, false),
        (Kind::Paint, "helppaint", "f10 h c", 550, true),
        (Kind::Notepad, "npf10", "f10 f", 0, false),
        (Kind::Notepad, "npmenus", "f10 s f", 550, false),
        (Kind::Notepad, "nppage", "f10 f t", 550, false),
        (Kind::Notepad, "npprint", "f10 f r", 550, true),
        (
            Kind::Notepad,
            "npswitchdown",
            "f10 left down w down",
            0,
            false,
        ),
        (
            Kind::Notepad,
            "npswitchsys",
            "f10 left down w down tab tab f10 down",
            0,
            false,
        ),
        (
            Kind::Notepad,
            "npswitchtab",
            "f10 left down w down tab",
            0,
            false,
        ),
        (
            Kind::Notepad,
            "npswitchtab2",
            "f10 left down w down tab tab",
            0,
            false,
        ),
        (
            Kind::Notepad,
            "nptaskmoved",
            "f10 left down w f10 down m right down enter",
            0,
            false,
        ),
        (
            Kind::Notepad,
            "nptext",
            "h e l l o space w o r l d enter t e s t",
            550,
            false,
        ),
        (Kind::Notepad, "npwrap", "f10 e w", 0, false),
        (Kind::Paint, "pbbrush", "f10 o b", 550, true),
        (Kind::Paint, "pbfile", "f10 f", 550, true),
        (Kind::Paint, "pbfnttab", "tab f10 t f", 550, false),
        (Kind::Paint, "pbimage", "f10 o i", 550, true),
        (Kind::Paint, "pbopts", "f10 o", 550, true),
        (
            Kind::Pif,
            "pifadv",
            "tab tab tab tab tab tab tab tab tab tab tab tab tab tab tab space",
            0,
            false,
        ),
        (Kind::Pif, "pifstandard", "f10 m s enter", 550, false),
        (Kind::Manager, "stockcopy", "f8", 0, false),
        (Kind::Manager, "stockdel", "delete", 0, false),
        (Kind::Manager, "stockdrop", "f7 f4", 0, false),
        (Kind::Manager, "stockgrp", "f10 f n up enter", 0, false),
        (Kind::Manager, "stockhelpcontents", "f10 h c", 550, false),
        (
            Kind::Manager,
            "stockhelpmin",
            "f10 h c f10 left down n",
            550,
            false,
        ),
        (Kind::Manager, "stockhelpsearch", "f10 h s", 550, false),
        (Kind::Manager, "stockhelptab", "f10 h c tab", 550, false),
        (
            Kind::Manager,
            "stockhelptopic",
            "f10 h c tab enter",
            550,
            false,
        ),
        (Kind::Manager, "stockmove", "f7", 0, false),
        (Kind::Manager, "stocknew", "f10 f n", 0, false),
        (Kind::Manager, "stocknpi", "f10 f n enter", 0, false),
        (Kind::Manager, "stockpropc", "f10 f p", 0, false),
        (Kind::Write, "wfind", "a f10 n f", 0, false),
        (Kind::Write, "wfonts", "f10 c f", 0, false),
        (Kind::Write, "wfooter", "f10 d f", 0, false),
        (Kind::Write, "wgo", "a f4", 550, false),
        (Kind::Write, "wheader", "f10 d h", 550, false),
        (Kind::Write, "windent", "f10 p i", 0, false),
        (Kind::Write, "wlayout", "f10 d p", 0, false),
        (
            Kind::Write,
            "wmenu",
            "f10 f right right right right right right",
            0,
            false,
        ),
        (Kind::Write, "wreplace", "a f10 n e", 0, false),
        (Kind::Write, "wruler", "f10 d r", 550, false),
        (Kind::Write, "wtabs", "f10 d t", 0, false),
        (
            Kind::Write,
            "wtype",
            "h e l l o space w o r l d enter t e s t",
            0,
            false,
        ),
    ] {
        let mut d = Desktop::standalone(kind);
        d.event(Input::Move(320, 240, Mods::default()));
        sequence(&mut d, keys);
        if ms > 0 {
            d.event(Input::Tick(ms));
        }
        if pointer {
            let cursor = d.cursor(320, 240);
            let mut c = d.render().clone();
            plausibleos::pointer::draw_cursor(&mut c, 320, 240, cursor);
            n += compare_frame(&c, name);
        } else {
            n += compare(&mut d, name);
        }
    }
    assert_eq!(n, 0);
}
