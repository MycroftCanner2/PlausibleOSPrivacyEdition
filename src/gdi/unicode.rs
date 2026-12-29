//! Native macOS extension for UTF-8 documents and filenames. CoreText does
//! grapheme shaping and font fallback only for missing bitmap characters.
//! No Core Graphics drawing reaches the window or replaces a Win16 strike.

use super::{Font, text::MASK_SIZE};
use core_foundation::{
    attributed_string::CFMutableAttributedString,
    base::{CFRange, TCFType},
    string::CFString,
};
use core_graphics::{
    base::kCGImageAlphaPremultipliedLast, color_space::CGColorSpace, context::CGContext,
};
use core_text::{font, line::CTLine, string_attributes::kCTFontAttributeName};
use std::{cell::RefCell, collections::HashMap};

type Mask = [u8; MASK_SIZE];

thread_local! {
    static CACHE: RefCell<HashMap<Font, HashMap<String, Mask>>> = RefCell::new(HashMap::new());
}

pub(super) fn rasterize(face: Font, cluster: &str) -> Option<Mask> {
    // Avoid feeding unbounded sequences of combining marks into a single cell.
    if cluster.len() > 256 {
        return None;
    }
    CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        let glyphs = cache.entry(face).or_default();
        if let Some(&mask) = glyphs.get(cluster) {
            return Some(mask);
        }
        let mask = make_mask(face, cluster)?;
        if glyphs.len() >= 2048 {
            glyphs.clear();
        }
        glyphs.insert(cluster.to_owned(), mask);
        Some(mask)
    })
}

fn make_mask(face: Font, cluster: &str) -> Option<Mask> {
    let (name, size) = match face {
        Font::System => ("Helvetica-Bold", 13.),
        Font::Normal => ("Helvetica", 11.),
        Font::NormalBold => ("Helvetica-Bold", 11.),
        Font::Sans10 => ("Helvetica", 13.),
        Font::Serif | Font::Times => ("Times-Roman", 11.),
        Font::Serif10 => ("Times-Roman", 13.),
        Font::Serif12 => ("Times-Roman", 16.),
        Font::Arial => ("Arial", 11.),
        Font::ArialBold => ("Arial-BoldMT", 11.),
        Font::Arial13 => ("Arial", 13.),
        Font::Arial13Bold => ("Arial-BoldMT", 13.),
        Font::Arial21 => ("Arial", 21.),
        Font::Arial28 => ("Arial", 28.),
        Font::Times13 => ("Times-Roman", 13.),
        Font::Arial15Bold => ("Arial-BoldMT", 15.),
        Font::Arial16Bold => ("Arial-BoldMT", 16.),
        Font::Arial19 => ("Arial", 19.),
        Font::Times15 => ("Times-Roman", 15.),
        Font::Times15Italic => ("Times-Italic", 15.),
        Font::Arial20 => ("Arial", 20.),
        Font::Arial27 => ("Arial", 27.),
        Font::Times21 => ("Times-Roman", 21.),
        Font::Times29 => ("Times-Roman", 29.),
        Font::Courier => ("Courier", 11.),
        Font::Courier10 => ("Courier", 13.),
        Font::Courier12 => ("Courier", 16.),
        Font::CourierNew18 => ("CourierNewPSMT", 18.),
        Font::CourierNew25 => ("CourierNewPSMT", 25.),
        Font::CourierNew => ("CourierNewPSMT", 11.),
        Font::Symbol | Font::SymbolRaster | Font::Wingdings => ("Symbol", 11.),
        Font::Fixed => ("Menlo", 12.),
    };
    let font = font::new_from_name(name, size).ok()?;
    let mut s = CFMutableAttributedString::new();
    s.replace_str(&CFString::new(cluster), CFRange::init(0, 0));
    // SAFETY: this immutable framework constant is initialized by CoreText.
    let key = unsafe { kCTFontAttributeName };
    s.set_attribute(CFRange::init(0, s.char_len()), key, &font);
    let line = CTLine::new_with_attributed_string(s.as_concrete_TypeRef());
    let bounds = line.get_typographic_bounds();
    let pitch = face.row_bytes();
    let margin = face.left_margin() as usize;
    let canvas_width = 8 * pitch;
    let width = if face == Font::Fixed {
        8
    } else {
        bounds
            .width
            .ceil()
            .clamp(1., (canvas_width - margin) as f64) as usize
    };
    let height = face.height() as usize;
    let mut ctx = CGContext::create_bitmap_context(
        None,
        canvas_width,
        height,
        8,
        canvas_width * 4,
        &CGColorSpace::create_device_rgb(),
        kCGImageAlphaPremultipliedLast,
    );
    ctx.data().fill(0);
    ctx.set_should_smooth_fonts(false);
    let sx = (width as f64 / bounds.width.max(1.)).min(1.);
    let sy = (height as f64 / (bounds.ascent + bounds.descent).max(1.)).min(1.);
    let x = (width as f64 - bounds.width * sx) / 2.;
    let y = (height as f64 - f64::from(face.ascent())).max(bounds.descent * sy);
    ctx.translate(x, y);
    ctx.scale(sx, sy);
    ctx.set_text_position(0., 0.);
    line.draw(&ctx);

    let mut mask = [0; MASK_SIZE];
    mask[0] = width as u8;
    for (y, row) in ctx.data().chunks_exact(canvas_width * 4).enumerate() {
        for x in 0..width {
            if row[x * 4 + 3] >= 88 {
                mask[1 + y * pitch + (x + margin) / 8] |= 128 >> ((x + margin) % 8);
            }
        }
    }
    Some(mask)
}
