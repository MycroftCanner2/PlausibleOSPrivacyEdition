use super::*;

#[test]
fn winrect_intersection_and_paired_clips() {
    let a = Rect::new(2, 3, 4, 5);
    assert!(a.contains(2, 3));
    assert!(!a.contains(6, 3));
    assert!(!a.contains(3, 8));
    assert_eq!(a.intersect(Rect::new(6, 3, 1, 1)), Rect::default());
    assert_eq!(a.intersect(Rect::new(5, 4, 2, 2)), Rect::new(5, 4, 1, 2));
    let mut c = Canvas::new(9, 10);
    c.push_clip(a);
    c.push_clip(Rect::new(3, 0, 2, 12));
    c.fill(Rect::new(0, 0, 9, 10), GRAY);
    assert_eq!(c.get_pixel(2, 3), None);
    assert_eq!(c.get_pixel(3, 3), Some(GRAY));
    c.pop_clip();
    assert_eq!(c.get_pixel(2, 3), Some(BLACK));
    c.pixel(2, 3, NAVY);
    c.pop_clip();
    assert_eq!(c.get_pixel(2, 3), Some(NAVY));
    assert_eq!(c.pixels.iter().filter(|&&p| p == GRAY).count(), 10);
}

#[test]
fn inner_line_dda_matches_clipped_driver_in_every_octant() {
    // Independent direct recurrence for LINEDDA.ASM's four loops,
    // retaining the jge vs jg distinction when Y decreases.
    let mut c = Canvas::new(7, 6);
    c.push_clip(Rect::new(1, 1, 5, 4));
    let mut reference = c.clone();
    for x in -2..=8 {
        for y in -2..=8 {
            for ex in -2..=8 {
                for ey in -2..=8 {
                    c.clear(BLACK);
                    reference.clear(BLACK);
                    c.line_to(x, y, ex, ey, WHITE);
                    let dx = (ex - x).abs();
                    let dy = (ey - y).abs();
                    let major = dx.max(dy);
                    let mut error = (major + i32::from(ey < y)) / 2;
                    let mut p = (x, y);
                    for _ in 0..major {
                        reference.pixel(p.0, p.1, WHITE);
                        error -= dx.min(dy);
                        let step = error < 0 || (error == 0 && ey < y);
                        if dx > dy || step {
                            p.0 += (ex - x).signum();
                        }
                        if dx <= dy || step {
                            p.1 += (ey - y).signum();
                        }
                        if step {
                            error += major;
                        }
                    }
                    assert_eq!(c.pixels, reference.pixels, "({x},{y}) to ({ex},{ey})");
                }
            }
        }
    }
}

#[test]
fn clipped_lines_are_bounded_by_the_device() {
    let mut c = Canvas::new(5, 5);
    c.line(i32::MIN, i32::MIN, i32::MAX, i32::MAX, WHITE);
    for n in 0..5 {
        assert_eq!(c.get_pixel(n, n), Some(WHITE));
    }
    c.line(i32::MAX, 1, i32::MIN, 2, NAVY);
    c.line(2, i32::MIN, 3, i32::MAX, GRAY);
    c.line_to(0, 0, 0, 0, BLACK);
    assert_eq!(c.get_pixel(0, 0), Some(WHITE));
}

#[test]
fn rectangle_body_orders_reversed_bounds_and_preserves_hollow_interiors() {
    let mut c = Canvas::new(6, 6);
    c.rectangle(Rect::new(5, 5, -4, -4), Some(WHITE), Some(TEAL));
    c.frame(Rect::new(1, 1, 4, 4), NAVY);
    assert_eq!(c.pixels.iter().filter(|&&p| p == TEAL).count(), 4);
    assert_eq!(c.pixels.iter().filter(|&&p| p == NAVY).count(), 12);
}

#[test]
fn vga_palette_matches_driver_registers_and_dac_overrides() {
    // VGA/VGA.ASM Code_palette and the two DAC writes in SET_MODE.
    let regs: [u32; 16] = [
        0x00, 0x0c, 0x0a, 0x0e, 0x01, 0x15, 0x23, 0x07, 0x0f, 0x24, 0x12, 0x36, 0x09, 0x2d, 0x1b,
        0x3f,
    ];
    for (i, &reg) in regs.iter().enumerate() {
        let dac = |six: u32| (six << 2) | (six >> 4);
        let channel =
            |bit: u32| ((reg >> bit) & 1_u32) * 0xaa + ((reg >> (bit + 3)) & 1_u32) * 0x55;
        let rgb = match reg {
            0x07 => (dac(0x21), dac(0x22), dac(0x23)),
            0x0f => (dac(0x30), dac(0x31), dac(0x32)),
            _ => (channel(2), channel(1), channel(0)),
        };
        assert_eq!(PALETTE[i], (rgb.0 << 16) | (rgb.1 << 8) | rgb.2);
        assert_eq!(vga(PALETTE[i]), PALETTE[i]);
    }
    assert_eq!(vga(0xc0c0c0), GRAY);
    assert_eq!(vga(TRANSPARENT), TRANSPARENT);
}

#[test]
fn raster_operations_cover_every_boolean_table() {
    assert_eq!(Rop3::from_win16(0x00f00021), Some(Rop3::PATCOPY));
    assert_eq!(Rop3::from_win16(0x01cc0020), None);
    for op in 0..=255 {
        for bits in 0..8 {
            let input = |bit| if bits & bit != 0 { WHITE } else { BLACK };
            assert_eq!(
                Rop3(op).apply(input(4), input(2), input(1)),
                if op & (1 << bits) != 0 { WHITE } else { BLACK },
                "rop={op:02x} index={bits}"
            );
        }
    }
    assert_eq!(Rop3::DSTINVERT.apply(BLACK, BLACK, GRAY), DARK);
    assert_eq!(Rop3::SRCINVERT.apply(BLACK, NAVY, TEAL), PALETTE[2]);
    assert_eq!(
        Rop3::SRCAND.apply(BLACK, 0x123456, 0xabc123),
        0x123456 & 0xabc123
    );
}

#[test]
fn blt_output_respects_clipping_pitch_mask_and_overlap() {
    let mut c = Canvas::new(5, 4);
    c.push_clip(Rect::new(1, 0, 3, 3));
    c.blit(
        -1,
        -1,
        4,
        3,
        &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, TRANSPARENT, 12],
    );
    assert_eq!(c.pixels[..10], [0, 7, 8, 0, 0, 0, 0, 12, 0, 0]);
    assert!(!c.bit_blt(Rect::new(0, 0, 5, 5), &[1], BLACK, Rop3::SRCCOPY));
    assert!(!c.pat_blt(Rect::new(0, 0, 1, 1), GRAY, Rop3::SRCCOPY));
    c.pop_clip();
    c.pat_blt(Rect::new(5, 4, -3, -2), NAVY, Rop3::PATCOPY);
    assert_eq!(c.get_pixel(2, 2), Some(NAVY));
    for (dx, dy) in [(-1, -1), (-1, 1), (1, -1), (1, 1), (0, 0)] {
        c.pixels = (0..20).collect();
        let backup = c.clone();
        c.copy_within(Rect::new(0, 0, 5, 4), dx, dy);
        for y in 0..4 {
            for x in 0..5 {
                let expected = backup
                    .get_pixel(x - dx, y - dy)
                    .or_else(|| backup.get_pixel(x, y));
                assert_eq!(c.get_pixel(x, y), expected);
            }
        }
    }
}

#[test]
fn source_copy_matches_masked_pixels_at_clipped_scan_boundaries() {
    let clip = Rect::new(2, 1, 19, 6);
    for width in [1, 7, 16, 17, 23, 35] {
        for left in [-4, 0, 3, 16, 21] {
            let source: Vec<_> = (0..width * 8)
                .map(|i| match i / width % 4 {
                    0 => TRANSPARENT,
                    1 if i % 3 == 0 => TRANSPARENT,
                    2 => TRANSPARENT + 1, // Only the exact sentinel preserves D.
                    _ => (i + 1) as u32,
                })
                .collect();
            let mut c = Canvas::new(23, 9);
            c.clear(TEAL);
            c.push_clip(clip);
            assert!(c.bit_blt(Rect::new(left, -1, width, 8), &source, BLACK, Rop3::SRCCOPY));
            c.pop_clip();
            for y in 0..c.h {
                for x in 0..c.w {
                    let value = if clip.contains(x, y) && (left..left + width).contains(&x) {
                        source[((y + 1) * width + x - left) as usize]
                    } else {
                        TRANSPARENT
                    };
                    let expected = if value == TRANSPARENT { TEAL } else { value };
                    assert_eq!(
                        c.get_pixel(x, y),
                        Some(expected),
                        "x={x}, y={y}, w={width}, left={left}"
                    );
                }
            }
        }
    }
}

#[test]
fn focus_rect_is_reversible_and_preserves_corners() {
    let mut c = Canvas::new(10, 7);
    c.clear(GRAY);
    let area = Rect::new(1, 1, 8, 5);
    c.focus_rect(area);
    assert_eq!(c.get_pixel(8, 1), Some(GRAY));
    assert!(c.pixels.contains(&DARK));
    c.focus_rect(area);
    assert!(c.pixels.iter().all(|&v| v == GRAY));
}

fn checksum(bytes: impl IntoIterator<Item = u8>) -> u64 {
    bytes.into_iter().fold(0xcbf29ce484222325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x100000001b3)
    })
}

#[test]
fn every_vga_glyph_matches_the_original_column_major_fnt_bits() {
    // Goldens measured independently from each original FNT column strip.
    // Each glyph contributes its advance then 16 monochrome pixels per row.
    for (font, expected) in [
        (Font::System, 0xc79a6770c9da1ecc),
        (Font::Courier, 0x4f45d02bd10dbac4),
        (Font::Courier10, 0x5d1b0eef2794b824),
        (Font::Courier12, 0x717338dbc2fb5fba),
        (Font::Normal, 0xbd7bacc15ba13b99),
        (Font::Fixed, 0xd3971ab8b13045d9),
        (Font::Sans10, 0x90fbdfc0b4b10445),
        (Font::Serif, 0x989b207074df87d2),
        (Font::Serif10, 0x15ac1581a325edc0),
        (Font::Serif12, 0xbd0ba5886d92f2c3),
        (Font::SymbolRaster, 0xbef505d385647ccd),
    ] {
        let mut values = Vec::new();
        let mut c = Canvas::new(16, font.height());
        for b in 32..=255 {
            c.clear(BLACK);
            c.ansi(0, 0, &[b], font, WHITE);
            values.push(font.ansi_glyph(b).unwrap()[0]);
            values.extend(c.pixels.iter().map(|&p| u8::from(p == WHITE)));
        }
        assert_eq!(checksum(values), expected, "{font:?}");
    }
}

#[test]
fn partially_clipped_variable_text_preserves_all_pixels_and_positions() {
    let mut expected = Canvas::new(160, 16);
    let mut clipped = expected.clone();
    assert_eq!(Font::System.width("Program Manager"), 116);
    assert_eq!(Font::Normal.width("Program Manager"), 84);
    assert_eq!(Font::Fixed.width("Program Manager"), 120);
    for f in [Font::Normal, Font::Fixed, Font::System] {
        let r = Rect::new(4, 5, 53, 7);
        expected.clear(BLACK);
        clipped.clear(BLACK);
        expected.text(-2, -1, "Wîndow’s Ångström", f, GRAY);
        clipped.push_clip(r);
        clipped.text(-2, -1, "Wîndow’s Ångström", f, GRAY);
        clipped.pop_clip();
        for y in 0..16 {
            for x in 0..160 {
                let color = if r.contains(x, y) {
                    expected.get_pixel(x, y)
                } else {
                    Some(BLACK)
                };
                assert_eq!(clipped.get_pixel(x, y), color);
            }
        }
    }
}

#[test]
fn pushbutton_pixels_match_lossless_char_and_pifedit_captures() {
    // RGB bytes from CHAR.EXE (553,61), (553,88), and PIFEDIT.EXE
    // (235,322) in the original 640x480 VGA session.
    for (width, label, default, golden) in [
        (67, "Close", false, 0xc581635b8b4eaeb2),
        (67, "&Select", true, 0x5abeceb5c1c76a46),
        (91, "&Advanced...", false, 0xa87100a6852563b1),
    ] {
        let mut c = Canvas::new(width, 23);
        c.clear(WHITE);
        c.button_with(
            Rect::new(0, 0, width, 23),
            label,
            ButtonStyle {
                default,
                ..Default::default()
            },
        );
        let rgb = c
            .pixels
            .iter()
            .flat_map(|p| p.to_be_bytes().into_iter().skip(1));
        assert_eq!(checksum(rgb), golden, "{label}");
    }
}

#[cfg(target_os = "macos")]
#[test]
fn coretext_fills_one_fixed_cell_per_grapheme() {
    let mut c = Canvas::new(32, 15);
    let text = "e\u{301}Ω日🐚";
    assert_eq!(Font::Fixed.width(text), 32);
    c.text(0, 0, text, Font::Fixed, WHITE);
    for cell in 0..4 {
        assert!((0..15).any(|y| (0..8).any(|x| c.get_pixel(cell * 8 + x, y) == Some(WHITE))));
    }
}

#[test]
fn focus_and_disabled_brush_phase_match_vga_captures() {
    // OK from Notepad Print Setup (295,282), Copy from CHARMAP (553,116),
    // Find Next from Notepad Find (404,191).
    for (width, height, label, style, golden) in [
        (
            88,
            23,
            "&Find Next",
            ButtonStyle {
                disabled: true,
                ..Default::default()
            },
            0x128f09f8a47ce1e8,
        ),
        (
            58,
            28,
            "OK",
            ButtonStyle {
                default: true,
                focused: true,
                font: Font::System,
                ..Default::default()
            },
            0x048c92fa819618d4,
        ),
        (
            67,
            23,
            "&Copy",
            ButtonStyle {
                disabled: true,
                ..Default::default()
            },
            0x38ffba8e3349bb84,
        ),
    ] {
        for offset in [0, 1] {
            let mut c = Canvas::new(width + offset, height);
            c.clear(WHITE);
            c.button_with(Rect::new(offset, 0, width, height), label, style);
            let rgb = c
                .pixels
                .chunks_exact(c.w as usize)
                .flat_map(|row| &row[offset as usize..])
                .flat_map(|p| p.to_be_bytes().into_iter().skip(1));
            assert_eq!(checksum(rgb), golden, "{label} at {offset}");
        }
    }
}

#[test]
fn truetype_masks_reproduce_the_original_getbitmapbits_records() {
    // Exported by the standalone Win16 helper using ExtTextOut into a
    // 64x64 mono DC. Reconstruct each record from the Rust rendering, not
    // the stored mask bytes, so negative A and C widths are covered.
    for (face, golden) in [
        (Font::Arial, 0x3107f5aa1c0cdafc),
        (Font::Arial13, 0xb9c1b5cf6fd75c34),
        (Font::Arial13Bold, 0xad3e0d55ab8275e7),
        (Font::Arial21, 0x7fc46e996f55b6a4),
        (Font::Arial28, 0x2550a61f1d2d625c),
        (Font::Times13, 0x01d799c16b208de7),
        (Font::Arial15Bold, 0x07e56506a202d44b),
        (Font::Arial16Bold, 0xc5044cf5b324f685),
        (Font::Arial19, 0x44313e19f41e85dd),
        (Font::Times15, 0xe766a0762539433a),
        (Font::Times15Italic, 0xf191e4a8d23bb7a4),
        (Font::Arial20, 0xf6e0a2bf6f16d8d0),
        (Font::Arial27, 0x543455f077363bdf),
        (Font::ArialBold, 0x5dbf5c7cd3ecdc3c),
        (Font::CourierNew, 0xc3ec9cc36696b80e),
        (Font::CourierNew18, 0xf798d793ab262665),
        (Font::CourierNew25, 0xcb938ce59aac59fa),
        (Font::Times21, 0x63b85b833e8406ec),
        (Font::Times29, 0xd5b2d1cac5cb3ab9),
        (Font::Symbol, 0x7ce1d2706c3258bf),
        (Font::Times, 0xa7f1dc2177a7cf4a),
        (Font::Wingdings, 0xcdd5d0f7a3e03102),
    ] {
        let mut c = Canvas::new(64, 64);
        let mut output = Vec::with_capacity(224 * 513);
        for code in 32..=255 {
            c.clear(WHITE);
            c.ansi(8, 0, &[code], face, BLACK);
            output.push(face.ansi_width(&[code]) as u8);
            mono_record(&c, &mut output);
        }
        assert_eq!(checksum(output), golden, "{face:?}");
    }
}

#[test]
fn symbol_cells_match_the_win31_character_map() {
    // APPS/CHARMAP/CHARMAP.C RecalcCharMap and DrawSymbolChars. Exclude
    // just the three cells touched by the current selection outline.
    let mut cell = Canvas::new(15, 16);
    let mut output = Vec::new();
    for code in 32..=255 {
        if matches!(code, 32 | 33 | 64) {
            continue;
        }
        let face = Font::Symbol;
        let x = (16 - face.ansi_width(&[code])) / 2 - 1;
        let y = (21 - face.height()) / 2 - 2;
        cell.clear(WHITE);
        cell.ansi(x, y, &[code], face, BLACK);
        output.extend(cell.pixels.iter().map(|&p| p as u8));
    }
    assert_eq!(checksum(output), 0xacfeeb87a084b38e);
}

#[test]
fn pattern_brush_keeps_dc_phase_through_clipping() {
    let mut c = Canvas::new(19, 13);
    let pattern = color_dither(0x7f6042);
    let clip = Rect::new(2, 3, 15, 9);
    c.push_clip(clip);
    assert!(c.pattern_blt(Rect::new(-1, 0, 22, 19), &pattern, (5, -1), Rop3::PATCOPY));
    c.pop_clip();
    for y in 0..c.h {
        for x in 0..c.w {
            let p = if clip.contains(x, y) {
                pattern[(((y + 1) % 8) * 8 + (x - 5).rem_euclid(8)) as usize]
            } else {
                BLACK
            };
            assert_eq!(c.get_pixel(x, y), Some(p));
        }
    }
    assert_eq!(Rop3::DSTINVERT.apply(0x123456, 0x654321, GRAY), DARK);
    assert_eq!(Rop3::SRCINVERT.apply(0x123456, WHITE, GRAY), DARK);
    assert_eq!(Rop3::NOTSRCCOPY.apply(0x123456, GRAY, 0x654321), DARK);
}

/// Re-create the monochrome GetBitmapBits layout of a Win16 memory DC.
fn mono_record(c: &Canvas, out: &mut Vec<u8>) {
    out.extend(c.pixels.chunks_exact(8).map(|chunk| {
        chunk
            .iter()
            .fold(0u8, |byte, &p| (byte << 1) | u8::from(p == WHITE))
    }));
}

#[test]
fn alternate_polygon_scan_matches_win16_memory_dc() {
    // Polygon with ALTERNATE, NULL_PEN and BLACK_BRUSH. Include clipped
    // walls, concave polygons, self-intersections and repeated vertices.
    let mut rng = reference_sequence();
    let mut coord = || (rng() % 80) as i32 - 8;
    let mut c = Canvas::new(64, 64);
    let mut output = Vec::with_capacity(1024 * 512);
    for i in 0..1024 {
        let points: Vec<_> = (0..3 + i % 14).map(|_| (coord(), coord())).collect();
        c.clear(WHITE);
        c.fill_polygon(&points, BLACK);
        mono_record(&c, &mut output);
    }
    assert_eq!(checksum(output), 0x0b0a450d27aa17da);
}

#[test]
fn ellipse_and_round_rect_match_win16_memory_dc() {
    // Original Ellipse / RoundRect at (3,3) using PS_INSIDEFRAME,
    // NULL_PEN and both hollow and solid brushes. The corner diameter
    // used for the last sample is Paintbrush's ROUNDmax on VGA.
    let mut c = Canvas::new(64, 64);
    for (diameter, golden) in [
        (0, 0xcf9b364d3d761861),
        (7, 0xdb159dc408f7e521),
        (30, 0x125c09c052af9252),
    ] {
        let mut output = Vec::new();
        for width in [0, 1, 2, 3, 5, 8, 15] {
            for fill in [false, true] {
                if width == 0 && !fill {
                    continue;
                }
                let pen = (width > 0).then_some((BLACK, width));
                let brush = fill.then_some(BLACK);
                for (w, h) in [
                    (1, 1),
                    (2, 5),
                    (3, 3),
                    (4, 5),
                    (5, 5),
                    (8, 8),
                    (9, 10),
                    (12, 13),
                    (14, 13),
                    (15, 10),
                    (16, 16),
                    (31, 16),
                    (32, 31),
                    (37, 55),
                    (56, 42),
                ] {
                    c.clear(WHITE);
                    let r = Rect::new(3, 3, w, h);
                    if diameter == 0 {
                        c.ellipse(r, pen, brush);
                    } else {
                        c.round_rect(r, diameter, diameter, pen, brush);
                    }
                    mono_record(&c, &mut output);
                }
            }
        }
        assert_eq!(checksum(output), golden, "corner diameter {diameter}");
    }
}

/// Identical input sequence for the independent Win16 reference programs.
fn reference_sequence() -> impl FnMut() -> u32 {
    let mut seed = 0x1841u32;
    move || {
        seed = seed.wrapping_mul(214013).wrapping_add(2531011);
        seed >> 16
    }
}

#[test]
fn line_pixels_match_win16_moveto_lineto() {
    // 64x64 monochrome memory DC, WHITE background, BLACK_PEN.
    let mut rng = reference_sequence();
    let mut coord = || (rng() % 96) as i32 - 16;
    let mut c = Canvas::new(64, 64);
    let mut output = Vec::with_capacity(4096 * 512);
    for _ in 0..4096 {
        c.clear(WHITE);
        c.line_to(coord(), coord(), coord(), coord(), BLACK);
        mono_record(&c, &mut output);
    }
    assert_eq!(checksum(output), 0xd2b5133248a14b64);
}

#[test]
fn rgb_realization_matches_win16_vga_driver() {
    // GetNearestColor on a VGA DC and GetPixel after CreateSolidBrush /
    // PatBlt(PATCOPY) into an 8x8 compatible bitmap. Compare physical
    // plane indices, since Win16 returns logical COLORREF values.
    let mut rng = reference_sequence();
    let plane = |c| PALETTE.iter().position(|&p| p == c).unwrap() as u8;
    let mut solids = Vec::with_capacity(4096);
    let mut brushes = Vec::with_capacity(512 * 64);
    for i in 0..4096 {
        let bgr = ((rng() & 255) << 16) | rng();
        let rgb = bgr.swap_bytes() >> 8;
        solids.push(plane(nearest_color(rgb)));
        if i < 512 {
            brushes.extend(color_dither(rgb).map(plane));
        }
    }
    assert_eq!(checksum(solids), 0xea4a956894e156c5);
    assert_eq!(checksum(brushes), 0x3ca12b290405d92b);
}

#[test]
fn truetype_typographic_characters_use_original_ansi_glyphs() {
    let text = "“Œuvre” — … • ™ Ÿ";
    let bytes = b"\x93\x8cuvre\x94 \x97 \x85 \x95 \x99 \x9f";
    for font in [Font::Arial13, Font::Times15, Font::Times15Italic] {
        let mut expected = Canvas::new(200, 20);
        let mut actual = expected.clone();
        expected.ansi(3, 2, bytes, font, WHITE);
        actual.text(3, 2, text, font, WHITE);
        assert_eq!(font.width(text), font.ansi_width(bytes));
        assert_eq!(actual.pixels, expected.pixels, "{font:?}");
    }
}
