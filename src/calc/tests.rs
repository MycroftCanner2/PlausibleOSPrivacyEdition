use super::*;

fn send(calc: &mut Calc, e: Event) -> Action {
    let (w, h) = if calc.engine.scientific {
        (480, 297)
    } else {
        (259, 229)
    };
    calc.event(e, w, h)
}
fn text(calc: &mut Calc, s: &str) {
    send(calc, Event::Text(s.to_owned()));
}
fn key(calc: &mut Calc, k: Key) {
    send(calc, Event::Key(k, Mods::default()));
}
fn ctrl(calc: &mut Calc, ch: char) -> Action {
    send(
        calc,
        Event::Key(
            Key::Char(ch),
            Mods {
                ctrl: true,
                ..Mods::default()
            },
        ),
    )
}
fn scientific() -> Calc {
    let mut c = Calc::default();
    assert!(matches!(
        send(&mut c, Event::Command("scientific")),
        Action::ResizeClient(480, 297)
    ));
    c
}
fn click(calc: &mut Calc, x: i32, y: i32) {
    send(calc, Event::Down(x, y, Mouse::Left, Mods::default(), 1));
    send(calc, Event::Up(x, y, Mouse::Left, Mods::default()));
}

// Reference values computed from every RGB byte of the client rectangle
// (155,149,259,229) or (155,149,480,297) of the source-built CALC.EXE
// at 640×480, VGA System font and NOMOUSE.DRV. No framebuffer is embedded.
fn frame_hash(c: &Calc) -> u64 {
    let (w, h) = if c.engine.scientific {
        (480, 297)
    } else {
        (259, 229)
    };
    let mut canvas = Canvas::new(w, h);
    c.draw(&mut canvas, Rect::new(0, 0, w, h), true, 100);
    hash_rect(&canvas, Rect::new(0, 0, w, h))
}

fn hash_rect(c: &Canvas, rect: Rect) -> u64 {
    (rect.y..rect.bottom())
        .flat_map(|y| &c.pixels[(y * c.w + rect.x) as usize..(y * c.w + rect.right()) as usize])
        .flat_map(|p| p.to_be_bytes().into_iter().skip(1))
        .fold(0xcbf2_9ce4_8422_2325, |hash, b| {
            (hash ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
        })
}

#[test]
fn original_vga_standard_client() {
    let mut c = Calc::default();
    assert_eq!(frame_hash(&c), 0x4d3e7d3e7b6c7847);
    text(&mut c, "123");
    assert_eq!(frame_hash(&c), 0xa0e5335999a61cf0);
    for (seq, want) in [
        ("7+8=", 0xf41c101b7cca1cbe),
        ("3+4*5=", 0x9e7586a0e23b1a1b),
        ("7+8==", 0xc3ce893a3d984a8e),
        ("2/3=", 0xc16ec25332ded24f),
        ("1.20", 0x2be4ba32c5823c13),
        ("9/0=", 0x74f32cd2bad10c99),
    ] {
        key(&mut c, Key::Escape);
        text(&mut c, seq);
        assert_eq!(frame_hash(&c), want, "{} -> {}", seq, c.display());
    }
}

#[test]
fn original_vga_scientific_client() {
    let mut c = scientific();
    assert_eq!(frame_hash(&c), 0xd9e42f06b14ab5dc);
    text(&mut c, "123");
    key(&mut c, Key::F(5));
    key(&mut c, Key::F(4));
    text(&mut c, "ih");
    assert_eq!(frame_hash(&c), 0xacf0889d2ae8e9e6);
    key(&mut c, Key::F(6));
    for (seq, want) in [
        ("2+3*4=", 0x0d19f9e83ab0100d),
        ("90s", 0x3737e32ce9008cf6),
        ("90t7", 0xf6c64a168a8c0df3),
        ("0l", 0xf6c64a168a8c0df3),
        ("171r", 0x25d91004e127a20a),
        ("2x", 0xbe80708113f6283a),
        ("2x3", 0x511dad8d09d58bf9),
        ("32v", 0x6c6df8ca98dfb0e7),
    ] {
        key(&mut c, Key::Escape);
        text(&mut c, seq);
        assert_eq!(frame_hash(&c), want, "{} -> {}", seq, c.display());
    }
}

#[test]
fn standard_mouse_dispatch_and_hit_boundaries() {
    let mut c = Calc::default();
    // 7 * 6 =, using the centers of original Win16 buttons.
    for (x, y) in [(67, 86), (193, 122), (151, 122), (235, 194)] {
        click(&mut c, x, y)
    }
    assert_eq!(c.display(), "42.");
    assert_eq!(layout::hit(false, 6, 40), Some(Clear));
    assert_eq!(layout::hit(false, 56, 68), Some(Clear));
    assert_eq!(layout::hit(false, 57, 68), None);
    assert_eq!(layout::hit(false, 45, 73), None);
    assert_eq!(layout::hit(false, 7, 217), None);
    assert_eq!(layout::hit(true, 235, 89), Some(Inverse));
    assert_eq!(layout::hit(true, 16, 48), Some(Base(16)));
    assert_eq!(layout::hit(true, 0, 0), None);
    click(&mut c, 25, 54);
    assert_eq!(c.display(), "0.");
}

#[test]
fn repeated_equals_and_operator_changes() {
    let mut c = Calc::default();
    for (s, want) in [
        ("2+3*4=", "20."),
        ("9++=", "18."),
        ("2+*5=", "10."),
        ("200+10%=", "220."),
        ("200-10%=", "180."),
        ("200*10%", "20."),
        ("4r", "0.25"),
        ("121@", "11."),
        ("1.5+2.50=", "4."),
        ("0.1+0.2-0.3=", "0."),
        ("0.00000000001=", "0.00000000001"),
    ] {
        key(&mut c, Key::Escape);
        text(&mut c, s);
        assert_eq!(c.display(), want, "{s}");
    }
}

#[test]
fn editing_and_error_recovery() {
    let mut c = Calc::default();
    text(&mut c, "12.3400");
    key(&mut c, Key::Backspace);
    assert_eq!(c.display(), "12.340");
    key(&mut c, Key::F(9));
    assert_eq!(c.display(), "-12.340");
    text(&mut c, "+48");
    key(&mut c, Key::Delete);
    text(&mut c, "2");
    key(&mut c, Key::Enter);
    assert_eq!(c.display(), "-10.34");
    text(&mut c, "/0=");
    assert_eq!(c.display(), "Cannot divide by zero.");
    key(&mut c, Key::Escape);
    text(&mut c, "81");
    key(&mut c, Key::F(9));
    text(&mut c, "@");
    assert_eq!(c.display(), "Invalid value for this function.");
    key(&mut c, Key::Delete);
    assert_eq!(c.display(), "0.");
}

#[test]
fn keyboard_memory_and_clipboard() {
    let mut c = Calc::default();
    text(&mut c, "78");
    ctrl(&mut c, 'm');
    key(&mut c, Key::Escape);
    text(&mut c, "12");
    ctrl(&mut c, 'p');
    key(&mut c, Key::Escape);
    ctrl(&mut c, 'r');
    assert_eq!(c.display(), "90.");
    assert!(matches!(ctrl(&mut c,'c'),Action::Copy(s) if s=="90"));
    ctrl(&mut c, 'l');
    ctrl(&mut c, 'r');
    assert_eq!(c.display(), "0.");
    text(&mut c, "5+");
    assert!(matches!(ctrl(&mut c, 'v'), Action::Paste));
    send(&mut c, Event::Paste("-2.5e+01".into()));
    key(&mut c, Key::Enter);
    assert_eq!(c.display(), "-20.");
    assert!(matches!(
        send(&mut c, Event::Paste("1+2=abc".into())),
        Action::Message(..)
    ));
    assert_eq!(c.display(), "-20.");
    send(&mut c, Event::Paste("4 + 5 * 2 =".into()));
    assert_eq!(c.display(), "18.");
}

#[test]
fn scientific_precedence_parentheses_and_inverse_functions() {
    let mut c = scientific();
    for (s, want) in [
        ("2*(3+5)=", "16."),
        ("2+(3+5)*(1+2)=", "26."),
        ("2y3=", "8."),
        ("27iy3=", "3."),
        ("144i@", "12."),
        ("125i#", "5."),
        ("5!", "120."),
        ("100l", "2."),
        ("1n", "0."),
        ("8%3=", "2."),
        ("30s", "0.5"),
        ("60o", "0.5"),
        ("1it", "45."),
        ("3x4=", "3.e+004"),
        ("p", "3.14159265359"),
    ] {
        key(&mut c, Key::Escape);
        text(&mut c, s);
        assert_eq!(c.display(), want, "{s}");
    }
    assert!(matches!(
        send(&mut c, Event::Command("standard")),
        Action::ResizeClient(259, 229)
    ));
    assert!(c.menus()[1].1[1].checked);
}

#[test]
fn programmer_width_and_base_selectors() {
    let mut c = scientific();
    key(&mut c, Key::F(5));
    text(&mut c, "ff");
    assert_eq!(c.display(), "FF");
    key(&mut c, Key::F(8));
    assert_eq!(c.display(), "11111111");
    key(&mut c, Key::F(4));
    text(&mut c, "~");
    assert_eq!(c.display(), "0");
    key(&mut c, Key::F(5));
    text(&mut c, "A0|0F=");
    assert_eq!(c.display(), "AF");
    text(&mut c, "5<2=");
    assert_eq!(c.display(), "14");
    key(&mut c, Key::F(6));
    assert_eq!(c.display(), "20.");
}

#[test]
fn statistics_and_popup() {
    let mut c = scientific();
    ctrl(&mut c, 's');
    key(&mut c, Key::Enter);
    for n in ["5", "7", "9"] {
        text(&mut c, n);
        key(&mut c, Key::Insert)
    }
    ctrl(&mut c, 'a');
    assert_eq!(c.display(), "7.");
    ctrl(&mut c, 't');
    assert_eq!(c.display(), "21.");
    ctrl(&mut c, 'd');
    assert_eq!(c.display(), "2.");
    ctrl(&mut c, 's');
    key(&mut c, Key::Up);
    key(&mut c, Key::Delete);
    key(&mut c, Key::Escape);
    ctrl(&mut c, 't');
    assert_eq!(c.display(), "14.");
}

// Captured WM_COMMAND, GetDlgItemText and CF_TEXT results from the unmodified
// Win16 CALC.EXE running in the source-built Windows 3.1 environment. These
// cases only need Rust, with no DOS installation, source tree or fixture path.
#[test]
fn original_memory_and_clipboard_commands() {
    let mut c = Calc::default();
    text(&mut c, "123");
    ctrl(&mut c, 'm');
    assert_eq!(frame_hash(&c), 0x08fc401b6c0185a0);
    key(&mut c, Key::Escape);
    text(&mut c, "7");
    ctrl(&mut c, 'p');
    ctrl(&mut c, 'r');
    assert_eq!(c.display(), "130.");
    assert!(matches!(ctrl(&mut c,'c'),Action::Copy(s) if s=="130"));
    ctrl(&mut c, 'l');
    ctrl(&mut c, 'r');
    assert_eq!(c.display(), "0.");
    for (input, display, copy) in [
        ("-25.75", "-25.75", "-25.75"),
        (" 12.50 ", "12.50", "12.50"),
        ("7+8=", "15.", "15"),
        ("3+4*5=", "35.", "35"),
        // Fixed the historical Standard paste bug, see Calc::clipboard.
        ("2e-3", "0.002", "0.002"),
    ] {
        key(&mut c, Key::Escape);
        assert!(matches!(
            send(&mut c, Event::Command("paste")),
            Action::Paste
        ));
        send(&mut c, Event::Paste(input.into()));
        assert_eq!(c.display(), display);
        assert!(matches!(send(&mut c,Event::Command("copy")),Action::Copy(s) if s==copy));
    }
    c = scientific();
    text(&mut c, "123");
    ctrl(&mut c, 'm');
    assert_eq!(frame_hash(&c), 0xad47f83f4b140a4b);
    for (input, expected) in [("3+4*5=", "23."), ("2e-3", "0.002")] {
        key(&mut c, Key::Escape);
        send(&mut c, Event::Paste(input.into()));
        assert_eq!(c.display(), expected);
    }
    key(&mut c, Key::F(5));
    send(&mut c, Event::Paste("1AF".into()));
    assert!(matches!(ctrl(&mut c,'c'),Action::Copy(s) if s=="1AF"));
}

#[test]
fn original_word_masks_and_signed_long_results() {
    let mut c = scientific();
    text(&mut c, "255");
    for (n, expected) in [(5, "FF"), (8, "11111111"), (7, "377"), (6, "255.")] {
        key(&mut c, Key::F(n));
        assert_eq!(c.display(), expected);
    }
    key(&mut c, Key::F(5));
    key(&mut c, Key::F(4));
    for (seq, byte, dec) in [
        ("FF+1=", "0", "256."),
        ("1FF", "FF", "511."),
        ("FF~", "0", "-256."),
        ("80<1=", "0", "256."),
    ] {
        key(&mut c, Key::Escape);
        text(&mut c, seq);
        assert_eq!(c.display(), byte);
        key(&mut c, Key::F(6));
        assert_eq!(c.display(), dec);
        key(&mut c, Key::F(5));
    }
    key(&mut c, Key::Escape);
    text(&mut c, "FF+2=");
    assert_eq!(c.display(), "1");
    key(&mut c, Key::F(3));
    assert_eq!(c.display(), "101");
    key(&mut c, Key::Escape);
    text(&mut c, "FF");
    key(&mut c, Key::F(9));
    assert_eq!(c.display(), "FF01");
    key(&mut c, Key::F(6));
    assert_eq!(c.display(), "-255.");
    key(&mut c, Key::Escape);
    text(&mut c, "123.75");
    key(&mut c, Key::F(5));
    assert_eq!(c.display(), "7B");
    key(&mut c, Key::F(6));
    assert_eq!(c.display(), "123.");
    key(&mut c, Key::Escape);
    key(&mut c, Key::F(5));
    key(&mut c, Key::F(2));
    text(&mut c, "FFFFFFFF+1=");
    assert_eq!(c.display(), "Result is too large to store.");
}

#[test]
fn original_arithmetic_and_errors() {
    let mut c = Calc::default();
    for (seq, expected) in [
        ("200*10%=", "4000."),
        ("1/3=", "0.3333333333333"),
        ("8+*3=", "24."),
        ("5%", "0."),
    ] {
        key(&mut c, Key::Escape);
        text(&mut c, seq);
        assert_eq!(c.display(), expected);
    }
    key(&mut c, Key::Escape);
    text(&mut c, "125+2=");
    key(&mut c, Key::Backspace);
    assert_eq!(c.display(), "12.");
    c = scientific();
    for (seq, expected) in [
        ("2y3y2=", "64."),
        ("2y3==", "512."),
        ("12.5m", "12.3"),
        ("12.3im", "12.5"),
        ("5.1!", "Result is too large to store."),
        ("10is", "Invalid value for this function."),
        ("2+(", "("),
        ("2+(3*4)", "12."),
        ("2+(3*4)=", "14."),
    ] {
        key(&mut c, Key::Escape);
        text(&mut c, seq);
        assert_eq!(c.display(), expected);
    }
    key(&mut c, Key::Escape);
    text(&mut c, "0.002");
    key(&mut c, Key::Backspace);
    assert_eq!(c.display(), "0.00");
}

#[test]
fn original_statistics_box_pixels_and_dispatch() {
    let mut c = scientific();
    ctrl(&mut c, 's');
    key(&mut c, Key::Enter);
    text(&mut c, "5\\7\\9\\");
    ctrl(&mut c, 'd');
    ctrl(&mut c, 's');
    assert_eq!(c.display(), "2.");
    assert!(c.inactive_title());
    let r = Rect::new(155, 149, 480, 297);
    let mut canvas = Canvas::new(640, 480);
    c.draw(&mut canvas, r, false, 0);
    c.overlay(&mut canvas, r, 0);
    assert_eq!(
        hash_rect(&canvas, Rect::new(136, 110, 258, 161)),
        0x42a814fc1de64abc
    );
    assert_eq!(hash_rect(&canvas, r), 0xb36325b2db067738);
    click(&mut c, 40, -8); // first row
    click(&mut c, 75, 86); // LOAD
    assert_eq!(c.display(), "5.");
    assert!(!c.inactive_title());
    assert!(c.overlay_hit(-10, -5));
    ctrl(&mut c, 's');
    click(&mut c, 199, 86); // CAD
    assert!(c.engine.stats.is_empty());
    send(
        &mut c,
        Event::Down(-10, -30, Mouse::Left, Mods::default(), 2),
    );
    assert!(!c.engine.stats_open);
    assert!(!c.overlay_hit(-10, -5));
}

#[test]
fn original_statistics_scrollbar_and_mixed_data() {
    let mut c = scientific();
    ctrl(&mut c, 's');
    key(&mut c, Key::Enter);
    text(&mut c, "5\\7\\9\\123\\45");
    key(&mut c, Key::F(9));
    text(&mut c, "\\12.5\\8\\31\\");
    ctrl(&mut c, 'a');
    assert_eq!(c.display(), "18.8125");
    ctrl(&mut c, 't');
    assert_eq!(c.display(), "150.5");
    ctrl(&mut c, 'd');
    assert_eq!(c.display(), "47.29688716728");
    ctrl(&mut c, 's');
    let mut canvas = Canvas::new(640, 480);
    c.overlay(&mut canvas, Rect::new(155, 149, 480, 297), 0);
    assert_eq!(
        hash_rect(&canvas, Rect::new(136, 110, 258, 161)),
        0x0365a4c6bab471b2
    );
    click(&mut c, 224, -7); // scroll up one row
    click(&mut c, 40, -8);
    click(&mut c, 75, 86);
    assert_eq!(c.display(), "7.");
}

#[test]
fn scientific_keyboard_modes() {
    let mut c = scientific();
    key(&mut c, Key::F(3)); // radians
    text(&mut c, "p");
    text(&mut c, "/2=s");
    assert_eq!(c.display(), "1.");
    key(&mut c, Key::F(4));
    key(&mut c, Key::Escape);
    text(&mut c, "100s");
    assert_eq!(c.display(), "1.");
    key(&mut c, Key::F(2));
    key(&mut c, Key::Escape);
    text(&mut c, "0ho");
    assert_eq!(c.display(), "1.");
    text(&mut c, "1iho");
    assert_eq!(c.display(), "0.");
    text(&mut c, "2x");
    key(&mut c, Key::F(9));
    text(&mut c, "3");
    assert_eq!(c.display(), "2.e-003");
    text(&mut c, "+1=");
    assert_eq!(c.display(), "1.002");
    key(&mut c, Key::Escape);
    text(&mut c, "171!");
    assert_eq!(c.display(), "Result is too large to store.");
    text(&mut c, "9");
    assert_eq!(c.display(), "Result is too large to store.");
    key(&mut c, Key::Delete);
    text(&mut c, "5!");
    assert_eq!(c.display(), "120.");
}

#[test]
fn clipboard_shortcuts_do_not_execute_twice() {
    let mut c = Calc::default();
    key(&mut c, Key::Char('7'));
    text(&mut c, "7");
    let cmd = Mods {
        cmd: true,
        ..Mods::default()
    };
    assert!(matches!(send(&mut c,Event::Key(Key::Char('c'),cmd)),Action::Copy(s) if s=="7"));
    assert!(matches!(
        send(&mut c, Event::Key(Key::Char('v'), cmd)),
        Action::Paste
    ));
    assert!(matches!(
        send(&mut c, Event::Paste("90.5".into())),
        Action::None
    ));
    assert_eq!(c.display(), "90.5");
    for s in ["", "∞", "Q4?", "5, 6 ; €", "1e+4/2=bad"] {
        assert!(matches!(
            send(&mut c, Event::Paste(s.into())),
            Action::Message(..)
        ));
        assert_eq!(c.display(), "90.5");
    }
}

#[test]
fn original_display_boundaries_and_late_inverse() {
    let mut c = Calc::default();
    text(&mut c, "1234567890123");
    assert_eq!(c.display(), "1234567890123");
    text(&mut c, "4");
    assert_eq!(c.display(), "1.234567890123e+013");
    text(&mut c, "56");
    assert_eq!(c.display(), "1.234567890123e+015");
    key(&mut c, Key::Escape);
    text(&mut c, "0.0000000000001");
    assert_eq!(c.display(), "0.0000000000001");
    c = scientific();
    for (seq, want) in [
        ("1v", "1.e+0"),
        ("0v", "0."),
        ("1234567890123x3", "1234567890123e+003"),
        ("5x3=", "5.e+003"),
        ("2y3i=", "1.259921049895"),
        ("3+4*5==", "43."),
    ] {
        key(&mut c, Key::Escape);
        text(&mut c, seq);
        assert_eq!(c.display(), want, "{seq}");
    }
    key(&mut c, Key::Escape);
    text(&mut c, "5x3=4");
    assert_eq!(c.display(), "4.");
}
