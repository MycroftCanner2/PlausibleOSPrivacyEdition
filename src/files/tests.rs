use super::*;
use std::{
    fs::{self, create_dir, write},
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant},
};

const CLIENT: Rect = Rect::new(0, 0, 632, 434);

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        static SERIAL: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "plausibleos-winfile-{}-{}",
            std::process::id(),
            SERIAL.fetch_add(1, Ordering::Relaxed)
        ));
        create_dir(&path).unwrap();
        Self(path.canonicalize().unwrap())
    }
    fn files(&self) -> Files {
        let mut f = Files::new(self.0.clone());
        ready(&mut f);
        f
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn wait(f: &mut Files) -> Action {
    let start = Instant::now();
    loop {
        let result = f.event(Event::Tick(100), CLIENT.w, CLIENT.h);
        if f.pending.is_none() {
            return result;
        }
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "directory scan timed out"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}
fn ready(f: &mut Files) {
    let result = wait(f);
    assert!(matches!(result, Action::None), "{result:?}");
}
fn labels(f: &Files) -> Vec<&str> {
    f.list.entries.iter().map(|e| e.label.as_str()).collect()
}
fn command(f: &mut Files, cmd: &'static str) -> Action {
    f.event(Event::Command(cmd), CLIENT.w, CLIENT.h)
}
fn click(f: &mut Files, x: i32, y: i32, n: u8) -> Action {
    f.event(
        Event::Down(x, y, Mouse::Left, Mods::default(), n),
        CLIENT.w,
        CLIENT.h,
    )
}
fn key(f: &mut Files, k: Key) -> Action {
    f.event(Event::Key(k, Mods::default()), CLIENT.w, CLIENT.h)
}

#[test]
fn compare_dta_and_get_dir_status() {
    let dir = Scratch::new();
    create_dir(dir.0.join("subdir")).unwrap();
    for (name, bytes) in [
        ("a.zz.txt", 2),
        ("B.bmp", 2),
        ("X.txt", 4),
        ("README", 1),
        (".secret", 8),
    ] {
        write(dir.0.join(name), vec![0; bytes]).unwrap();
    }
    let mut f = dir.files();
    assert_eq!(
        labels(&f),
        ["subdir", "a.zz.txt", "B.bmp", "readme", "X.txt"]
    );
    assert_eq!(f.list.item_path(0).as_deref(), dir.0.parent());
    assert_eq!(f.status_text().1, "Total 5 file(s) (9 bytes)");
    command(&mut f, "type");
    ready(&mut f);
    // First dot sorting is the original CompareDTA rule.
    assert_eq!(
        labels(&f),
        ["subdir", "readme", "B.bmp", "X.txt", "a.zz.txt"]
    );
    command(&mut f, "size");
    ready(&mut f);
    assert_eq!(
        labels(&f),
        ["subdir", "X.txt", "a.zz.txt", "B.bmp", "readme"]
    );
    command(&mut f, "select_all");
    assert_eq!(f.status_text().0, "Selected 5 file(s) (9 bytes)");
    assert!(matches!(command(&mut f,"copy_path"),Action::Copy(text) if text.lines().count()==5));
    command(&mut f, "hidden");
    ready(&mut f);
    assert!(labels(&f).contains(&".secret"));
    assert_eq!(f.status_text().0, "Selected 5 file(s) (9 bytes)");
    assert_eq!(f.status_text().1, "Total 6 file(s) (17 bytes)");
    command(&mut f, "date");
    ready(&mut f);
    assert_eq!(f.sort, Sort::Modified);
    assert_eq!(f.list.entries[0].kind, FileType::Directory);
    assert!(
        f.list.entries[1..]
            .windows(2)
            .all(|pair| pair[0].modified >= pair[1].modified)
    );
}

#[test]
fn file_activation_runs_only_internal_associations() {
    let dir = Scratch::new();
    for name in ["hello.txt", "photo.PNG", "launch.exe"] {
        write(dir.0.join(name), b"hello").unwrap();
    }
    let mut f = dir.files();
    let l = Layout::new(&f, CLIENT);
    let (x, y) = (l.files.x + 8, l.files.y + 6);
    let action = click(&mut f, x, y + ITEM, 2);
    assert!(matches!(action,Action::OpenFile(path) if path==dir.0.join("hello.txt")));
    assert!(matches!(
        click(&mut f, x, y + 2 * ITEM, 2),
        Action::Message(_, _)
    ));
    key(&mut f, Key::End);
    assert!(
        matches!(key(&mut f,Key::Enter),Action::OpenFile(path) if path==dir.0.join("photo.PNG"))
    );
    assert!(matches!(command(&mut f,"info"),Action::Message(_,body) if body.contains("photo.PNG")));
    fs::remove_file(dir.0.join("photo.PNG")).unwrap();
    assert!(matches!(f.open(), Action::Message(_, _)));
}

#[cfg(unix)]
#[test]
fn links_and_special_files_are_never_opened() {
    use std::os::unix::{fs::symlink, net::UnixListener};
    let scratch = Scratch::new();
    let dir = &scratch.0;
    write(dir.join("doc.txt"), b"safe").unwrap();
    symlink(dir.join("doc.txt"), dir.join("link.txt")).unwrap();
    let _socket = UnixListener::bind(dir.join("socket.txt")).unwrap();
    let mut f = scratch.files();
    f.focus = Focus::Directory;
    for i in [2, 3] {
        f.caret = i;
        assert!(matches!(f.open(), Action::Message(_, _)));
    }
    f.caret = 1;
    fs::rename(dir.join("doc.txt"), dir.join("moved.txt")).unwrap();
    symlink("moved.txt", dir.join("doc.txt")).unwrap();
    assert!(matches!(f.open(), Action::Message(_, _)));
}

#[test]
fn drive_from_point_and_navigation_are_bounded() {
    let dir = Scratch::new();
    create_dir(dir.0.join("Documents")).unwrap();
    create_dir(dir.0.join("Downloads")).unwrap();
    create_dir(dir.0.join("Documents/new")).unwrap();
    let mut f = dir.files();
    let l = Layout::new(&f, CLIENT);
    let a = drive_rect(l.drives, 0);
    let z = drive_rect(l.drives, 2);
    assert_eq!(drive_from_point(l.drives, a.x, a.y + 2), None);
    click(&mut f, z.x + 1, z.y + 2, 1);
    click(&mut f, a.x + 1, a.y + 2, 1);
    ready(&mut f);
    assert_eq!(f.list.location.title(), "A:\\*.*");
    assert!(f.list.location.parent().is_none());
    click(&mut f, l.files.x + 3, l.files.y + 3, 2);
    ready(&mut f);
    assert_eq!(f.list.location.title(), "A:\\new\\*.*");
    key(&mut f, Key::Backspace);
    ready(&mut f);
    key(&mut f, Key::Backspace);
    ready(&mut f);
    assert_eq!(f.list.location.path, dir.0.join("Documents"));
    command(&mut f, "home");
    ready(&mut f);
    assert_eq!(f.list.location.path, dir.0);
    f.navigate(Location::home(&dir.0.join("missing")));
    assert!(matches!(wait(&mut f), Action::Message(_, _)));
    assert_eq!(f.list.location.path, dir.0);
}

#[test]
fn vga_frames_and_drive_metrics() {
    let dir = Scratch::new();
    let f = dir.files();
    let r = Rect::new(4, 42, 632, 434);
    let l = Layout::new(&f, r);
    // Reference 640x480 File Manager, client origin (4,42).
    assert_eq!(l.child, Rect::new(4, 42, 500, 279));
    assert_eq!(l.status, Rect::new(4, 453, 632, 23));
    assert_eq!(l.tree, Rect::new(8, 89, 233, 212));
    assert_eq!(l.files, Rect::new(262, 89, 238, 212));
    assert_eq!(l.rows, 13);
    assert_eq!(drive_rect(l.drives, 1), Rect::new(52, 65, 44, 22));
    let mut c = Canvas::new(640, 480);
    c.clear(TEAL);
    f.draw(&mut c, r, true, 0);
    let pixel = |x: usize, y: usize| c.pixels[y * 640 + x];
    assert_eq!(pixel(53, 66), NAVY);
    assert_eq!(pixel(12, 456), DARK);
    assert_eq!(pixel(12, 473), WHITE);
    assert_eq!(pixel(100, 88), BLACK);
    assert_eq!(pixel(250, 250), WHITE);
    assert_eq!(pixel(520, 120), WHITE);
    assert_eq!(pixel(2, 50), TEAL);
}

#[test]
fn list_scroll_resize_and_details_preserve_the_selected_document() {
    let dir = Scratch::new();
    for n in 0..94 {
        write(dir.0.join(format!("file-{n:03}.txt")), b"abc").unwrap();
    }
    let mut f = dir.files();
    key(&mut f, Key::Tab);
    assert_eq!(f.focus, Focus::Directory);
    key(&mut f, Key::End);
    let last = dir.0.join("file-093.txt");
    assert_eq!(f.selected_path(), Some(last.clone()));
    let l = Layout::new(&f, CLIENT);
    assert!(l.pos(Axis::ListX) > 0);
    command(&mut f, "details");
    let l = Layout::new(&f, CLIENT);
    assert!(l.pos(Axis::ListY) > 0);
    assert_eq!(f.selected_path(), Some(last));
    let s = l.bars[Axis::ListY as usize];
    assert_eq!(s.drag_to(BAR), 0);
    assert_eq!(s.drag_to(BAR + s.travel()), s.max);
    for cmd in [
        "tree", "dir", "both", "max", "min", "restore", "names", "details",
    ] {
        command(&mut f, cmd);
        for (w, h) in [(320, 160), (560, 320), (632, 434)] {
            let mut c = Canvas::new(w, h);
            f.draw(&mut c, Rect::new(0, 0, w, h), true, 0);
        }
    }
}

#[test]
fn compact_path_preserves_suffix_and_utf8() {
    for path in [r"C:\WINDOWS\*.*", r"A:\Résumé\Projects\東京\*.*"] {
        assert_eq!(compact_path(path, 1000), path);
        let short = compact_path(path, 80);
        assert!(short.ends_with(r"...\*.*"));
        assert!(Font::System.width(&short) <= 80);
    }
    assert_eq!(draw::add_commas(0), "0");
    assert_eq!(draw::add_commas(999), "999");
    assert_eq!(draw::add_commas(1000), "1,000");
    assert_eq!(draw::add_commas(u64::MAX), "18,446,744,073,709,551,615");
}

fn modified_key(f: &mut Files, k: Key, m: Mods) -> Action {
    f.event(Event::Key(k, m), CLIENT.w, CLIENT.h)
}
fn text(f: &mut Files, input: &str) {
    f.event(Event::Text(input.into()), CLIENT.w, CLIENT.h);
}

#[test]
fn select_files_dialog_applies_patterns_without_dismissing() {
    let dir = Scratch::new();
    for name in ["résumé.txt", "one.bmp", "two.txt", "file name.json"] {
        write(dir.0.join(name), b"data").unwrap();
    }
    let mut f = dir.files();
    let alt = Mods {
        alt: true,
        ..Default::default()
    };
    let ctrl = Mods {
        ctrl: true,
        ..Default::default()
    };
    command(&mut f, "select");
    assert!(f.inactive_title());
    text(&mut f, r#"*.TXT, "file name.json""#);
    key(&mut f, Key::Enter);
    assert_eq!(f.selected_count, 3);
    assert_eq!(f.selected_size, 12);
    assert!(!f.selection.contains(&0));
    assert!(f.inactive_title());
    modified_key(&mut f, Key::Char('f'), alt);
    text(&mut f, "*.txt");
    modified_key(&mut f, Key::Char('d'), alt);
    assert_eq!(f.selected_count, 1);
    assert_eq!(f.selected_path(), Some(dir.0.join("file name.json")));
    modified_key(&mut f, Key::Char('c'), alt);
    assert!(!f.inactive_title());
    modified_key(&mut f, Key::Char('/'), ctrl);
    assert_eq!(f.selected_count, 4);
    modified_key(&mut f, Key::Char('\\'), ctrl);
    assert_eq!(f.selected_count, 0);
    command(&mut f, "select");
    key(&mut f, Key::Escape);
    assert_eq!(f.selected_count, 0);
}

#[test]
fn tree_control_keys_follow_parent_children_and_siblings() {
    let dir = Scratch::new();
    for path in ["apple", "apple/one", "apple/two", "banana", "cherry"] {
        create_dir(dir.0.join(path)).unwrap();
    }
    let mut f = dir.files();
    f.navigate(Location {
        drive: 1,
        root: dir.0.clone(),
        path: dir.0.clone(),
    });
    ready(&mut f);
    let ctrl = Mods {
        ctrl: true,
        ..Default::default()
    };
    key(&mut f, Key::Right);
    assert_eq!(f.selected_path(), Some(dir.0.join("apple")));
    key(&mut f, Key::Enter);
    ready(&mut f);
    assert_eq!(f.list.current, 1);
    assert_eq!(f.list.guides, [1]);
    assert_eq!(f.tree_len(), 6);
    key(&mut f, Key::Right);
    assert_eq!(f.selected_path(), Some(dir.0.join("apple/one")));
    modified_key(&mut f, Key::Down, ctrl);
    assert_eq!(f.selected_path(), Some(dir.0.join("apple/two")));
    key(&mut f, Key::Left);
    assert_eq!(f.selected_path(), Some(dir.0.join("apple")));
    modified_key(&mut f, Key::Down, ctrl);
    assert_eq!(f.selected_path(), Some(dir.0.join("banana")));
    modified_key(&mut f, Key::Up, ctrl);
    assert_eq!(f.selected_path(), Some(dir.0.join("apple")));
    text(&mut f, "-");
    assert_eq!(f.tree_len(), 4);
    key(&mut f, Key::Down);
    assert_eq!(f.selected_path(), Some(dir.0.join("banana")));
    key(&mut f, Key::Up);
    text(&mut f, "+");
    assert_eq!(f.tree_len(), 6);
    text(&mut f, "\\");
    assert_eq!(f.selected_path(), Some(dir.0.clone()));
}

#[test]
fn char_to_item_wraps_and_accepts_longer_prefixes() {
    let dir = Scratch::new();
    for name in ["a.txt", "abacus.txt", "blue.txt", "book.txt"] {
        write(dir.0.join(name), b"text").unwrap();
    }
    let mut f = dir.files();
    key(&mut f, Key::Tab);
    key(&mut f, Key::Home);
    text(&mut f, "A");
    assert_eq!(f.selected_path(), Some(dir.0.join("a.txt")));
    text(&mut f, "a");
    assert_eq!(f.selected_path(), Some(dir.0.join("abacus.txt")));
    text(&mut f, "A");
    assert_eq!(f.selected_path(), Some(dir.0.join("a.txt")));
    f.event(Event::Tick(1000), CLIENT.w, CLIENT.h);
    text(&mut f, "B");
    text(&mut f, "o");
    assert_eq!(f.selected_path(), Some(dir.0.join("book.txt")));
}

#[test]
fn escape_cancels_queued_scans_and_restores_view() {
    let dir = Scratch::new();
    create_dir(dir.0.join("Downloads")).unwrap();
    write(dir.0.join("Downloads/child.txt"), b"data").unwrap();
    let mut f = dir.files();
    command(&mut f, "downloads");
    command(&mut f, "hidden");
    command(&mut f, "date");
    assert!(f.pending.is_some());
    assert_eq!(f.cursor(0, 0), Cursor::Wait);
    key(&mut f, Key::Escape);
    assert!(f.pending.is_none());
    assert_eq!(f.sort, Sort::Name);
    assert!(!f.hidden);
    key(&mut f, Key::F(5));
    ready(&mut f);
    assert_eq!(f.list.location.path, dir.0);
    assert_eq!(labels(&f), ["Downloads"]);
}

#[test]
fn child_menu_move_resize_status_and_close() {
    let dir = Scratch::new();
    let mut f = dir.files();
    let original = f.normal;
    let alt = Mods {
        alt: true,
        ..Default::default()
    };
    modified_key(&mut f, Key::Char('-'), alt);
    key(&mut f, Key::Char('m'));
    key(&mut f, Key::Right);
    key(&mut f, Key::Down);
    assert_eq!(f.normal, original.offset(8, 8));
    key(&mut f, Key::Escape);
    assert_eq!(f.normal, original);
    modified_key(&mut f, Key::Char('-'), alt);
    key(&mut f, Key::Char('s'));
    key(&mut f, Key::Right);
    key(&mut f, Key::Down);
    key(&mut f, Key::Enter);
    assert_eq!(f.normal.w, original.w + 8);
    assert_eq!(f.normal.h, original.h + 8);
    assert!(f.keyboard_frame.is_none());
    command(&mut f, "status");
    assert_eq!(Layout::new(&f, CLIENT).desktop, CLIENT);
    command(&mut f, "max");
    assert!(f.mdi_maximized());
    command(&mut f, "mdi_restore");
    assert!(!f.mdi_maximized());
    let button = chrome::system(f.normal);
    click(&mut f, button.x + 3, button.y + 3, 1);
    assert!(matches!(
        click(&mut f, button.x + 3, button.y + 3, 2),
        Action::Close
    ));
}

#[test]
fn large_directory_cap_reports_partial_results_and_recovers() {
    let dir = Scratch::new();
    for n in 0..10 {
        write(dir.0.join(format!("file-{n}.txt")), b"ab").unwrap();
    }
    let mut f = dir.files();
    // Use the same worker and bound as production with a small test limit.
    f.reader = Reader::with_limit(4);
    command(&mut f, "refresh");
    ready(&mut f);
    assert!(f.list.truncated);
    assert_eq!(f.list.entries.len(), 4);
    assert_eq!(f.list.total_bytes, 8);
    assert_eq!(f.status_text().1, "First 4 entries shown");
    for n in 4..10 {
        fs::remove_file(dir.0.join(format!("file-{n}.txt"))).unwrap();
    }
    command(&mut f, "refresh");
    ready(&mut f);
    assert!(!f.list.truncated);
    assert_eq!(f.status_text().1, "Total 4 file(s) (8 bytes)");
}

#[cfg(unix)]
#[test]
fn stale_directory_replaced_with_link_does_not_redirect_navigation() {
    use std::os::unix::fs::symlink;
    let dir = Scratch::new();
    let path = dir.0.join("child");
    create_dir(&path).unwrap();
    let mut f = dir.files();
    fs::rename(&path, dir.0.join("moved")).unwrap();
    symlink("moved", &path).unwrap();
    key(&mut f, Key::Right);
    key(&mut f, Key::Enter);
    assert!(matches!(wait(&mut f), Action::Message(_, _)));
    assert_eq!(f.list.location.path, dir.0);
}

#[test]
fn sorting_retains_mass_selection_caret_and_anchor() {
    let dir = Scratch::new();
    for (name, size) in [("a.txt", 1), ("b.txt", 3), ("c.txt", 2)] {
        write(dir.0.join(name), vec![0; size]).unwrap();
    }
    let mut f = dir.files();
    command(&mut f, "dir");
    assert_eq!(f.selected_count, 1);
    let shift = Mods {
        shift: true,
        ..Default::default()
    };
    modified_key(&mut f, Key::End, shift);
    assert_eq!(f.selected_count, 3);
    command(&mut f, "size");
    ready(&mut f);
    assert_eq!(f.selected_count, 3);
    assert_eq!(f.selected_path(), Some(dir.0.join("c.txt")));
    assert_eq!(f.list.item_path(f.anchor), Some(dir.0.join("a.txt")));
}

#[test]
fn child_caption_buttons_require_mouse_release_and_split_reopens() {
    let dir = Scratch::new();
    let mut f = dir.files();
    let m = Mods::default();
    let max = chrome::maximize(f.normal);
    click(&mut f, max.x + 5, max.y + 5, 1);
    assert_eq!(f.state, State::Normal);
    f.event(Event::Move(0, 0, m), CLIENT.w, CLIENT.h);
    f.event(Event::Up(0, 0, Mouse::Left, m), CLIENT.w, CLIENT.h);
    assert_eq!(f.state, State::Normal);
    click(&mut f, max.x + 5, max.y + 5, 1);
    f.event(
        Event::Up(max.x + 5, max.y + 5, Mouse::Left, m),
        CLIENT.w,
        CLIENT.h,
    );
    assert!(f.mdi_maximized());
    for cmd in ["tree", "dir"] {
        command(&mut f, cmd);
        let l = Layout::new(&f, CLIENT);
        assert_eq!(l.divider.x, l.drives.x);
        click(&mut f, l.divider.x + 1, l.divider.y + 4, 1);
        f.event(Event::Move(180, 150, m), CLIENT.w, CLIENT.h);
        f.event(Event::Up(180, 150, Mouse::Left, m), CLIENT.w, CLIENT.h);
        assert_eq!(f.view, View::Both);
        assert_eq!(Layout::new(&f, CLIENT).divider.x, 180);
    }
}

/// Win3.1's source-built, 640x480 File Manager reference. Reconstruct
/// only the names and lengths of the 73 files. All file data is sparse
/// zeroes. No Windows binaries, DOS, or reference image are needed here.
fn source_built_volume(no_mouse: bool) -> (Scratch, Files) {
    let dir = Scratch::new();
    let root = dir.0.clone();
    let windows = root.join("WINDOWS");
    create_dir(root.join("DOS")).unwrap();
    create_dir(&windows).unwrap();
    create_dir(windows.join("SYSTEM")).unwrap();
    create_dir(windows.join("TEMP")).unwrap();
    for (name, size) in DOS_METADATA {
        // NOMOUSE.DRV increases SYSTEM.INI by two bytes in cursor-free captures.
        let len = *size
            + if no_mouse && *name == "SYSTEM.INI" {
                2
            } else {
                0
            };
        fs::File::create(windows.join(name))
            .unwrap()
            .set_len(len)
            .unwrap();
    }
    let mut f = Files::new(root.clone());
    f.navigate(Location {
        drive: 1,
        root: root.clone(),
        path: root.clone(),
    });
    ready(&mut f);
    let l = Layout::new(&f, CLIENT);
    // Select the Windows node in the left pane. Its sibling must remain.
    click(&mut f, l.tree.x + 28, l.tree.y + 2 * ITEM + 7, 1);
    ready(&mut f);
    assert_eq!(f.list.location.path, windows);
    assert_eq!(f.list.entries.len(), 75);
    assert_eq!(
        f.list.total_bytes,
        if no_mouse { 6_474_103 } else { 6_474_101 }
    );
    assert_eq!(f.list.column_width, 86);
    // Use the DOS volume's reported free/total KiB rather than test APFS.
    f.list.volume = Some((1_966_080, 2_097_120));
    (dir, f)
}

fn screen(f: &Files, cursor: bool) -> Canvas {
    let mut c = Canvas::new(640, 480);
    let frame = chrome::Frame::standard(Rect::new(0, 0, 640, 480));
    let active = !f.inactive_title();
    frame.draw(&mut c, &f.title(), active, None);
    let mut bar = frame.menubar();
    if f.mdi_maximized() {
        bar.x += 19;
        bar.w -= 38;
    }
    crate::menu::bar(&mut c, bar, &f.menus(), false, None);
    f.draw(&mut c, frame.client(), active, 0);
    f.overlay(&mut c, frame.client(), f.now);
    if cursor {
        crate::pointer::draw_cursor(&mut c, 320, 240, Cursor::Arrow);
    }
    c
}

fn checksum(c: Canvas, ignore: Rect) -> u64 {
    // FNV-1a over RGB bytes, left-to-right, top-to-bottom. Expected
    // checksum measured from the original WINFILE.EXE VGA capture.
    let mut hash = 0xcbf29ce484222325_u64;
    for (index, color) in c.pixels.into_iter().enumerate() {
        if ignore.contains((index % 640) as i32, (index / 640) as i32) {
            continue;
        }
        for &channel in &color.to_be_bytes()[1..] {
            hash = (hash ^ u64::from(channel)).wrapping_mul(0x100000001b3);
        }
    }
    hash
}

#[test]
fn source_built_volume_matches_all_vga_pixels() {
    let (_dir, f) = source_built_volume(false);
    assert_eq!(
        checksum(screen(&f, true), Rect::default()),
        0xb7c0027bfb7324e6
    );
}

#[test]
fn source_built_dialog_and_views() {
    let (_dir, mut f) = source_built_volume(true);
    command(&mut f, "select");
    assert_eq!(
        checksum(screen(&f, false), Rect::default()),
        0x48a40411d6ec76aa
    );
    key(&mut f, Key::Escape);
    command(&mut f, "details");
    // Creation timestamps on the temporary host volume vary. Exclude
    // only the date/time field at the right edge of the visible pane.
    let dates = Rect::new(414, 89, 70, 212);
    assert_eq!(checksum(screen(&f, false), dates), 0x56ff4ffae330c557);
    command(&mut f, "names");
    command(&mut f, "max");
    assert_eq!(
        checksum(screen(&f, false), Rect::default()),
        0xfd7635558f326ee7
    );
}

#[test]
fn operation_dialog_references() {
    let (_dir, mut f) = source_built_volume(true);
    // WINFILE.EXE, 640x480, unmodified VGA palette with NOMOUSE.DRV.
    // Copy and Move were captured during the blink's off phase.
    for (cmd, tick, expected) in [
        ("mkdir", 0, 0x90f8c4892d99ec44),
        ("", 0, 0x66ef8bd5d3c84501),
        ("rename", 0, 0x55853e67a6ca6630),
        ("copy", 500, 0x4df0cf628c059ff7),
        ("move", 500, 0xd978b0bae9d4c347),
    ] {
        if cmd.is_empty() {
            key(&mut f, Key::Tab);
            text(&mut f, "2");
        } else {
            assert!(matches!(command(&mut f, cmd), Action::None));
        }
        f.event(Event::Tick(tick), CLIENT.w, CLIENT.h);
        assert_eq!(
            checksum(screen(&f, false), Rect::default()),
            expected,
            "{cmd}"
        );
        if !cmd.is_empty() {
            key(&mut f, Key::Escape);
        }
    }
}

mod mutations;

const DOS_METADATA: &[(&str, u64)] = &[
    ("256COLOR.BMP", 5078),
    ("ARCADE.BMP", 630),
    ("ARCHES.BMP", 10358),
    ("ARGYLE.BMP", 630),
    ("CALC.EXE", 43072),
    ("CALENDAR.EXE", 59824),
    ("CANYON.MID", 33883),
    ("CARDFILE.EXE", 93184),
    ("CARS.BMP", 630),
    ("CASTLE.BMP", 778),
    ("CHARMAP.EXE", 22016),
    ("CHIMES.WAV", 15920),
    ("CHITZ.BMP", 19918),
    ("CHORD.WAV", 24982),
    ("CLIPBRD.EXE", 18512),
    ("CLOCK.EXE", 16416),
    ("CONTROL.EXE", 15872),
    ("DING.WAV", 11598),
    ("EGYPT.BMP", 630),
    ("EMM386.EXE", 110174),
    ("FLOCK.BMP", 1630),
    ("HIMEM.SYS", 13824),
    ("HONEY.BMP", 854),
    ("LEAVES.BMP", 15118),
    ("MARBLE.BMP", 27646),
    ("MOUSE.INI", 24),
    ("MPLAYER.EXE", 66128),
    ("NETWORKS.WRI", 68096),
    ("NOTEPAD.EXE", 32736),
    ("PACKAGER.EXE", 76480),
    ("PBRUSH.DLL", 6766),
    ("PBRUSH.EXE", 183376),
    ("PIFEDIT.EXE", 55168),
    ("PRINTERS.WRI", 44928),
    ("PRINTMAN.EXE", 43248),
    ("PROGMAN.EXE", 115312),
    ("PROGMAN.INI", 33),
    ("README.WRI", 99584),
    ("RECORDER.DLL", 10414),
    ("RECORDER.EXE", 39152),
    ("REDBRICK.BMP", 630),
    ("REG.DAT", 352),
    ("RIVETS.BMP", 630),
    ("SCRNSAVE.SCR", 5328),
    ("SETUP.EXE", 422080),
    ("SETUP.INI", 92),
    ("SETUP.TXT", 41724),
    ("SMARTDRV.EXE", 43609),
    ("SOL.EXE", 180688),
    ("SOUNDREC.EXE", 174519),
    ("SQUARES.BMP", 630),
    ("SSFLYWIN.SCR", 16160),
    ("SSMARQUE.SCR", 16896),
    ("SSMYST.SCR", 19456),
    ("SSSTARS.SCR", 14400),
    ("SYSINI.WRI", 53760),
    ("SYSTEM.INI", 1019),
    ("TADA.WAV", 27804),
    ("TARTAN.BMP", 32886),
    ("TASKMAN.EXE", 3744),
    ("TERMINAL.EXE", 148160),
    ("THATCH.BMP", 598),
    ("WIN.COM", 44170),
    ("WIN.INI", 2776),
    ("WIN386.SWP", 3145728),
    ("WINFILE.EXE", 146864),
    ("WININI.WRI", 31104),
    ("WINLOGO.BMP", 38518),
    ("WINMINE.EXE", 27776),
    ("WINTUTOR.DAT", 57356),
    ("WINTUTOR.EXE", 124416),
    ("WRITE.EXE", 244976),
    ("ZIGZAG.BMP", 630),
];
