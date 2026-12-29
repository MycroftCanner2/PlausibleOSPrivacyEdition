use super::*;

const W: i32 = 606;
const H: i32 = 340;

fn event(p: &mut Paint, e: Event) -> Action {
    p.event(e, W, H)
}
fn down(p: &mut Paint, pt: Pt) {
    event(p, Event::Down(pt.0, pt.1, Mouse::Left, Mods::default(), 1));
}
fn up(p: &mut Paint, pt: Pt) {
    event(p, Event::Up(pt.0, pt.1, Mouse::Left, Mods::default()));
}
fn drag(p: &mut Paint, a: Pt, b: Pt) {
    let l = calc_wnds(p, W, H);
    down(p, l.to_screen(a));
    let (x, y) = l.to_screen(b);
    event(p, Event::Move(x, y, Mods::default()));
    up(p, (x, y));
}
fn cmd(p: &mut Paint, cmd: &'static str) {
    event(p, Event::Command(cmd));
}

#[test]
fn calcwnds_vga_tool_palette_and_linesize_hit_testing() {
    let p = Paint::default();
    assert_eq!(p.title(), "Paintbrush - (Untitled)");
    let l = calc_wnds(&p, W, H).shifted(26, 64);
    assert_eq!(l.tools, Rect::new(28, 66, 57, 254));
    assert_eq!(l.sizes, Rect::new(28, 323, 57, 78));
    assert_eq!(l.colors, Rect::new(88, 366, 531, 32));
    assert_eq!(l.paper, Rect::new(89, 67, 514, 280));
    for (i, t) in TOOLS.iter().enumerate() {
        let (x, y) = (42 + 28 * (i as i32 % 2), 80 + 28 * (i as i32 / 2));
        assert_eq!(l.tool(x, y), *t);
    }
    for (i, y) in [331, 336, 342, 348, 355, 366, 375, 390].iter().enumerate() {
        assert_eq!(l.size(*y), i);
    }
    for n in 0..28 {
        assert_eq!(
            l.swatch(168 + 33 * (n / 2), 375 + (n % 2) * 16),
            Some(n as usize)
        );
    }
}

#[test]
fn palette_buttons_and_color_eraser_respect_each_other() {
    let mut p = Paint::default();
    let l = calc_wnds(&p, W, H);
    let fg = (l.colors.x + 4 * 33 + 3, l.colors.y + 6);
    let bg = (l.colors.x + 6 * 33 + 3, l.colors.y + 6);
    down(&mut p, fg);
    up(&mut p, fg);
    event(
        &mut p,
        Event::Down(bg.0, bg.1, Mouse::Right, Mods::default(), 1),
    );
    assert_eq!((p.fg, p.bg), (0xff0000, 0x00ff00));
    drag(&mut p, (12, 12), (35, 12));
    assert_eq!(raster::color_at(&p.doc.page, (17, 12)), 0xff0000);
    assert_eq!(raster::color_at(&p.doc.page, (17, 13)), 0xff0000);
    assert_eq!(raster::color_at(&p.doc.page, (17, 14)), WHITE);
    p.tool = Tool::ColorEraser;
    drag(&mut p, (17, 12), (17, 12));
    assert_eq!(raster::color_at(&p.doc.page, (17, 12)), 0x00ff00);
    assert_eq!(raster::color_at(&p.doc.page, (17, 14)), WHITE);
    assert_eq!(raster::color_at(&p.doc.page, (33, 12)), 0xff0000);
    p.tool = Tool::Eraser;
    drag(&mut p, (17, 12), (17, 12));
    assert_eq!(raster::color_at(&p.doc.page, (17, 14)), 0x00ff00);
}

#[test]
fn undo_redo_and_esc_are_per_gesture() {
    let mut p = Paint::default();
    drag(&mut p, (13, 20), (48, 30));
    let first = p.doc.page.pixels.clone();
    assert!(p.dirty());
    cmd(&mut p, "undo");
    assert!(!p.dirty());
    cmd(&mut p, "redo");
    assert_eq!(p.doc.page.pixels, first);
    p.tool = Tool::Line;
    down(&mut p, (90, 45));
    event(&mut p, Event::Move(210, 60, Mods::default()));
    assert!(p.doc.page.pixels != first);
    event(&mut p, Event::Key(Key::Escape, Mods::default()));
    up(&mut p, (210, 60));
    assert_eq!(p.doc.page.pixels, first);
    cmd(&mut p, "undo");
    drag(&mut p, (14, 21), (49, 31));
    assert!(!p.doc.can_redo());
}

#[test]
fn ptools_axes_and_linedp_octants() {
    let mut axis = None;
    assert_eq!(
        raster::constrain_brush((5, 8), (10, 9), true, &mut axis),
        (10, 8)
    );
    assert_eq!(
        raster::constrain_brush((10, 8), (8, 55), true, &mut axis),
        (8, 8)
    );
    assert_eq!(
        raster::constrain_brush((8, 8), (7, 6), false, &mut axis),
        (7, 6)
    );
    assert!(axis.is_none());
    assert_eq!(raster::constrain((4, 4), (10, 6), true, true), (10, 4));
    assert_eq!(raster::constrain((4, 4), (10, 7), true, true), (10, 10));
    assert_eq!(raster::constrain((4, 4), (0, 14), true, true), (4, 14));
    assert_eq!(raster::constrain((4, 4), (1, 12), true, false), (-4, 12));
}

#[test]
fn roller_stays_inside_a_closed_frame_and_terminates_on_same_color() {
    let mut p = Paint {
        tool: Tool::Rectangle,
        ..Paint::default()
    };
    drag(&mut p, (20, 20), (80, 80));
    p.tool = Tool::Roller;
    p.fg = 0x001234;
    drag(&mut p, (45, 45), (45, 45));
    drag(&mut p, (45, 45), (45, 45));
    assert_eq!(raster::color_at(&p.doc.page, (70, 35)), p.fg);
    assert_eq!(raster::color_at(&p.doc.page, (21, 30)), BLACK);
    assert_eq!(raster::color_at(&p.doc.page, (80, 35)), WHITE);
    cmd(&mut p, "undo");
    assert_eq!(raster::color_at(&p.doc.page, (70, 35)), WHITE);
    assert_eq!(raster::color_at(&p.doc.page, (21, 30)), BLACK);
}

#[test]
fn all_frame_and_solid_shape_pairs_use_original_pen_roles() {
    for (tool, filled) in [
        (Tool::Rectangle, false),
        (Tool::FilledRectangle, true),
        (Tool::Rounded, false),
        (Tool::FilledRounded, true),
        (Tool::Ellipse, false),
        (Tool::FilledEllipse, true),
    ] {
        let mut p = Paint {
            tool,
            fg: 0x1287fb,
            bg: 0xfd99af,
            ..Paint::default()
        };
        drag(&mut p, (120, 60), (10, 10));
        assert_eq!(
            raster::color_at(&p.doc.page, (65, 10)),
            if filled { p.bg } else { p.fg }
        );
        assert_eq!(
            raster::color_at(&p.doc.page, (65, 35)),
            if filled { p.fg } else { WHITE }
        );
        cmd(&mut p, "undo");
        assert!(!p.dirty());
    }
}

#[test]
fn curve_adds_two_controls_and_polygon_closes_in_two_pixel_slop() {
    let mut p = Paint {
        tool: Tool::Curve,
        ..Paint::default()
    };
    drag(&mut p, (4, 20), (110, 20));
    drag(&mut p, (40, 40), (40, 60));
    assert!(matches!(p.gesture, Gesture::Curve { .. }));
    drag(&mut p, (70, 60), (70, 90));
    assert!(matches!(p.gesture, Gesture::Idle));
    assert_ne!(raster::color_at(&p.doc.page, (4, 20)), WHITE);
    assert!(p.doc.page.pixels[(45 * 640)..].contains(&BLACK));
    cmd(&mut p, "undo");
    p.tool = Tool::FilledPolygon;
    drag(&mut p, (15, 15), (65, 15));
    drag(&mut p, (45, 60), (45, 60));
    drag(&mut p, (16, 14), (16, 14));
    assert!(matches!(p.gesture, Gesture::Idle));
    assert_eq!(raster::color_at(&p.doc.page, (40, 25)), BLACK);
    cmd(&mut p, "undo");
    assert!(!p.dirty());
}

#[test]
fn free_form_pick_keeps_pixels_outside_mask() {
    let mut p = Paint {
        tool: Tool::Lasso,
        ..Paint::default()
    };
    p.doc.page.clear(BLACK);
    let l = calc_wnds(&p, W, H);
    down(&mut p, l.to_screen((10, 10)));
    for pt in [(80, 10), (80, 80)] {
        let (x, y) = l.to_screen(pt);
        event(&mut p, Event::Move(x, y, Mods::default()));
    }
    up(&mut p, l.to_screen((10, 10)));
    cmd(&mut p, "invert");
    assert_eq!(raster::color_at(&p.doc.page, (65, 35)), WHITE);
    assert_eq!(raster::color_at(&p.doc.page, (35, 65)), BLACK);
    cmd(&mut p, "flip_h");
    assert!(p.selection.as_ref().unwrap().contains((25, 35)));
}

#[test]
fn overlapping_move_clipboard_crop_and_undo() {
    let mut p = Paint::default();
    drag(&mut p, (10, 12), (29, 12));
    p.tool = Tool::Pick;
    drag(&mut p, (10, 10), (29, 19));
    let Action::CopyBitmap(clipboard) = event(&mut p, Event::Command("copy")) else {
        panic!("Host did not receive image");
    };
    drag(&mut p, (12, 12), (15, 12));
    assert_eq!(raster::color_at(&p.doc.page, (10, 12)), WHITE);
    assert_eq!(raster::color_at(&p.doc.page, (32, 12)), BLACK);
    assert!(matches!(
        event(&mut p, Event::Command("paste")),
        Action::PasteBitmap
    ));
    event(&mut p, Event::PasteBitmap(clipboard));
    assert_eq!(raster::color_at(&p.doc.page, (0, 2)), BLACK);
    cmd(&mut p, "crop");
    assert_eq!((p.doc.page.w, p.doc.page.h), (20, 10));
    cmd(&mut p, "undo");
    assert_eq!((p.doc.page.w, p.doc.page.h), (640, 442));
    assert_eq!(raster::color_at(&p.doc.page, (32, 12)), BLACK);
}

#[test]
fn text_editing_backspace_styles_and_real_undo() {
    let mut p = Paint {
        tool: Tool::Text,
        ..Paint::default()
    };
    // System is intrinsically bold. Use regular Arial to exercise the
    // separate VGA normal and bold strikes through the common chooser.
    open_dialog(&mut p, "fonts");
    event(&mut p, Event::Text("Arial".into()));
    event(&mut p, Event::Key(Key::Tab, Mods::default()));
    event(&mut p, Event::Text("Regular".into()));
    event(&mut p, Event::Key(Key::Tab, Mods::default()));
    event(&mut p, Event::Text("8".into()));
    event(&mut p, Event::Key(Key::Enter, Mods::default()));
    assert!(!p.inactive_title());
    drag(&mut p, (12, 12), (12, 12));
    event(&mut p, Event::Text("Hi".into()));
    let first = p.doc.page.pixels.clone();
    assert!(first.contains(&BLACK));
    event(&mut p, Event::Key(Key::Enter, Mods::default()));
    event(&mut p, Event::Text("A".into()));
    assert!(first != p.doc.page.pixels);
    event(&mut p, Event::Key(Key::Backspace, Mods::default()));
    assert_eq!(p.doc.page.pixels, first);
    cmd(&mut p, "bold");
    assert_ne!(
        first.iter().filter(|v| **v == BLACK).count(),
        p.doc.page.pixels.iter().filter(|v| **v == BLACK).count()
    );
    event(&mut p, Event::Blur);
    cmd(&mut p, "undo");
    assert!(!p.dirty());
}

#[test]
fn scroll_thumb_zoom_focus_and_file_actions() {
    let mut p = Paint::default();
    let l = calc_wnds(&p, W, H);
    let bar = l.bars[0].unwrap();
    let x = bar.rect.x + 22;
    let y = bar.rect.y + 8;
    down(&mut p, (x, y));
    event(&mut p, Event::Move(x + 480, y, Mods::default()));
    up(&mut p, (x + 480, y));
    assert_eq!(p.scroll.0, bar.max as i32);
    let ctrl = Mods {
        ctrl: true,
        ..Mods::default()
    };
    let cmd = Mods {
        cmd: true,
        ..Mods::default()
    };
    event(&mut p, Event::Key(Key::Char('n'), ctrl));
    assert_eq!(p.mode, Zoom::Aim);
    event(&mut p, Event::Key(Key::Char('o'), ctrl));
    assert_eq!(p.zoom, 1);
    assert!(matches!(
        event(&mut p, Event::Key(Key::Char('o'), cmd)),
        Action::Open
    ));
    assert!(matches!(
        event(&mut p, Event::Key(Key::Char('s'), cmd)),
        Action::Save
    ));
}

fn temp(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "paint-{}-{}-{name}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ))
}

#[test]
fn native_bmp_png_roundtrip_savepoint_and_failed_load_are_atomic() {
    for ext in ["BMP", "png"] {
        let path = temp(&format!("image.{ext}"));
        let mut p = Paint {
            fg: 0xfe6c3e,
            ..Paint::default()
        };
        drag(&mut p, (17, 10), (58, 39));
        p.save(&path).unwrap();
        assert_eq!(p.path(), Some(path.as_path()));
        assert!(!p.dirty());
        let mut q = Paint::default();
        q.load(&path).unwrap();
        assert_eq!(p.doc.page.pixels, q.doc.page.pixels);
        drag(&mut p, (70, 45), (100, 85));
        assert!(p.dirty());
        cmd(&mut p, "undo");
        assert!(!p.dirty());
        cmd(&mut p, "redo");
        assert!(p.dirty());
        assert!(p.load(&temp("missing.bmp")).is_err());
        assert!(p.save(&temp("unsupported.jpg")).is_err());
        assert!(p.dirty());
        assert_eq!(p.path(), Some(path.as_path()));
        std::fs::remove_file(path).unwrap();
    }
}

#[test]
fn jpeg_and_translucent_png_require_new_save_destinations() {
    let jpeg = temp("export.jpg");
    let png = temp("layer.png");
    image::RgbImage::from_pixel(3, 3, image::Rgb([10, 20, 30]))
        .save(&jpeg)
        .unwrap();
    image::RgbaImage::from_pixel(3, 3, image::Rgba([0, 0, 0, 128]))
        .save(&png)
        .unwrap();
    for path in [jpeg, png] {
        let mut p = Paint::default();
        p.load(&path).unwrap();
        assert!(p.path().is_none());
        assert!(p.filename().ends_with(" - Copy.png"));
        if path.to_string_lossy().ends_with("layer.png") {
            assert_eq!(p.doc.page.pixels[0], 0x7f7f7f);
        }
        std::fs::remove_file(path).unwrap();
    }
}

#[test]
fn original_savecolr_layout_and_transactional_load() {
    let mut p = Paint::default();
    let pal = temp("palette.pal");
    p.palette[1] = 0x12abef;
    p.export("paint_palette", &pal).unwrap();
    let mut data = std::fs::read(&pal).unwrap();
    assert_eq!(data.len(), 162);
    assert_eq!(data[..3], [b'C', 28, 0]);
    assert!(data[3..50].iter().all(|&v| v == 0));
    assert_eq!(data[54..58], [0x12, 0xab, 0xef, 0]);
    let mut other = Paint::default();
    other.import("paint_palette", &pal).unwrap();
    assert_eq!(other.fg, 0x12abef);
    assert_eq!(other.palette, p.palette);
    data.truncate(84);
    std::fs::write(&pal, data).unwrap();
    assert!(other.import("paint_palette", &pal).is_err());
    assert_eq!(other.palette, p.palette);
    std::fs::remove_file(pal).unwrap();
}

#[test]
fn copy_to_and_paste_from_do_not_adopt_the_other_document() {
    let clip = temp("selection.bmp");
    let mut p = Paint::default();
    drag(&mut p, (11, 12), (22, 12));
    p.tool = Tool::Pick;
    drag(&mut p, (11, 11), (22, 22));
    p.export("paint_selection", &clip).unwrap();
    assert!(p.dirty());
    assert!(p.path().is_none());
    let mut q = Paint::default();
    q.import("paint_selection", &clip).unwrap();
    assert!(q.dirty());
    assert!(q.path().is_none());
    assert_eq!(q.selection.as_ref().unwrap().area, Rect::new(0, 0, 12, 12));
    assert_eq!(raster::color_at(&q.doc.page, (11, 1)), BLACK);
    std::fs::remove_file(clip).unwrap();
}

/// Compute a stable FNV fingerprint from the RGB bytes. PAINT_STOCK_DIR
/// additionally compares each pixel with captures from the original VGA build.
fn verify_pixels(c: &Canvas, r: Rect, name: &str, expected: u64) {
    let mut hash = 0xcbf29ce484222325u64;
    let crop = image::RgbImage::from_fn(r.w as u32, r.h as u32, |x, y| {
        let color = raster::color_at(c, (r.x + x as i32, r.y + y as i32));
        let rgb = [(color >> 16) as u8, (color >> 8) as u8, color as u8];
        for channel in rgb {
            hash = (hash ^ u64::from(channel)).wrapping_mul(0x100000001b3);
        }
        image::Rgb(rgb)
    });
    if let Some(dir) = std::env::var_os("PAINT_DUMP_DIR") {
        crop.save(Path::new(&dir).join(name)).unwrap();
    }
    if let Some(dir) = std::env::var_os("PAINT_STOCK_DIR") {
        let source = image::open(Path::new(&dir).join(name)).unwrap().into_rgb8();
        let mismatches = crop
            .enumerate_pixels()
            .filter(|(x, y, p)| source.get_pixel(*x + r.x as u32, *y + r.y as u32) != *p)
            .count();

        assert_eq!(mismatches, 0, "VGA source pixels changed in {name}");
    }
    assert_eq!(hash, expected, "VGA source fingerprint changed in {name}");
}

#[test]
fn vga_direct_and_program_manager_launch_clients() {
    // The second launch size triggers GDI's single-pel fast path.
    for (r, name, hash) in [
        (Rect::new(26, 64, W, H), "paint.png", 0xeb49124f88902b61),
        (
            Rect::new(4, 42, 628, 362),
            "stockpaint_clean.png",
            0x565b058a98af5074,
        ),
    ] {
        let mut p = Paint::default();
        p.event(Event::Move(320 - r.x, 240 - r.y, Mods::default()), r.w, r.h);
        let mut c = Canvas::new(640, 480);
        p.draw(&mut c, r, true, 0);
        verify_pixels(&c, r, name, hash);
    }
}

#[test]
fn vga_brush_attributes_and_color_controls() {
    for (command, r, name, hash) in [
        (
            "attributes",
            Rect::new(157, 129, 325, 221),
            "pbimagesecond_clean.png",
            0x3825c2f147ea2971,
        ),
        (
            "colors",
            Rect::new(136, 159, 367, 161),
            "pbcolorstab_clean.png",
            0xd8d551d0330a376e,
        ),
        (
            "brush",
            Rect::new(168, 166, 304, 148),
            "pbbrushtab_clean.png",
            0x8ff2b7971402fcad,
        ),
    ] {
        let mut p = Paint::default();
        cmd(&mut p, command);
        let mut c = Canvas::new(640, 480);
        p.overlay(&mut c, Rect::new(26, 64, W, H), 600);
        verify_pixels(&c, r, name, hash);
    }
}

fn open_dialog(p: &mut Paint, command: &'static str) {
    cmd(p, command);
    let mut c = Canvas::new(640, 480);
    p.overlay(&mut c, Rect::new(26, 64, W, H), 600);
    assert!(p.inactive_title());
}

fn click_screen(p: &mut Paint, x: i32, y: i32) {
    let client = (x - 26, y - 64);
    down(p, client);
    up(p, client);
}

#[test]
fn brush_dialog_stages_tip_until_ok_and_tracks_caption_drag() {
    let mut p = Paint::default();
    open_dialog(&mut p, "brush");
    click_screen(&mut p, 258, 227);
    assert_eq!(p.tip, Tip::Square);
    click_screen(&mut p, 346, 280);
    assert!(!p.inactive_title());
    assert_eq!(p.tip, Tip::Square);
    open_dialog(&mut p, "brush");
    down(&mut p, (300 - 26, 175 - 64));
    event(&mut p, Event::Move(320 - 26, 200 - 64, Mods::default()));
    up(&mut p, (320 - 26, 200 - 64));
    click_screen(&mut p, 258 + 20, 227 + 25);
    click_screen(&mut p, 235 + 20, 282 + 25);
    assert!(!p.inactive_title());
    assert_eq!(p.tip, Tip::Round);
}

#[test]
fn colordlg_scroll_edit_reset_and_cancel() {
    let mut p = Paint::default();
    open_dialog(&mut p, "colors");
    click_screen(&mut p, 402, 202);
    click_screen(&mut p, 272, 203);
    click_screen(&mut p, 430, 232);
    event(&mut p, Event::Text("123".into()));
    click_screen(&mut p, 430, 261);
    event(&mut p, Event::Text("512".into()));
    click_screen(&mut p, 223, 295);
    assert_eq!(p.fg, 0x0b7bff);
    assert_eq!(p.palette[1], 0x0b7bff);
    assert!(!p.dirty());
    open_dialog(&mut p, "colors");
    click_screen(&mut p, 412, 294);
    event(&mut p, Event::Key(Key::Escape, Mods::default()));
    assert_eq!(p.palette[1], 0x0b7bff);
    open_dialog(&mut p, "colors");
    click_screen(&mut p, 412, 294);
    event(&mut p, Event::Key(Key::Enter, Mods::default()));
    assert_eq!(p.palette[1], BLACK);
}

#[test]
fn cleardlg_fixed_point_units_mono_and_undo() {
    let mut p = Paint::default();
    open_dialog(&mut p, "attributes");
    event(&mut p, Event::Key(Key::Enter, Mods::default()));
    assert_eq!((p.doc.page.w, p.doc.page.h), (640, 442));
    assert!(!p.dirty());
    open_dialog(&mut p, "attributes");
    event(&mut p, Event::Text("1.5".into()));
    event(&mut p, Event::Key(Key::Tab, Mods::default()));
    event(&mut p, Event::Text("2".into()));
    click_screen(&mut p, 320, 217);
    click_screen(&mut p, 320, 241);
    click_screen(&mut p, 199, 295);
    click_screen(&mut p, 427, 167);
    assert_eq!((p.doc.page.w, p.doc.page.h), (144, 192));
    assert!(p.doc.mono);
    assert_eq!(p.palette, mono_palette());
    assert!(p.dirty());
    p.fg = 0x7f7f7f;
    p.size = 5;
    drag(&mut p, (5, 5), (25, 25));
    assert!(p.doc.page.pixels.iter().all(|&c| c == WHITE || c == BLACK));
    cmd(&mut p, "undo");
    cmd(&mut p, "undo");
    assert_eq!(p.palette, COLORS);
    assert!(!p.doc.mono);
    assert!(!p.dirty());
    cmd(&mut p, "redo");
    assert_eq!(p.palette, mono_palette());
    assert!(p.doc.mono);
    assert_eq!((p.doc.page.w, p.doc.page.h), (144, 192));
}

#[test]
fn vga_page_and_position() {
    let mut p = Paint::default();
    let mut c = Canvas::new(640, 480);
    let r = Rect::new(26, 64, W, H);
    cmd(&mut p, "position");
    event(&mut p, Event::Move(294, 176, Mods::default()));
    p.overlay(&mut c, r, 600);
    verify_pixels(
        &c,
        Rect::new(516, 25, 72, 37),
        "pbcursor_clean.png",
        0xa03b30364bd42512,
    );
    cmd(&mut p, "page_setup");
    p.overlay(&mut c, r, 0);
    verify_pixels(
        &c,
        Rect::new(153, 130, 334, 219),
        "pbpage_clean.png",
        0xf50c5f84bc1b4896,
    );
}

#[test]
fn vga_zoom_modes() {
    let mut p = Paint::default();
    let mut c = Canvas::new(640, 480);
    let r = Rect::new(26, 64, W, H);
    for (i, (name, x, y, hash)) in [
        ("pbzoomin_clean.png", 322, 242, 0xaf8e344e9143b739),
        ("pbzoomdone_clean.png", 322, 242, 0x4c31da204a4cf5ae),
        ("pbzoomout_clean.png", 320, 240, 0x7b6e24abd5a22196),
    ]
    .into_iter()
    .enumerate()
    {
        let local = (x - r.x, y - r.y);
        match i {
            0 => cmd(&mut p, "in"),
            1 => click_screen(&mut p, x, y),
            _ => {
                cmd(&mut p, "out");
                cmd(&mut p, "out");
            }
        }
        event(&mut p, Event::Move(local.0, local.1, Mods::default()));
        p.draw(&mut c, r, true, 0);
        crate::pointer::draw_cursor(&mut c, x, y, p.cursor(local.0, local.1));
        verify_pixels(&c, r, name, hash);
    }
}

#[test]
fn win16_pictures_are_optional_and_our_native_lasso_survives_host_copy() {
    clear_clipboard();
    let mut p = Paint::default();
    p.doc.page.fill(Rect::new(0, 0, 6, 6), 0x2244ff);
    p.selection = Selection::lasso(&[(0, 0), (4, 0), (0, 3)]);
    let Action::CopyBitmap(clip) = event(&mut p, Event::Command("copy")) else {
        panic!("missing host bitmap")
    };
    assert_eq!((clip.w, clip.h), (5, 4));
    assert_eq!(raster::color_at(&clip, (4, 3)), WHITE);
    let wmf = clipboard_picture().unwrap();
    let word = |pos: usize| u16::from_le_bytes(wmf[2 * pos..2 * pos + 2].try_into().unwrap());
    assert_eq!([word(0), word(1), word(2)], [1, 9, 0x0300]);
    assert_eq!(word(3) as usize * 2, wmf.len());
    assert_eq!([word(11), word(16), word(21)], [0x020b, 0x020c, 0x0b41]);
    assert_eq!([word(17), word(18)], [4, 5]);
    assert_eq!(word(32), 40);
    assert_eq!(&wmf[104..107], &[0xff, 0x44, 0x22]);
    let mut q = Paint::default();
    q.doc.page.clear(0x009922);
    event(&mut q, Event::PasteBitmap(clip));
    assert_eq!(raster::color_at(&q.doc.page, (4, 3)), 0x009922);
    assert_eq!(raster::color_at(&q.doc.page, (0, 0)), 0x2244ff);
    cmd(&mut q, "omit_picture");
    assert!(matches!(
        event(&mut q, Event::Command("cut")),
        Action::CopyBitmap(_)
    ));
    assert!(clipboard_picture().is_none());
    assert!(clipboard_bitmap().is_some());
    event(&mut q, Event::PasteBitmap(blank(6, 7, 0x123456)));
    assert_eq!(q.selection.as_ref().unwrap().area, Rect::new(0, 0, 6, 7));
    assert_eq!(clipboard_bitmap().unwrap().pixels[0], 0x123456);
    clear_clipboard();
    assert!(clipboard_bitmap().is_none());
}

#[test]
fn shr_gro_and_tilt_track_the_target_with_optional_clear() {
    let mut p = Paint {
        tool: Tool::Pick,
        ..Paint::default()
    };
    p.doc.page.fill(Rect::new(3, 4, 6, 4), BLACK);
    drag(&mut p, (3, 4), (8, 7));
    assert_eq!(
        Pick::Scale.edge(
            (20, 40),
            (32, 100),
            p.selection.as_ref().unwrap().area,
            true
        ),
        (32, 48)
    );
    cmd(&mut p, "scale");
    drag(&mut p, (20, 30), (32, 38));
    for pt in [(3, 4), (20, 30), (31, 37)] {
        assert_eq!(raster::color_at(&p.doc.page, pt), BLACK);
    }
    assert_eq!(raster::color_at(&p.doc.page, (32, 38)), WHITE);
    cmd(&mut p, "tilt");
    cmd(&mut p, "clear_pick");
    drag(&mut p, (50, 40), (54, 80));
    assert_eq!(raster::color_at(&p.doc.page, (3, 4)), WHITE);
    assert_eq!(raster::color_at(&p.doc.page, (50, 40)), BLACK);
    assert_eq!(raster::color_at(&p.doc.page, (54, 43)), BLACK);
    assert_eq!(raster::color_at(&p.doc.page, (50, 43)), WHITE);
    cmd(&mut p, "undo");
    assert_eq!(raster::color_at(&p.doc.page, (3, 4)), BLACK);
    assert_eq!(raster::color_at(&p.doc.page, (50, 40)), WHITE);
}

#[test]
fn zoom_editor_scroll_uses_image_origin_and_paints_single_pels() {
    let mut p = Paint {
        scroll: (80, 80),
        size: 7,
        ..Paint::default()
    };
    let normal = calc_wnds(&p, W, H);
    cmd(&mut p, "in");
    let target = normal.to_screen((100, 120));
    down(&mut p, target);
    up(&mut p, target);
    assert!(p.mode.grid());
    let grid = calc_wnds(&p, W, H);
    assert_eq!(grid.offset, (800, 960));
    let pt = grid.to_screen((123, 141));
    down(&mut p, pt);
    up(&mut p, pt);
    assert_eq!(raster::color_at(&p.doc.page, (123, 141)), BLACK);
    assert_eq!(p.doc.page.pixels.iter().filter(|&&c| c == BLACK).count(), 1);
    cmd(&mut p, "out");
    assert_eq!(p.scroll, (80, 80));
    cmd(&mut p, "out");
    assert!(p.mode.overview());
    let l = calc_wnds(&p, W, H);
    down(&mut p, (l.paper.x + 5, l.paper.y + 5));
    up(&mut p, (l.paper.right() - 1, l.paper.bottom() - 1));
    let selected = p.selection.as_ref().unwrap().area;
    assert!(selected.w > 610 && selected.h > 420);
    event(&mut p, Event::Key(Key::Escape, Mods::default()));
    assert_eq!(p.mode, Zoom::Normal);
    assert_eq!(p.scroll, (80, 80));
}

#[test]
fn page_setup_validates_margins_before_applying_header() {
    let mut p = Paint::default();
    open_dialog(&mut p, "page_setup");
    event(&mut p, Event::Text("11.00".into()));
    event(&mut p, Event::Key(Key::Enter, Mods::default()));
    assert!(p.inactive_title());
    assert_eq!(p.page_setup[0], "0.50");
    event(
        &mut p,
        Event::Down(211 - 26, 273 - 64, Mouse::Left, Mods::default(), 2),
    );
    event(&mut p, Event::Text("0.30".into()));
    click_screen(&mut p, 246, 180);
    event(&mut p, Event::Text("Sample".into()));
    event(&mut p, Event::Key(Key::Enter, Mods::default()));
    assert_eq!(p.page_setup[0], "0.30");
    assert_eq!(p.page_setup[4], "Sample");
    assert!(!p.inactive_title());
}

#[test]
fn vga_font_picker() {
    let mut p = Paint::default();
    cmd(&mut p, "fonts");
    let mut c = Canvas::new(640, 480);
    p.overlay(&mut c, Rect::new(26, 64, W, H), 600);
    verify_pixels(
        &c,
        Rect::new(48, 128, 472, 240),
        "pbfnttab_clean.png",
        0x3459fde81e94dbbc,
    );
}

/// PAINT_CODEC_DIR optionally writes source-build interoperability samples.
fn sample_path(name: &str) -> PathBuf {
    std::env::var_os("PAINT_CODEC_DIR")
        .map(|dir| Path::new(&dir).join(name))
        .unwrap_or_else(|| temp(name))
}
fn remove_sample(path: PathBuf) {
    if std::env::var_os("PAINT_CODEC_DIR").is_none() {
        std::fs::remove_file(path).unwrap();
    }
}

#[test]
fn msp_black_white_roundtrip_and_protect_color_originals() {
    let path = sample_path("RUST.MSP");
    let mut p = Paint::default();
    let mut picture = blank(96, 64, WHITE);
    picture.frame(Rect::new(0, 0, 96, 64), BLACK);
    picture.text(12, 8, "Paintbrush", Font::System, BLACK);
    picture.fill(Rect::new(13, 32, 14, 17), BLACK);
    picture.ellipse(Rect::new(38, 32, 18, 17), Some((BLACK, 1)), Some(BLACK));
    picture.line(66, 50, 83, 30, BLACK);
    p.doc.page = picture;
    p.save(&path).unwrap();
    let mut q = Paint::default();
    q.load(&path).unwrap();
    assert_eq!(q.doc.page.pixels, p.doc.page.pixels);
    assert!(q.doc.mono);
    assert_eq!(q.palette, mono_palette());
    assert!(!q.dirty());
    verify_legacy_client(&mut q, "pbrustread_clean.png", 0xd715c320b6421831);
    let before = std::fs::read(&path).unwrap();
    p.doc.page.pixel(2, 2, 0xcc0077);
    assert!(p.save(&path).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), before);
    remove_sample(path);
}

#[test]
fn pcx_indexed_roundtrip_palettes_runs_and_odd_widths() {
    for (name, colors, planes, bits, capture, hash, round) in [
        (
            "MONO.PCX",
            2,
            1,
            1,
            "pbmonopcx_clean.png",
            0xea0d54608a9ccaed,
            "mono.pcx",
        ),
        (
            "RUST.PCX",
            16,
            4,
            1,
            "pbrustpcx_clean.png",
            0x6940bd96f1cb2a0f,
            "bars.pcx",
        ),
        (
            "PAL256.PCX",
            256,
            1,
            8,
            "pbpalpcx_clean.png",
            0x5ab2e90ee1cb9315,
            "gray.pcx",
        ),
    ] {
        let mut p = Paint::default();
        p.doc.page = Canvas::new(131, 80);
        for y in 0..80 {
            for x in 0..131 {
                let i = if y < 48 {
                    x * colors / 131
                } else if y < 64 {
                    0
                } else {
                    (x + (y - 64) * 131) % colors
                };
                let color = if colors <= 16 {
                    COLORS[i as usize]
                } else {
                    0x010101 * i as u32
                };
                p.doc.page.pixel(x, y, color);
            }
        }
        let path = sample_path(name);
        p.save(&path).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(&bytes[..4], &[10, 5, 1, bits]);
        assert_eq!(bytes[65], planes);
        assert_eq!(bytes[66] % 2, 0);
        if bits == 8 {
            assert_eq!(bytes[bytes.len() - 769], 12);
        }
        let mut q = Paint::default();
        q.load(&path).unwrap();
        assert!(!q.dirty());
        assert_eq!(q.path(), Some(path.as_path()));
        assert_eq!(q.doc.mono, colors == 2);
        assert_eq!(q.doc.page.pixels, p.doc.page.pixels);
        verify_legacy_client(&mut q, capture, hash);
        let mut amended = Paint::default();
        amended.load(&win16_fixture(round)).unwrap();
        assert_eq!((amended.doc.page.w, amended.doc.page.h), (131, 80));
        verify_legacy_client(&mut amended, capture, hash);
        remove_sample(path);
    }
}

fn verify_legacy_client(p: &mut Paint, name: &str, hash: u64) {
    let mut c = Canvas::new(640, 480);
    let r = Rect::new(26, 64, W, H);
    event(p, Event::Move(320 - r.x, 240 - r.y, Mods::default()));
    p.draw(&mut c, r, true, 600);
    crate::pointer::draw_cursor(&mut c, 320, 240, p.cursor(320 - r.x, 240 - r.y));
    verify_pixels(&c, r, name, hash);
}

/// MS Paint v2 dictionary followed by an empty white row, a repeated black
/// row and a literal row with both ends white. Odd widths use ceil(w/8).
#[test]
fn msp_lins_dictionary_literals_runs_and_bad_scan_lengths() {
    let mut raw = blank(17, 3, WHITE);
    raw.pixel(16, 1, BLACK);
    let bytes = msp::encode(&raw).unwrap();
    assert_eq!(msp::decode(&bytes).unwrap().pixels, raw.pixels);
    for n in 0..bytes.len() {
        assert!(msp::decode(&bytes[..n]).is_err());
    }
    let mut data = bytes[..32].to_vec();
    data[8] ^= 1;
    data.extend_from_slice(&bytes[32..]);
    assert!(msp::decode(&data).is_err());
    data.truncate(32);
    data[..4].copy_from_slice(b"LinS");
    data[24..26].fill(0);
    data.extend_from_slice(&[0, 0, 3, 0, 4, 0, 0, 3, 0, 3, 0x80, 0, 0x80]);
    let page = msp::decode(&data).unwrap();
    assert_eq!((page.w, page.h), (17, 3));
    assert_eq!(page.pixels[..17], [WHITE; 17]);
    assert_eq!(page.pixels[17..34], [BLACK; 17]);
    assert_eq!(page.pixels[34], WHITE);
    assert_eq!(page.pixels[35..50], [BLACK; 15]);
    assert_eq!(page.pixels[50], WHITE);
    for n in 0..data.len() {
        assert!(msp::decode(&data[..n]).is_err());
    }
    for (pos, val) in [
        (7, 0xff),
        (34, 1),
        (39, 0),
        (39, 4),
        (41, 2),
        (41, 4),
        (41, 0),
    ] {
        let mut bad = data.clone();
        bad[pos] = val;
        assert!(msp::decode(&bad).is_err(), "pos {pos}, value {val}");
    }
}

#[test]
fn pcx_rejects_truncated_rows_illegal_headers_and_missing_palettes() {
    let mut image = blank(9, 1, WHITE);
    image.pixel(0, 0, BLACK);
    let bytes = pcx::encode(&image).unwrap();
    for n in 0..bytes.len() {
        assert!(pcx::decode(&bytes[..n]).is_err());
    }
    for (pos, val) in [
        (0, 0),
        (1, 1),
        (2, 0),
        (3, 3),
        (4, 10),
        (7, 1),
        (9, 255),
        (11, 255),
        (65, 0),
        (65, 5),
        (66, 1),
    ] {
        let mut bad = bytes.clone();
        bad[pos] = val;
        assert!(pcx::decode(&bad).is_err(), "pos {pos}, value {val}");
    }
    for malformed in [&[0xc0, 0][..], &[0xff, 0], &[0xc2], &[0xc2, 0, 0]] {
        let mut bad = bytes[..128].to_vec();
        bad.extend_from_slice(malformed);
        assert!(pcx::decode(&bad).is_err());
    }
    let mut palette = Canvas::new(256, 1);
    for (i, v) in palette.pixels.iter_mut().enumerate() {
        *v = i as Color;
    }
    let mut encoded = pcx::encode(&palette).unwrap();
    let marker = encoded.len() - 769;
    assert!(pcx::decode(&encoded[..marker]).is_err());
    encoded[marker] = 0;
    assert!(pcx::decode(&encoded).is_err());
    encoded[65] = 3;
    assert!(pcx::decode(&encoded).is_err());
}

#[test]
fn pcx_planar_and_packed_headers_from_earlier_versions() {
    // UnpkBuff accepts one run across multiple planes of a row. Three
    // planes get an implicit high intensity bit and a corrected black.
    let mut bytes = pcx::encode(&blank(8, 1, WHITE)).unwrap();
    bytes.truncate(128);
    bytes[1] = 3;
    bytes[65] = 3;
    bytes.extend_from_slice(&[0x80, 0xc5, 0]);
    let (page, mono) = pcx::decode(&bytes).unwrap();
    assert!(!mono);
    assert_eq!(page.pixels[0], 0x0000ff);
    assert_eq!(&page.pixels[1..], &[BLACK; 7]);
    bytes.truncate(128);
    bytes[65] = 1;
    bytes[3] = 2;
    bytes.extend_from_slice(&[0x1b, 0x1b]);
    let (page, _) = pcx::decode(&bytes).unwrap();
    assert_eq!(page.pixels[..4], [BLACK, 0x000080, 0x008000, 0x008080]);
    bytes.truncate(128);
    bytes[3] = 4;
    bytes[66] = 4;
    bytes.extend_from_slice(&[0x01, 0x23, 0x45, 0x67]);
    let (page, _) = pcx::decode(&bytes).unwrap();
    assert_eq!(page.pixels[7], 0x808080);
}

#[test]
fn legacy_file_failures_leave_document_and_original_untouched() {
    let path = temp("overfull.pcx");
    let mut p = Paint::default();
    p.doc.page = Canvas::new(257, 1);
    p.save(&path).unwrap();
    let original = std::fs::read(&path).unwrap();
    p.doc.begin();
    for (i, pixel) in p.doc.page.pixels.iter_mut().enumerate() {
        *pixel = i as Color;
    }
    p.doc.commit();
    assert!(p.save(&path).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), original);
    let broken = temp("bad.msp");
    for invalid in [&b"LinS"[..], &b"DanM"[..], &original[..100]] {
        std::fs::write(&broken, invalid).unwrap();
        assert!(p.load(&broken).is_err());
        assert_eq!(p.path(), Some(path.as_path()));
        assert_eq!(p.doc.page.pixels[256], 256);
        assert!(p.dirty());
    }
    std::fs::remove_file(broken).unwrap();
    std::fs::remove_file(path).unwrap();
}

/// PBRUSH.EXE Save As > PCX using the original Win3.1 VGA build. The
/// three 131x80 files came from reopening and saving this test's Rust
/// outputs. The 640x442 file came from Edit > Paste From > CARS.BMP.
/// Only the unused header bytes and unused 1-bpp palette entries have
/// been cleared, since the Win16 writer left those fields uninitialized.
fn win16_fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src/paint/fixtures")
        .join(name)
}

#[test]
fn win16_pcx_from_scratch_with_original_wallpaper() {
    let mut p = Paint::default();
    p.load(&win16_fixture("cars.pcx")).unwrap();
    assert_eq!((p.doc.page.w, p.doc.page.h), (640, 442));
    let mut c = Canvas::new(640, 480);
    p.draw(&mut c, Rect::new(26, 64, W, H), true, 0);
    verify_pixels(
        &c,
        Rect::new(89, 67, 32, 32),
        "pbcarsverify_clean.png",
        0x5f421ca0e74753bf,
    );
}

#[test]
fn keyboard_selects_tools_sizes_and_both_colors_without_moving_mac_pointer() {
    let mut p = Paint::default();
    let m = Mods::default();
    event(&mut p, Event::Move(294, 176, m));
    for k in [Key::Tab, Key::Up, Key::Up, Key::Up, Key::Insert] {
        event(&mut p, Event::Key(k, m));
        if matches!(k, Key::Insert | Key::Delete) {
            p.key_up(k, m, W, H);
        }
    }
    assert_eq!(p.tool, Tool::Pick);
    assert_eq!(p.pointer.location, Some((45, 17)));
    assert_eq!(p.cursor(294, 176), Cursor::Hidden);
    assert!(p.pointer.tool_cursor);
    cmd(&mut p, "menu_enter");
    assert!(!p.pointer.tool_cursor);
    for k in [
        Key::Tab,
        Key::Down,
        Key::Insert,
        Key::Tab,
        Key::Right,
        Key::Up,
        Key::Right,
        Key::Delete,
    ] {
        event(&mut p, Event::Key(k, m));
        if matches!(k, Key::Insert | Key::Delete) {
            p.key_up(k, m, W, H);
        }
    }
    assert_eq!(p.size, 2);
    assert_eq!(p.bg, 0xff0000);
    event(&mut p, Event::Key(Key::Left, m));
    event(&mut p, Event::Key(Key::Insert, m));
    p.key_up(Key::Insert, m, W, H);
    assert_eq!(p.fg, 0xc0c0c0);
    event(&mut p, Event::Move(0, 0, m));
    assert_eq!(p.cursor(0, 0), Cursor::Arrow);
    assert!(!p.dirty());
}

#[test]
fn keyboard_zoom_aim_tracks_arrow_pels_then_insert_commits() {
    let mut p = Paint::default();
    let m = Mods::default();
    event(&mut p, Event::Move(294, 176, m));
    cmd(&mut p, "in");
    for k in [Key::Right, Key::Right, Key::Down, Key::Down] {
        event(&mut p, Event::Key(k, m));
        if matches!(k, Key::Insert | Key::Delete) {
            p.key_up(k, m, W, H);
        }
    }
    assert_eq!(p.hover, Some((233, 175)));
    event(&mut p, Event::Key(Key::Insert, m));
    assert_eq!(p.mode, Zoom::Aim);
    p.key_up(Key::Insert, m, W, H);
    assert!(p.mode.grid());
    assert_eq!(p.scroll, (233 * 8, 175 * 8));
    assert!(!p.dirty());
    event(&mut p, Event::Key(Key::Escape, m));
    assert_eq!(p.mode, Zoom::Normal);
    event(&mut p, Event::Blur);
    assert!(!p.pointer.virtual_cursor);
}

#[test]
fn insert_and_delete_drag_once_per_press_until_matching_release() {
    let m = Mods::default();
    let mut p = Paint {
        bg: 0xff0000,
        size: 0,
        ..Paint::default()
    };
    let l = calc_wnds(&p, W, H);
    for (key, other, ink, row) in [
        (Key::Insert, Key::Delete, BLACK, 12),
        (Key::Delete, Key::Insert, 0xff0000, 14),
    ] {
        let (x, y) = l.to_screen((30, row));
        event(&mut p, Event::Move(x, y, m));
        event(&mut p, Event::Key(key, m));
        event(&mut p, Event::Key(Key::Right, m));
        event(&mut p, Event::Key(key, m));
        p.key_up(other, m, W, H);
        assert!(p.key_dragging());
        event(&mut p, Event::Key(Key::Right, m));
        event(&mut p, Event::Key(Key::Right, Mods { shift: true, ..m }));
        p.key_up(key, m, W, H);
        assert!(!p.key_dragging());
        assert!(matches!(p.gesture, Gesture::Idle));
        event(&mut p, Event::Key(Key::Right, m));
        p.key_up(key, m, W, H);
        for x in 30..34 {
            assert_eq!(raster::color_at(&p.doc.page, (x, row)), ink);
        }
        assert_eq!(raster::color_at(&p.doc.page, (34, row)), WHITE);
        assert_eq!(p.scroll, (0, 0));
        cmd(&mut p, "undo");
        assert!(!p.dirty());
    }
}

#[test]
fn keyboard_drag_cancel_and_focus_loss_discard_preview_and_stale_release() {
    let m = Mods::default();
    let mut p = Paint::default();
    for stop in [
        Event::Key(Key::Escape, m),
        Event::Command("menu_enter"),
        Event::Blur,
    ] {
        event(&mut p, Event::Move(294, 176, m));
        event(&mut p, Event::Key(Key::Insert, m));
        event(&mut p, Event::Key(Key::Down, m));
        assert!(p.dirty());
        event(&mut p, stop);
        assert!(!p.key_dragging());
        p.key_up(Key::Insert, m, W, H);
        event(&mut p, Event::Key(Key::Right, m));
        assert!(!p.dirty());
        assert!(p.doc.page.pixels.iter().all(|&c| c == WHITE));
    }
}
