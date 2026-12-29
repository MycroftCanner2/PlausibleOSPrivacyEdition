use super::*;
use flate2::read::ZlibDecoder;
use std::io::Read;

/// Inspect the actual PDF device output, including row order, byte order,
/// page breaks and clearing the previous sheet before a partial tile.
fn rasters(p: &Paint) -> Vec<Vec<u8>> {
    let job = p.print_job().unwrap();
    let count = job.len();
    let doc = job.finish().unwrap();
    assert_eq!(doc.title, p.title());
    let mut source = &doc.pdf[..];
    let mut images = Vec::new();
    let marker = b"/Subtype /Image";
    let start = b"stream\n";
    while let Some(i) = source.windows(marker.len()).position(|s| s == marker) {
        source = &source[i + marker.len()..];
        let i = source
            .windows(start.len())
            .position(|s| s == start)
            .unwrap();
        source = &source[i + start.len()..];
        let mut image = Vec::new();
        let mut scan = ZlibDecoder::new(source);
        scan.read_to_end(&mut image).unwrap();
        source = &source[scan.total_in() as usize..];
        assert_eq!(image.len(), (PAGE_W * PAGE_H * 3) as usize);
        images.push(image);
    }
    assert_eq!(images.len(), count);
    images
}

fn rgb(data: &[u8], x: i32, y: i32) -> Color {
    let offset = ((y * PAGE_W + x) * 3) as usize;
    Color::from_be_bytes([0, data[offset], data[offset + 1], data[offset + 2]])
}

#[test]
fn fixed_point_margins_floor_pels_and_guard_before_allocating() {
    let mut p = Paint::default();
    assert_eq!(
        compute_print_rect(&p.page_setup),
        Ok(Rect::new(48, 48, 720, 960))
    );
    p.page_setup = ["0.309", ".01", "1.25", ".50", "", ""].map(String::from);
    assert_eq!(
        compute_print_rect(&p.page_setup),
        Ok(Rect::new(120, 28, 648, 1028))
    );
    p.page_setup = ["0", "0", "4.24", "4.26", "", ""].map(String::from);
    // The two horizontal margins total 8.50 inches, but floor individually
    // to 407 and 408. Reject the job rather than leaving a one-pixel sliver.
    assert_eq!(compute_print_rect(&p.page_setup), Err(INVALID_MARGINS));
    for input in ["", "-1", "3.4.5", "NaN", "999999999999999999999999999"] {
        p.page_setup[2] = input.into();
        assert!(p.print_job().is_err());
    }
    p.page_setup = ["0", "0", "0", "8.49", "", ""].map(String::from);
    assert_eq!(compute_print_rect(&p.page_setup).unwrap().w, 1);
    assert!(p.print_job().unwrap_err().contains(&MAX_PAGES.to_string()));
    p.page_setup[3] = "0".into();
    p.doc.page.pixels.pop();
    assert!(p.print_job().is_err());
}

#[test]
fn translate_string_recognizes_the_usa_directives_and_limits_expansion() {
    let now = time::macros::datetime!(1992-04-06 09:05:03 UTC);
    assert_eq!(
        translate_string("Middle&l&F && &P+7&r&T &D&C &p &q!", "Sketch.bmp", 3, now),
        ["Sketch.bmp & 10", "Middle 3 !", "09:05:03 Mon Apr 06 1992"]
    );
    assert_eq!(
        translate_string("&L&d&c&t&RPage &p+12 of 30&", "", 2, now),
        ["Mon Apr 06 1992", "09:05:03", "Page 14 of 30"]
    );
    let fields = translate_string("&f&f&f", &"É".repeat(50), 1, now);
    assert_eq!(fields[1], "É".repeat(79));
    let huge = format!("&P+{}", "9".repeat(70));
    assert!(!translate_string(&huge, "", 1, now)[1].is_empty());
}

#[test]
fn whole_picture_prints_across_before_down_and_clips_only_trailing_tiles() {
    let mut p = Paint::default();
    p.doc.page = blank(721, 961, 0x706050);
    for (x, y, ink) in [
        (0, 0, 0x335577),
        (720, 0, 0xff0077),
        (0, 960, 0x9988ff),
        (720, 960, 0x123456),
    ] {
        p.doc.page.pixel(x, y, ink);
    }
    let pages = rasters(&p);
    assert_eq!(pages.len(), 4);
    for (page, color) in pages.iter().zip([0x335577, 0xff0077, 0x9988ff, 0x123456]) {
        assert_eq!(rgb(page, 48, 48), color);
        assert_eq!(rgb(page, 47, 48), WHITE);
        assert_eq!(rgb(page, 48, 47), WHITE);
        assert_eq!(rgb(page, 768, 48), WHITE);
        assert_eq!(rgb(page, 48, 1008), WHITE);
    }
    assert_eq!(rgb(&pages[0], 767, 1007), 0x706050);
    assert_eq!(rgb(&pages[1], 48, 1007), 0x706050);
    assert_eq!(rgb(&pages[1], 49, 48), WHITE);
    assert_eq!(rgb(&pages[2], 767, 48), 0x706050);
    assert_eq!(rgb(&pages[2], 48, 49), WHITE);
    assert_eq!(rgb(&pages[3], 49, 49), WHITE);
}

#[test]
fn header_footer_use_left_center_right_and_one_line_gap() {
    let mut p = Paint::default();
    p.page_setup[4] = "&l&f&cPage &p+1&r&&".into();
    p.page_setup[5] = "&r&P".into();
    let pages = rasters(&p);
    assert_eq!(pages.len(), 1);
    let mut expected = blank_page();
    let f = PRINTER_FONT;
    expected.text(48, 16, "(Untitled)", f, BLACK);
    expected.text(408 - f.width("Page 2") / 2, 16, "Page 2", f, BLACK);
    expected.text(768 - f.width("&"), 16, "&", f, BLACK);
    expected.text(768 - f.width("1"), 1024, "1", f, BLACK);
    assert!(
        pages[0]
            .chunks_exact(3)
            .zip(expected.pixels)
            .all(|(triple, color)| triple == &color.to_be_bytes()[1..])
    );
}

#[test]
fn print_excludes_pick_frame_and_caret_and_keeps_live_text_editable() {
    let mut p = Paint::default();
    p.place_clip(&blank(10, 6, 0x123456));
    p.doc.page.pixel(639, 441, 0xabcdef);
    p.scroll = (32, 32);
    p.zoom = 2;
    let initial = p.selection.as_ref().unwrap().area;
    let page = rasters(&p).remove(0);
    assert_eq!(rgb(&page, 48, 48), 0x123456);
    assert_eq!(rgb(&page, 48 + 639, 48 + 441), 0xabcdef);
    assert_eq!(p.selection.as_ref().unwrap().area, initial);
    assert_eq!((p.zoom, p.scroll), (2, (32, 32)));
    assert!(p.dirty());
    p.event(Event::Command("undo"), 606, 340);
    assert!(!p.dirty());
    p.tool = Tool::Text;
    let (x, y) = calc_wnds(&p, 606, 340).to_screen((60, 80));
    let m = Mods::default();
    p.event(Event::Down(x, y, Mouse::Left, m, 1), 606, 340);
    p.event(Event::Up(x, y, Mouse::Left, m), 606, 340);
    p.event(Event::Text("Hello".into()), 606, 340);
    let preview = p.doc.page.clone();
    assert!(preview.pixels.contains(&BLACK));
    let page = rasters(&p).remove(0);
    for y in 0..preview.h {
        for x in 0..preview.w {
            assert_eq!(
                rgb(&page, x + 48, y + 48),
                raster::color_at(&preview, (x, y))
            );
        }
    }
    assert_eq!(p.doc.page.pixels, preview.pixels);
    assert!(matches!(p.gesture, Gesture::Text { .. }));
    p.event(Event::Key(Key::Escape, m), 606, 340);
    assert!(!p.dirty());
}

#[test]
fn print_menu_is_host_gated_and_ctrl_p_still_shows_the_picture() {
    let mut p = Paint::default();
    let item = p.menus()[0]
        .1
        .iter()
        .find(|i| i.command == "print")
        .cloned()
        .unwrap();
    assert!(!item.enabled);
    p.event(
        Event::Key(
            Key::Char('p'),
            Mods {
                ctrl: true,
                ..Mods::default()
            },
        ),
        606,
        340,
    );
    assert!(p.view_picture);
}

#[test]
fn uncommitted_monochrome_brush_keeps_image_phase_across_sheet_edges() {
    let mut p = Paint::default();
    p.doc.page = blank(725, 8, WHITE);
    p.doc.mono = true;
    p.doc.begin();
    p.doc.page.clear(0x808080);
    p.page_setup[2] = "0.54".into();
    let pages = rasters(&p);
    assert_eq!(pages.len(), 2);
    // floor(.54 * 96) leaves an odd 717-pel body. The gray brush
    // continues in the second band at x=717 rather than restarting.
    for y in 0..8 {
        for x in 0..725 {
            let sheet = &pages[(x / 717) as usize];
            let printed = rgb(sheet, 51 + x % 717, 48 + y);
            assert_eq!(printed, if (x + y) & 1 == 0 { WHITE } else { BLACK });
        }
    }
    assert!(p.doc.page.pixels.iter().all(|&p| p == 0x808080));
    p.doc.cancel();
    assert!(!p.dirty());
}

#[test]
fn desktop_file_print_and_mac_shortcut_emit_identical_documents() {
    let mut d = crate::desktop::Desktop::standalone(Kind::Paint);
    d.attach_printer();
    let key = |k| Input::Key(k, Mods::default());
    let print = |events: Vec<HostAction>| {
        events.into_iter().find_map(|event| match event {
            HostAction::Print(doc) => Some(doc),
            _ => None,
        })
    };
    let before = d.render().pixels.clone();
    d.event(key(Key::F(10)));
    d.event(key(Key::Char('f')));
    let from_menu = print(d.event(key(Key::Char('p')))).unwrap();
    let from_mac = print(d.event(Input::Key(
        Key::Char('p'),
        Mods {
            cmd: true,
            ..Mods::default()
        },
    )))
    .unwrap();
    assert_eq!(from_menu.title, "Paintbrush - (Untitled)");
    assert!(from_mac.pdf == from_menu.pdf);
    assert!(d.render().pixels == before);
    assert!(
        print(d.event(Input::Key(
            Key::Char('p'),
            Mods {
                ctrl: true,
                ..Mods::default()
            }
        )))
        .is_none()
    );
    assert!(d.render().pixels != before);
    d.event(key(Key::Escape));
    assert!(d.render().pixels == before);
}
