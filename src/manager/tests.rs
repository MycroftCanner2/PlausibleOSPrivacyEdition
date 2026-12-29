use super::*;

fn event(pm: &mut Manager, e: Event) -> Action {
    pm.event(e, 504, 290)
}
fn key(pm: &mut Manager, k: Key) -> Action {
    event(pm, Event::Key(k, Mods::default()))
}
fn command(pm: &mut Manager, s: &'static str) -> Action {
    event(pm, Event::Command(s))
}
fn down(pm: &mut Manager, x: i32, y: i32, n: u8) -> Action {
    event(pm, Event::Down(x, y, Mouse::Left, Mods::default(), n))
}
fn up(pm: &mut Manager, x: i32, y: i32) {
    event(pm, Event::Up(x, y, Mouse::Left, Mods::default()));
}

// FNV-1a on RGB rows in the user-supplied source build's cursor-free VGA
// oracle. A snapshot covers every pixel of Program Manager's MDI client,
// including obscured group frames, selection, wrapping and scrollbars.
fn client_hash(pm: &Manager) -> u64 {
    let mut c = Canvas::new(640, 480);
    let r = Rect::new(72, 90, 504, 290);
    pm.draw(&mut c, r, true, 0);
    let mut hash = 0xcbf29ce484222325u64;
    for y in r.y..r.bottom() {
        for x in r.x..r.right() {
            for byte in &c.get_pixel(x, y).unwrap().to_be_bytes()[1..] {
                hash = (hash ^ u64::from(*byte)).wrapping_mul(0x100000001b3);
            }
        }
    }
    hash
}

#[test]
fn stock_vga_desktop_and_accessories() {
    let mut pm = Manager::default();
    assert_eq!(client_hash(&pm), 0x64ad42d788f6cfdd);
    assert_eq!(
        pm.icon_rect(Kind::Files, 504, 290),
        Some(Rect::new(93, 91, 32, 32))
    );
    down(&mut pm, 200, 56, 1);
    up(&mut pm, 200, 56);
    assert_eq!(client_hash(&pm), 0x99da4dabe5f83581);
    let icon = pm.icon_rect(Kind::Notepad, 504, 290).unwrap();
    assert!(matches!(
        down(&mut pm, icon.x + 7, icon.y + 4, 1),
        Action::None
    ));
    assert!(matches!(
        down(&mut pm, icon.x + 7, icon.y + 4, 2),
        Action::Launch(Kind::Notepad)
    ));
}

#[test]
fn maximize_and_restore() {
    let mut pm = Manager::default();
    let normal = pm.window(pm.active(), 504, 290);
    down(&mut pm, 220, 78, 2);
    assert_eq!(pm.title(), "Program Manager - [Main]");
    assert_eq!(client_hash(&pm), 0x645bd14401978e0c);
    command(&mut pm, "mdi_restore");
    assert_eq!(pm.window(pm.active(), 504, 290), normal);
    assert_eq!(client_hash(&pm), 0x64ad42d788f6cfdd);
}

#[test]
fn run_only_dispatches_known_applications() {
    let mut pm = Manager::default();
    command(&mut pm, "run");
    assert_eq!(client_hash(&pm), 0x8acf9123032873e6);
    for s in [
        "calc && exit",
        "../../notepad.exe",
        "/bin/echo hi",
        "unknown.exe",
    ] {
        event(
            &mut pm,
            Event::Key(
                Key::Char('a'),
                Mods {
                    cmd: true,
                    ..Mods::default()
                },
            ),
        );
        event(&mut pm, Event::Text(s.into()));
        assert!(matches!(key(&mut pm, Key::Enter), Action::Message(..)));
        assert!(pm.dialog.is_some());
    }
    key(&mut pm, Key::Escape);
    for p in PROGRAMS {
        command(&mut pm, "run");
        event(&mut pm, Event::Text(p.command.to_lowercase()));
        assert!(matches!(key(&mut pm,Key::Enter),Action::Launch(kind) if kind==p.kind));
    }
    command(&mut pm, "run");
    event(&mut pm, Event::Text("calc".into()));
    down(&mut pm, 49, 109, 1);
    up(&mut pm, 49, 109);
    assert!(matches!(
        key(&mut pm, Key::Enter),
        Action::LaunchMinimized(Kind::Calc)
    ));
}

#[test]
fn key_window_view_active_item_and_char_window() {
    let mut pm = Manager::default();
    key(&mut pm, Key::Down);
    assert!(matches!(
        key(&mut pm, Key::Enter),
        Action::Launch(Kind::Pif)
    ));
    key(&mut pm, Key::Up);
    assert!(matches!(
        key(&mut pm, Key::Enter),
        Action::Launch(Kind::Files)
    ));
    for _ in 0..5 {
        key(&mut pm, Key::Right);
    }
    assert!(matches!(
        key(&mut pm, Key::Enter),
        Action::Launch(Kind::Setup)
    ));
    assert_eq!(pm.groups[3].scroll, [24, 0]);
    event(&mut pm, Event::Text("c".into()));
    let first = pm.groups[3].items[0].target;
    event(&mut pm, Event::Text("C".into()));
    let second = pm.groups[3].items[0].target;
    assert_ne!(first, second);
    assert!(matches!(
        first,
        Target::Native(Kind::Control | Kind::Clipboard)
    ));
    assert!(matches!(
        second,
        Target::Native(Kind::Control | Kind::Clipboard)
    ));
}

#[test]
fn mdi_cascade_tile_minimize_and_drag() {
    let mut pm = Manager::default();
    for i in 0..4 {
        assert_eq!(
            pm.window(i, 504, 290),
            Rect::new(i as i32 * 22, i as i32 * 22, 416, 202)
        );
    }
    down(&mut pm, 220, 78, 1);
    event(&mut pm, Event::Move(206, 69, Mods::default()));
    up(&mut pm, 206, 69);
    assert_eq!(pm.window(3, 504, 290), Rect::new(52, 57, 416, 202));
    command(&mut pm, "tile");
    assert_eq!(pm.window(3, 504, 290), Rect::new(0, 0, 252, 145));
    assert_eq!(pm.window(2, 504, 290), Rect::new(0, 145, 252, 145));
    assert_eq!(pm.window(1, 504, 290), Rect::new(252, 0, 252, 145));
    command(&mut pm, "cascade");
    assert_eq!(client_hash(&pm), 0x64ad42d788f6cfdd);
    event(
        &mut pm,
        Event::Key(
            Key::F(4),
            Mods {
                ctrl: true,
                ..Mods::default()
            },
        ),
    );
    assert!(pm.groups[3].minimized);
    assert_eq!(pm.active(), 2);
    command(&mut pm, "group4");
    assert!(!pm.groups[3].minimized);
}

#[test]
fn checked_auto_arrange_preserves_active_item() {
    let mut pm = Manager::default();
    let g = &mut pm.groups[3];
    g.items[0].x += 10;
    command(&mut pm, "auto");
    assert!(pm.menus()[1].1[0].checked);
    let g = &pm.groups[3];
    assert_eq!(g.items[0].target, Target::Native(Kind::Files));
    assert_eq!((g.items[0].x, g.items[0].y), (21, 0));
    assert_eq!((g.items[5].x, g.items[5].y), (21, 72));
    assert_eq!(g.view(pm.window(3, 504, 290)).max, [0, 0]);
}

#[test]
fn source_dialog_reference_pixels() {
    let mut pm = Manager::default();
    command(&mut pm, "new");
    assert_eq!(client_hash(&pm), 0x580adbe9d74b2dd4);
    key(&mut pm, Key::Enter);
    assert_eq!(client_hash(&pm), 0x90d97a468f76af5d);
    key(&mut pm, Key::Escape);
    command(&mut pm, "new");
    key(&mut pm, Key::Up);
    key(&mut pm, Key::Enter);
    assert_eq!(client_hash(&pm), 0x3a5fbe92ed097c7c);
    key(&mut pm, Key::Escape);
    command(&mut pm, "props");
    assert_eq!(client_hash(&pm), 0x9bf0f9780299d42c);
    key(&mut pm, Key::Escape);
    assert_eq!(client_hash(&pm), 0x64ad42d788f6cfdd);
}

#[test]
fn new_group_and_shortcut_properties() {
    let mut pm = Manager::default();
    command(&mut pm, "new");
    key(&mut pm, Key::Up);
    key(&mut pm, Key::Enter);
    event(&mut pm, Event::Text("Projects".into()));
    key(&mut pm, Key::Tab);
    event(&mut pm, Event::Text("PROJECTS.GRP".into()));
    key(&mut pm, Key::Enter);
    assert_eq!(pm.active(), 4);
    assert_eq!(pm.groups[4].file, "PROJECTS.GRP");
    command(&mut pm, "new");
    key(&mut pm, Key::Enter);
    for s in ["Editor", "NOTEPAD", "C:\\WIN"] {
        event(&mut pm, Event::Text(s.into()));
        key(&mut pm, Key::Tab);
    }
    key(&mut pm, Key::Char('n'));
    key(&mut pm, Key::Enter);
    assert!(matches!(
        command(&mut pm, "open"),
        Action::Launch(Kind::Notepad)
    ));
    assert_eq!(pm.groups[4].items[0].name, "Editor");
    assert_eq!(pm.groups[4].items[0].working_dir, "C:\\WIN");
    command(&mut pm, "group4");
    let hotkey = Event::Key(
        Key::Char('n'),
        Mods {
            ctrl: true,
            alt: true,
            ..Default::default()
        },
    );
    assert!(matches!(
        event(&mut pm, hotkey),
        Action::Launch(Kind::Notepad)
    ));
    command(&mut pm, "more");
    key(&mut pm, Key::End);
    key(&mut pm, Key::Enter);
    for _ in 0..2 {
        key(&mut pm, Key::Delete);
        key(&mut pm, Key::Enter);
    }
    assert_eq!(pm.groups.len(), 4);
    assert_eq!(pm.active(), 3);
}

#[test]
fn group_system_menu_and_caption_sizing() {
    let mut pm = Manager::default();
    command(&mut pm, "mdi_system");
    assert_eq!(client_hash(&pm), 0x65c90260ac6b869d);
    key(&mut pm, Key::Down);
    key(&mut pm, Key::Enter);
    key(&mut pm, Key::Left);
    assert_eq!(pm.window(3, 504, 290).x, 58);
    key(&mut pm, Key::Escape);
    assert_eq!(client_hash(&pm), 0x64ad42d788f6cfdd);
    assert_eq!(pm.cursor(68, 75), Cursor::SizeNWSE);
    assert_eq!(pm.cursor(68, 105), Cursor::SizeWE);
    down(&mut pm, 68, 75, 1);
    event(&mut pm, Event::Move(60, 65, Mods::default()));
    up(&mut pm, 60, 65);
    assert_eq!(pm.window(3, 504, 290), Rect::new(58, 56, 424, 212));
}

#[test]
fn hotkey_control_applies_win16_modifier_rule() {
    let mut key = None;
    HotKey::edit(&mut key, Key::Char('x'), Mods::default());
    assert_eq!(key, Some(HotKey(0x658)));
    assert_eq!(key.unwrap().title(), "Ctrl + Alt + X");
    HotKey::edit(
        &mut key,
        Key::Char('c'),
        Mods {
            alt: true,
            ..Default::default()
        },
    );
    assert_eq!(key, Some(HotKey(0x658)));
    HotKey::edit(
        &mut key,
        Key::F(9),
        Mods {
            shift: true,
            ctrl: true,
            ..Default::default()
        },
    );
    assert_eq!(key.unwrap().title(), "Ctrl + Shift + F9");
    assert_eq!(HotKey::from_profile(&key.unwrap().0.to_string()), key);
    HotKey::edit(&mut key, Key::Backspace, Mods::default());
    assert_eq!(key, None);
}

#[test]
fn move_copy_and_delete_dialogs() {
    let mut pm = Manager::default();
    key(&mut pm, Key::F(7));
    assert_eq!(client_hash(&pm), 0x6b69f65ebf3480b2);
    key(&mut pm, Key::F(4));
    assert_eq!(client_hash(&pm), 0xf6c5127005dfb881);
    key(&mut pm, Key::Down);
    key(&mut pm, Key::Escape); // restore the initial choice, not the dialog
    assert_eq!(client_hash(&pm), 0x6b69f65ebf3480b2);
    key(&mut pm, Key::Escape);
    key(&mut pm, Key::F(8));
    assert_eq!(client_hash(&pm), 0x53830b0d001e4114);
    key(&mut pm, Key::Escape);
    key(&mut pm, Key::Delete);
    assert_eq!(client_hash(&pm), 0xd5ad5519c2d136c1);
    key(&mut pm, Key::Tab);
    key(&mut pm, Key::Enter);
    assert_eq!(client_hash(&pm), 0x64ad42d788f6cfdd);
    // MoveDlgProc / CopyDlgProc deliberately keep the source in focus.
    key(&mut pm, Key::F(8));
    key(&mut pm, Key::Enter);
    assert_eq!(pm.groups[2].items[0].target, Target::Native(Kind::Files));
    assert_eq!(pm.groups[3].items.len(), 8);
    assert_eq!(pm.active(), 3);
    key(&mut pm, Key::F(7));
    down(&mut pm, 265, 104, 1);
    up(&mut pm, 265, 104);
    down(&mut pm, 59, 132, 1);
    up(&mut pm, 59, 132);
    key(&mut pm, Key::Enter);
    assert_eq!(pm.groups[1].items[0].target, Target::Native(Kind::Files));
    assert_eq!(pm.groups[3].items.len(), 7);
    assert_eq!(pm.active(), 3);
}

#[test]
fn single_line_selection_and_legacy_shortcuts() {
    let mut edit = edit::Edit::default();
    edit.set("Cost €");
    edit.key(Key::Left, Mods::default());
    edit.key(
        Key::Right,
        Mods {
            shift: true,
            ..Default::default()
        },
    );
    let copy = edit.key(
        Key::Insert,
        Mods {
            ctrl: true,
            ..Default::default()
        },
    );
    assert!(matches!(copy,Action::Copy(t) if t=="€"));
    let cut = edit.key(
        Key::Delete,
        Mods {
            shift: true,
            ..Default::default()
        },
    );
    assert!(matches!(cut,Action::Copy(t) if t=="€"));
    assert_eq!(edit.text, "Cost ");
    edit.insert("£\r\nsecond line");
    assert_eq!(edit.text, "Cost £");
    edit.select_all();
    edit.limit = 4;
    edit.insert("ÆØÅ漢字");
    assert_eq!(edit.text, "ÆØÅ漢");
}

#[test]
fn minimized_launch_and_keyboard_browse() {
    let mut pm = Manager::default();
    let shift = Mods {
        shift: true,
        ..Default::default()
    };
    let alt = Mods {
        alt: true,
        ..Default::default()
    };
    assert!(matches!(
        event(&mut pm, Event::Key(Key::Enter, shift)),
        Action::LaunchMinimized(Kind::Files)
    ));
    command(&mut pm, "run");
    event(&mut pm, Event::Key(Key::Char('b'), alt));
    event(&mut pm, Event::Text("notepad".into()));
    key(&mut pm, Key::Enter);
    event(&mut pm, Event::Key(Key::Char('m'), alt));
    assert!(matches!(
        key(&mut pm, Key::Enter),
        Action::LaunchMinimized(Kind::Notepad)
    ));
}

#[test]
fn startup_group_obeys_icon_rows_before_z_order() {
    let mut pm = Manager::default();
    assert!(pm.startup_items().is_empty());
    let group = &mut pm.groups[0];
    group.name = " sTa Rt UP ".into();
    let positioned = |kind, x, y, minimized| {
        let mut t = Shortcut::new(Target::Native(kind));
        t.x = x;
        t.y = y;
        t.minimized = minimized;
        t
    };
    group.items = vec![
        positioned(Kind::Clock, 164, 0, false),
        positioned(Kind::Notepad, 10, 37, false),
        positioned(Kind::Write, 67, 36, true),
        positioned(Kind::Calendar, 67, 35, false), // same column on this row
        positioned(Kind::Calc, 10, 3, true),
        positioned(Kind::Paint, 67, 36, false), // exactly stacked
    ];
    assert_eq!(
        pm.startup_items(),
        vec![
            (Kind::Calc, true),
            (Kind::Write, true),
            (Kind::Clock, false),
            (Kind::Notepad, false)
        ]
    );
    pm.groups[0].name = "Background".into();
    assert!(pm.startup_items().is_empty());
}

#[test]
fn drag_copy_to_exposed_startup_caption() {
    let mut pm = Manager::default();
    let ctrl = Mods {
        ctrl: true,
        ..Default::default()
    };
    event(&mut pm, Event::Down(100, 101, Mouse::Left, ctrl, 1));
    event(&mut pm, Event::Move(160, 11, ctrl));
    event(&mut pm, Event::Up(160, 11, Mouse::Left, ctrl));
    assert_eq!(pm.active(), 0);
    assert_eq!(pm.groups[3].items.len(), 8);
    assert_eq!(pm.startup_items(), vec![(Kind::Files, false)]);
    assert_eq!(pm.groups[0].items[0].x, 21);
}

#[test]
fn arrange_accessories_preserves_selection_and_uses_five_columns() {
    let mut pm = Manager::default();
    command(&mut pm, "group3");
    command(&mut pm, "arrange");
    // The earlier Accessories reference has the same five-column positions
    // as Window > Arrange Icons in the stock six-column group.
    assert_eq!(client_hash(&pm), 0xc88059a913f76fb3);
    assert!(matches!(
        key(&mut pm, Key::Enter),
        Action::Launch(Kind::Write)
    ));
}

#[test]
fn run_dispatches_one_document_after_correcting_a_quote() {
    let mut pm = Manager::default();
    command(&mut pm, "run");
    event(
        &mut pm,
        Event::Text(r#"NOTEPAD.EXE "/tmp/report 1.txt"#.into()),
    );
    assert!(matches!(key(&mut pm, Key::Enter), Action::Message(..)));
    assert!(pm.dialog.is_some());
    event(&mut pm, Event::Text("\"".into()));
    event(
        &mut pm,
        Event::Key(
            Key::Char('m'),
            Mods {
                alt: true,
                ..Default::default()
            },
        ),
    );
    assert!(
        matches!(key(&mut pm,Key::Enter),Action::LaunchFileMinimized(Kind::Notepad,file) if file==std::path::Path::new("/tmp/report 1.txt"))
    );
    assert!(pm.dialog.is_none());
}

#[test]
fn external_targets_stay_editable_and_never_reach_the_host() {
    let mut pm = Manager::default();
    command(&mut pm, "group2");
    for name in ["SOL.EXE", "WINMINE.EXE"] {
        for shift in [false, true] {
            assert!(matches!(pm.open(shift), Action::Message(title,detail)
                if title == "Cannot Run Program" && detail.contains(name)));
        }
        command(&mut pm, "props");
        key(&mut pm, Key::Enter);
        assert_eq!(pm.groups[1].items[0].target.command(), name);
        key(&mut pm, Key::Right);
    }
    pm.groups[0].items = pm.groups[1].items.clone();
    assert!(pm.startup_items().is_empty());
}

#[test]
fn live_desktop_starts_with_one_open_group_and_all_original_groups_reachable() {
    let mut pm = Manager::live();
    assert_eq!(pm.groups.len(), 5);
    assert_eq!(pm.groups[pm.active()].name, "Privacy");
    assert!(pm.groups[..4].iter().all(|group| group.minimized));
    assert!(!pm.groups[pm.active()].minimized);
    assert_eq!(pm.placement().map(|(_, maximized)| maximized), Some(true));
    let icon = pm.icon_rect(Kind::TorManager, 640, 442).unwrap();
    assert!(icon.contains(152, 145 - 38), "{icon:?}");
    // Opening the original Main group still exposes the original applications.
    let main = pm
        .groups
        .iter()
        .position(|group| group.name == "Main")
        .unwrap();
    pm.restore(main);
    assert!(pm.icon_rect(Kind::Files, 640, 442).is_some());
}
