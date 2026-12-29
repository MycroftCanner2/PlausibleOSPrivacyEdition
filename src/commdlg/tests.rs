use super::*;
use crate::{api::Mods, gdi::Canvas};
use std::{
    os::unix::fs::symlink,
    sync::atomic::{AtomicUsize, Ordering},
};

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        static N: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().canonicalize().unwrap().join(format!(
            "plausibleos-picker-{}-{:?}-{}",
            std::process::id(),
            std::thread::current().id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn open(&self) -> FileDialog {
        FileDialog::at(self.0.clone(), None, vec!["txt", "log"])
    }
    fn save(&self, name: &str) -> FileDialog {
        FileDialog::at(self.0.clone(), Some(name.into()), vec!["txt"])
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn key(d: &mut FileDialog, k: Key) -> Response {
    d.input(&Input::Key(k, Mods::default()), 640, 480)
}
fn type_in(d: &mut FileDialog, s: &str) -> Response {
    d.input(
        &Input::Key(
            Key::Char('a'),
            Mods {
                cmd: true,
                ..Mods::default()
            },
        ),
        640,
        480,
    );
    d.input(&Input::Text(s.into()), 640, 480);
    key(d, Key::Enter)
}
fn click(d: &mut FileDialog, x: i32, y: i32) -> Response {
    let down = d.input(&Input::Down(x, y, Mouse::Left, Mods::default()), 640, 480);
    if down != Response::Pending {
        return down;
    }
    d.input(&Input::Up(x, y, Mouse::Left, Mods::default()), 640, 480)
}

#[test]
fn wildcard_and_directory_navigation() {
    let dir = Temp::new();
    for file in [
        "Résumé.TXT",
        "autoexec",
        "notes.log",
        "other.md",
        ".hidden.txt",
    ] {
        fs::write(dir.0.join(file), "").unwrap();
    }
    fs::create_dir(dir.0.join("Letters")).unwrap();
    fs::write(dir.0.join("Letters/test.txt"), "").unwrap();
    let mut d = dir.open();
    assert_eq!(d.name.text(), "*.txt");
    assert_eq!(d.listing.files, ["Résumé.TXT"]);
    assert_eq!(type_in(&mut d, "*.txt;*.LOG"), Response::Pending);
    assert_eq!(d.filter_label(), "*.txt;*.LOG");
    assert_eq!(d.listing.files, ["notes.log", "Résumé.TXT"]);
    assert_eq!(type_in(&mut d, "*.*"), Response::Pending);
    assert_eq!(d.listing.files.len(), 4);
    assert_eq!(type_in(&mut d, "Letters/"), Response::Pending);
    assert_eq!(d.dir, dir.0.join("Letters"));
    assert_eq!(d.listing.files, ["test.txt"]);
    assert_eq!(
        type_in(&mut d, "../notes.log"),
        Response::Path(dir.0.join("notes.log"))
    );
    assert_eq!(
        type_in(&mut d, "~/Résumé.TXT"),
        Response::Path(dir.0.join("Résumé.TXT"))
    );
}

#[test]
fn name_entry_filter_choice_and_default_extension() {
    let dir = Temp::new();
    fs::write(dir.0.join("letters.txt"), "").unwrap();
    let mut d = dir.open();
    assert_eq!(
        type_in(&mut d, "letters"),
        Response::Path(dir.0.join("letters.txt"))
    );
    let mut d = dir.save("Untitled.txt");
    assert_eq!(
        type_in(&mut d, "new file"),
        Response::Path(dir.0.join("new file.txt"))
    );
    assert!(!dir.0.join("new file.txt").exists());
    assert_eq!(type_in(&mut d, "absent/x"), Response::Pending);
    assert!(matches!(d.alert, Some(Alert::Warning(_))));
    key(&mut d, Key::Escape);
    assert!(d.alert.is_none());
    assert_eq!(type_in(&mut d, "*.md"), Response::Pending);
    assert_eq!(
        type_in(&mut d, "quoted"),
        Response::Path(dir.0.join("quoted.md"))
    );
    assert_eq!(type_in(&mut d, "?"), Response::Pending);
    d.combo(Type, 0);
    assert_eq!(d.filter, "*.txt");
}

#[test]
fn overwrite_defaults_to_no_and_never_writes() {
    let dir = Temp::new();
    let path = dir.0.join("existing.txt");
    fs::write(&path, "original").unwrap();
    let mut d = dir.save("existing.txt");
    assert_eq!(key(&mut d, Key::Enter), Response::Pending);
    assert!(matches!(d.alert, Some(Alert::Overwrite { yes: false, .. })));
    let mut c = Canvas::new(640, 480);
    d.draw(&mut c);
    assert_eq!(key(&mut d, Key::Enter), Response::Pending);
    assert!(d.alert.is_none());
    key(&mut d, Key::Enter);
    key(&mut d, Key::Tab);
    assert_eq!(key(&mut d, Key::Enter), Response::Path(path.clone()));
    assert_eq!(fs::read_to_string(&path).unwrap(), "original");
    key(&mut d, Key::Enter);
    fs::write(&path, "other client changed this").unwrap();
    assert_eq!(key(&mut d, Key::Char('y')), Response::Pending);
    assert!(matches!(d.alert, Some(Alert::Warning(_))));
}

#[test]
fn unsafe_targets_are_never_returned() {
    let dir = Temp::new();
    let path = dir.0.join("target.txt");
    fs::write(&path, "").unwrap();
    symlink(&path, dir.0.join("link.txt")).unwrap();
    let mut d = dir.open();
    assert_eq!(d.listing.files, ["target.txt"]);
    assert_eq!(type_in(&mut d, "link.txt"), Response::Pending);
    assert!(matches!(d.alert, Some(Alert::Warning(_))));
    key(&mut d, Key::Escape);
    assert_eq!(type_in(&mut d, "missing.txt"), Response::Pending);
    assert!(matches!(d.alert, Some(Alert::Warning(_))));
    let mut d = dir.save("link.txt");
    assert_eq!(key(&mut d, Key::Enter), Response::Pending);
    assert!(matches!(d.alert, Some(Alert::Warning(_))));
}

#[test]
fn file_mouse_keyboard_and_clipboard_routing() {
    let dir = Temp::new();
    for n in 0..16 {
        fs::write(dir.0.join(format!("item{n:02}.txt")), "").unwrap();
    }
    let mut d = dir.open();
    d.draw(&mut Canvas::new(640, 480));
    assert_eq!(d.cursor(110, 132), Cursor::Text);
    assert_eq!(d.cursor(300, 300), Cursor::Arrow);
    let ctrl = Mods {
        ctrl: true,
        ..Mods::default()
    };
    assert_eq!(
        d.input(&Input::Key(Key::Char('c'), ctrl), 640, 480),
        Response::Copy("*.txt".into())
    );
    assert_eq!(
        d.input(&Input::Key(Key::Char('v'), ctrl), 640, 480),
        Response::Paste
    );
    d.input(&Input::Paste("item03".into()), 640, 480);
    assert_eq!(
        key(&mut d, Key::Enter),
        Response::Path(dir.0.join("item03.txt"))
    );
    key(&mut d, Key::Tab);
    key(&mut d, Key::End);
    assert_eq!(d.first_file, 8);
    assert_eq!(
        key(&mut d, Key::Enter),
        Response::Path(dir.0.join("item15.txt"))
    );
    d.input(&Input::Scroll(112, 160, 0, 8, Mods::default()), 640, 480);
    assert_eq!(d.first_file, 0);
    d.input(&Input::Tick(10), 640, 480);
    assert_eq!(click(&mut d, 119, 162), Response::Pending);
    d.input(&Input::Tick(200), 640, 480);
    assert_eq!(
        click(&mut d, 119, 162),
        Response::Path(dir.0.join("item00.txt"))
    );
    assert_eq!(click(&mut d, 488, 189), Response::Native);
    assert_eq!(click(&mut d, 478, 150), Response::Cancel);
}

#[test]
fn popup_keyboard_navigation_and_native_escape() {
    let dir = Temp::new();
    let mut d = dir.open();
    click(&mut d, 250, 299);
    assert_eq!(d.popup, Some((Type, 0)));
    key(&mut d, Key::Down);
    d.draw(&mut Canvas::new(640, 480));
    key(&mut d, Key::Enter);
    assert_eq!(d.name.text(), "*.log");
    let mods = Mods {
        cmd: true,
        shift: true,
        ..Mods::default()
    };
    assert_eq!(
        d.input(&Input::Key(Key::Char('o'), mods), 640, 480),
        Response::Native
    );
    let mut d = dir.save("test.txt");
    assert_eq!(
        d.input(&Input::Key(Key::Char('s'), mods), 640, 480),
        Response::Native
    );
}

#[test]
fn original_vga_common_dialog_controls() {
    // Compare against original Win3.1 Open and Save As, with the same visible
    // data. The native Mac picker button occupies the old optional Help slot.
    let dir = Temp::new();
    for (save, checksum) in [(false, 0x3a0cb079b6cb2137), (true, 0xbc54a8e2191af188)] {
        let mut d = FileDialog::at(dir.0.clone(), save.then(|| "*.txt".to_owned()), vec!["txt"]);
        d.dir = PathBuf::from("c:\\windows");
        d.drives = vec![("c:".into(), PathBuf::from("/"))];
        d.listing = Listing {
            files: vec!["setup.txt".into()],
            folders: ["/", "/windows", "/windows/system", "/windows/temp"]
                .map(PathBuf::from)
                .to_vec(),
            depth: 2,
        };
        d.first_dir = 0;
        d.now = if save { 750 } else { 0 };
        let mut c = Canvas::new(640, 480);
        d.draw(&mut c);
        let mut hash = 0xcbf29ce484222325u64;
        for y in 79..326 {
            for x in 88..560 {
                if (457..545).contains(&x) && (178..201).contains(&y) {
                    continue;
                }
                hash = (hash ^ u64::from(c.pixels[640 * y + x])).wrapping_mul(0x100000001b3);
            }
        }
        assert_eq!(hash, checksum);
    }
}

#[test]
fn window_close_key_cancels_one_dialog_at_a_time() {
    let dir = Temp::new();
    for chord in [
        Input::Key(
            Key::Char('w'),
            Mods {
                cmd: true,
                ..Mods::default()
            },
        ),
        Input::Key(
            Key::F(4),
            Mods {
                alt: true,
                ..Mods::default()
            },
        ),
    ] {
        let mut d = dir.open();
        d.activate(Type);
        assert!(d.popup.is_some());
        assert_eq!(d.input(&chord, 640, 480), Response::Pending);
        assert!(d.popup.is_none());
        d.warn("File not found.");
        assert_eq!(d.input(&chord, 640, 480), Response::Pending);
        assert!(d.alert.is_none());
        assert_eq!(d.input(&chord, 640, 480), Response::Cancel);
    }
}
