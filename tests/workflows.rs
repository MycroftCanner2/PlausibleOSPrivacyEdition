//! End-to-end USER tests use the same messages a native host sends. The only
//! external state they touch lives under a freshly created temporary directory.
use plausibleos::{api::*, desktop::Desktop, gdi::BLACK};
use std::{fs, path::PathBuf};
struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "plausible-workflow-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn key(d: &mut Desktop, k: Key) -> Vec<HostAction> {
    d.event(Input::Key(k, Mods::default()))
}
fn alt(d: &mut Desktop, ch: char) {
    d.event(Input::Key(
        Key::Char(ch),
        Mods {
            alt: true,
            ..Mods::default()
        },
    ));
}
fn cmd(d: &mut Desktop, ch: char) -> Vec<HostAction> {
    d.event(Input::Key(
        Key::Char(ch),
        Mods {
            cmd: true,
            ..Mods::default()
        },
    ))
}
fn typed(d: &mut Desktop, s: &str) {
    for c in s.chars() {
        key(
            d,
            if c == ' ' {
                Key::Space
            } else {
                Key::Char(c.to_ascii_lowercase())
            },
        );
        d.event(Input::Text(c.to_string()));
    }
}
fn copy(d: &mut Desktop) -> String {
    cmd(d, 'c')
        .into_iter()
        .find_map(|a| match a {
            HostAction::SetClipboard(text) => Some(text),
            _ => None,
        })
        .expect("clipboard response")
}
fn select_copy(d: &mut Desktop) -> String {
    cmd(d, 'a');
    copy(d)
}
fn click(d: &mut Desktop, x: i32, y: i32) {
    d.event(Input::Move(x, y, Mods::default()));
    d.event(Input::Down(x, y, Mouse::Left, Mods::default()));
    d.event(Input::Up(x, y, Mouse::Left, Mods::default()));
}
fn drag(d: &mut Desktop, from: (i32, i32), to: (i32, i32)) {
    d.event(Input::Down(from.0, from.1, Mouse::Left, Mods::default()));
    d.event(Input::Move(to.0, to.1, Mods::default()));
    d.event(Input::Up(to.0, to.1, Mouse::Left, Mods::default()));
}
fn exits(actions: &[HostAction]) -> bool {
    actions.iter().any(|a| matches!(a, HostAction::Quit))
}
fn save_as(d: &mut Desktop, path: &std::path::Path) {
    cmd(d, 's');
    assert!(d.file_dialog_open());
    cmd(d, 'a');
    d.event(Input::Text(path.to_string_lossy().into_owned()));
    key(d, Key::Enter);
    assert!(!d.file_dialog_open(), "failed to save {path:?}");
}
#[test]
fn run_notepad_save_reopen_and_send_clipboard() {
    let scratch = Scratch::new();
    let file = scratch.0.join("Test note.txt");
    let mut d = Desktop::new(640, 480);
    key(&mut d, Key::F(10));
    typed(&mut d, "fr");
    typed(&mut d, "notepad");
    key(&mut d, Key::Enter);
    assert_eq!(d.active_kind(), Some(Kind::Notepad));
    typed(&mut d, "PlausibleOS");
    key(&mut d, Key::Enter);
    d.event(Input::Text("café π".into()));
    save_as(&mut d, &file);
    let text = String::from_utf8(fs::read(&file).unwrap()).unwrap();
    assert_eq!(text, "PlausibleOS\r\ncafé π");
    cmd(&mut d, 'w');
    assert_eq!(d.active_kind(), Some(Kind::Manager));
    d.event(Input::Drop(file.clone()));
    assert_eq!(d.active_kind(), Some(Kind::Notepad));
    assert_eq!(
        select_copy(&mut d).replace("\r\n", "\n"),
        "PlausibleOS\ncafé π"
    );
    assert!(matches!(
        cmd(&mut d, 'v').as_slice(),
        [HostAction::GetClipboard]
    ));
    d.event(Input::Paste("Replacement".into()));
    cmd(&mut d, 's');
    assert_eq!(fs::read(&file).unwrap(), b"Replacement");
    assert!(exits(&d.event(Input::Quit)));
}
#[test]
fn document_guard_survives_cancel_and_failed_save() {
    let scratch = Scratch::new();
    let mut d = Desktop::standalone(Kind::Notepad);
    typed(&mut d, "unsaved");
    assert!(!exits(&d.event(Input::Quit)));
    key(&mut d, Key::Enter);
    assert!(d.file_dialog_open());
    key(&mut d, Key::Escape);
    assert_eq!(select_copy(&mut d), "unsaved");
    cmd(&mut d, 'w');
    typed(&mut d, "y");
    assert!(d.file_dialog_open());
    let panel = d.event(Input::Key(
        Key::Char('s'),
        Mods {
            cmd: true,
            shift: true,
            ..Mods::default()
        },
    ));
    assert!(matches!(panel.as_slice(),[HostAction::Save(name,_) ] if name=="Untitled.txt"));
    d.event(Input::Opened(Some(scratch.0.clone()))); // stale Open cannot answer Save
    d.event(Input::Saved(Some(scratch.0.clone()))); // directories cannot be replaced
    assert!(scratch.0.is_dir());
    key(&mut d, Key::Enter);
    assert_eq!(select_copy(&mut d), "unsaved");
    cmd(&mut d, 'w');
    typed(&mut d, "n");
    assert_ne!(d.active_kind(), Some(Kind::Notepad));
}
#[test]
fn quitting_two_dirty_windows_defers_destruction() {
    let mut d = Desktop::standalone(Kind::Notepad);
    typed(&mut d, "first");
    d.launch(Kind::Notepad);
    typed(&mut d, "second");
    assert!(!exits(&d.event(Input::Quit)));
    typed(&mut d, "n");
    key(&mut d, Key::Escape);
    assert_eq!(select_copy(&mut d), "second");
    cmd(&mut d, 'w');
    typed(&mut d, "n");
    assert_eq!(select_copy(&mut d), "first");
    d.event(Input::Quit);
    assert!(exits(&key(&mut d, Key::Char('n'))));
}
#[test]
fn accessories_launch_by_mouse_and_calc_arithmetic() {
    let mut d = Desktop::new(640, 480);
    click(&mut d, 260, 144);
    click(&mut d, 385, 175);
    click(&mut d, 385, 175);
    assert_eq!(d.active_kind(), Some(Kind::Notepad));
    cmd(&mut d, 'w');
    alt(&mut d, 'f');
    typed(&mut d, "r");
    typed(&mut d, "calc");
    key(&mut d, Key::Enter);
    assert_eq!(d.active_kind(), Some(Kind::Calc));
    typed(&mut d, "6*7");
    key(&mut d, Key::Enter);
    assert_eq!(copy(&mut d), "42");
    cmd(&mut d, 'm');
    assert_eq!(d.active_kind(), Some(Kind::Manager));
    click(&mut d, 38, 425);
    click(&mut d, 38, 425);
    assert_eq!(d.active_kind(), Some(Kind::Calc));
    assert_eq!(copy(&mut d), "42");
}
#[test]
fn paintbrush_stroke_reaches_mac_file_and_reopens() {
    let scratch = Scratch::new();
    let path = scratch.0.join("line.bmp");
    let mut d = Desktop::standalone(Kind::Paint);
    drag(&mut d, (100, 82), (135, 82));
    save_as(&mut d, &path);
    let bmp = image::open(&path).unwrap().into_rgb8();
    assert_eq!(bmp.get_pixel(30, 15).0, [0, 0, 0]);
    assert_eq!(bmp.get_pixel(30, 25).0, [255, 255, 255]);
    cmd(&mut d, 'w');
    d.event(Input::Drop(path));
    assert_eq!(d.active_kind(), Some(Kind::Paint));
    let r = d.active_client().unwrap();
    assert_eq!(
        d.render().get_pixel(r.x + 63 + 30, r.y + 3 + 15),
        Some(BLACK)
    );
}
#[test]
fn file_associations_and_no_execution() {
    let scratch = Scratch::new();
    let mut d = Desktop::new(640, 480);
    for name in ["PUTTY.EXE", "file.Com", "Library.DLL", "sample.386"] {
        let p = scratch.0.join(name);
        fs::write(&p, b"Not executable").unwrap();
        assert!(d.event(Input::Drop(p)).is_empty());
        key(&mut d, Key::Escape);
        assert_eq!(d.active_kind(), Some(Kind::Manager));
    }
    let p = scratch.0.join("sample.txt");
    fs::write(&p, b"ok").unwrap();
    d.event(Input::Drop(p));
    assert_eq!(select_copy(&mut d), "ok");
}
#[test]
fn program_manager_exit_confirmation_and_focus() {
    let mut d = Desktop::new(640, 480);
    assert!(!exits(&cmd(&mut d, 'w')));
    key(&mut d, Key::Escape);
    let start = d.active_client().unwrap();
    drag(&mut d, (289, 60), (270, 81));
    assert_eq!(d.active_client(), Some(start.offset(-16, 21)));
    alt(&mut d, 'f');
    typed(&mut d, "x");
    assert!(exits(&key(&mut d, Key::Enter)));
}

#[test]
fn external_changes_require_save_as() {
    let scratch = Scratch::new();
    let path = scratch.0.join("shared.txt");
    fs::write(&path, b"original").unwrap();
    let mut d = Desktop::new(640, 480);
    d.event(Input::Drop(path.clone()));
    cmd(&mut d, 'a');
    typed(&mut d, "work in progress");
    fs::write(&path, b"another window saved new data").unwrap();
    cmd(&mut d, 's');
    key(&mut d, Key::Enter);
    assert_eq!(fs::read(&path).unwrap(), b"another window saved new data");
    assert_eq!(select_copy(&mut d), "work in progress");
    assert!(!exits(&d.event(Input::Quit)));
}

#[test]
fn help_is_contextual_and_cancel_returns_to_the_document() {
    let mut d = Desktop::standalone(Kind::Notepad);
    typed(&mut d, "unfinished");
    key(&mut d, Key::F(1));
    assert_eq!(d.active_title().as_deref(), Some("Notepad Help"));
    key(&mut d, Key::Tab);
    key(&mut d, Key::Enter);
    key(&mut d, Key::Escape);
    cmd(&mut d, 'w');
    assert_eq!(d.active_kind(), Some(Kind::Notepad));
    alt(&mut d, 'h');
    typed(&mut d, "s");
    assert_eq!(d.active_kind(), Some(Kind::Help));
    key(&mut d, Key::Escape);
    assert_eq!(d.active_kind(), Some(Kind::Notepad));
    assert_eq!(select_copy(&mut d), "unfinished");
}

#[test]
fn previous_window_is_the_inverse_of_next_window() {
    let mut d = Desktop::new(640, 480);
    d.launch(Kind::Notepad);
    d.launch(Kind::Calc);
    for (shift, kinds) in [
        (true, [Kind::Notepad, Kind::Manager, Kind::Calc]),
        (false, [Kind::Manager, Kind::Notepad, Kind::Calc]),
    ] {
        for kind in kinds {
            d.event(Input::Key(
                Key::Tab,
                Mods {
                    alt: true,
                    shift,
                    ..Mods::default()
                },
            ));
            assert_eq!(d.active_kind(), Some(kind));
        }
    }
}

#[test]
fn run_with_quoted_mac_path_dispatches_to_selected_editor() {
    let scratch = Scratch::new();
    let note = scratch.0.join("A test document.txt");
    let bmp = scratch.0.join("A test picture.bmp");
    fs::write(&note, b"Open with Run").unwrap();
    image::RgbImage::new(18, 23).save(&bmp).unwrap();
    for (name, path, kind) in [
        ("NOTEPAD", &note, Kind::Notepad),
        ("WRITE.EXE", &note, Kind::Write),
        ("PBRUSH", &bmp, Kind::Paint),
    ] {
        for minimized in [false, true] {
            let mut d = Desktop::new(640, 480);
            key(&mut d, Key::F(10));
            typed(&mut d, "fr");
            d.event(Input::Text(format!(r#"{} "{}""#, name, path.display())));
            if minimized {
                alt(&mut d, 'm');
            }
            key(&mut d, Key::Enter);
            if minimized {
                assert_eq!(d.active_kind(), Some(Kind::Manager));
                d.event(Input::Key(
                    Key::Tab,
                    Mods {
                        alt: true,
                        ..Default::default()
                    },
                ));
            }
            assert_eq!(d.active_kind(), Some(kind));
            if kind == Kind::Notepad {
                assert_eq!(select_copy(&mut d), "Open with Run");
            }
        }
    }
}

#[test]
fn printer_setup_and_document_print_are_separate_host_requests() {
    for kind in [
        Kind::Notepad,
        Kind::Write,
        Kind::Paint,
        Kind::Help,
        Kind::Readme,
    ] {
        let mut desktop = Desktop::standalone(kind);
        desktop.attach_printer();
        if matches!(kind, Kind::Notepad | Kind::Write) {
            desktop.event(Input::Text("A printable edit".into()));
        }
        let screen = desktop.render().pixels.clone();
        alt(&mut desktop, 'f');
        assert!(
            matches!(
                key(&mut desktop, Key::Char('r')).as_slice(),
                [HostAction::PrintSetup]
            ),
            "setup {kind:?}"
        );
        alt(&mut desktop, 'f');
        let menu = key(&mut desktop, Key::Char('p'));
        let command = cmd(&mut desktop, 'p');
        let ([HostAction::Print(a)], [HostAction::Print(b)]) =
            (menu.as_slice(), command.as_slice())
        else {
            panic!("missing File > Print or Cmd+P in {kind:?}");
        };
        assert!(!a.title.is_empty());
        assert!(a.pdf.starts_with(b"%PDF-1.4"));
        assert!(a.pdf == b.pdf, "inconsistent command dispatch in {kind:?}");
        assert!(
            desktop.render().pixels == screen,
            "printing changed {kind:?}"
        );
    }
}

#[test]
fn printing_preserves_dirty_edits_and_respects_modals() {
    let mut d = Desktop::standalone(Kind::Notepad);
    d.event(Input::Text("Do not discard".into()));
    assert!(
        !cmd(&mut d, 'p')
            .iter()
            .any(|a| matches!(a, HostAction::Print(_)))
    );
    d.attach_printer();
    assert!(matches!(
        cmd(&mut d, 'p').as_slice(),
        [HostAction::Print(_)]
    ));
    assert!(!exits(&d.event(Input::Quit)));
    assert!(cmd(&mut d, 'p').is_empty());
    key(&mut d, Key::Escape);
    assert_eq!(select_copy(&mut d), "Do not discard");
}

#[test]
fn export_uses_regular_documents_and_exclusive_destinations() {
    use plausibleos::desktop::export_pdf;
    let scratch = Scratch::new();
    let input = scratch.0.join("Janus.txt");
    let output = scratch.0.join("two words.PDF");
    let exe = scratch.0.join("fake.exe");
    let link = scratch.0.join("link.pdf");
    let bytes = "Page of text with é.\n".repeat(75);
    fs::write(&input, &bytes).unwrap();
    fs::write(&exe, &bytes).unwrap();
    std::os::unix::fs::symlink(&input, &link).unwrap();
    assert!(export_pdf(&exe, &output).is_err());
    assert!(export_pdf(&input, &input).is_err());
    assert!(export_pdf(&input, &link).is_err());
    assert!(!output.exists());
    export_pdf(&input, &output).unwrap();
    let pdf = fs::read(&output).unwrap();
    assert!(pdf.starts_with(b"%PDF-1.4\n"));
    assert!(pdf.ends_with(b"%%EOF\n"));
    assert!(pdf.windows(b"/Count 2 ".len()).any(|w| w == b"/Count 2 "));
    fs::write(&output, "preserve").unwrap();
    assert!(export_pdf(&input, &output).is_err());
    assert_eq!(fs::read_to_string(output).unwrap(), "preserve");
    assert_eq!(fs::read_to_string(input).unwrap(), bytes);
    assert_eq!(fs::read_dir(&scratch.0).unwrap().count(), 4);
}
