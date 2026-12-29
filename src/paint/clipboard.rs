//! PBSERVER.C CutCopyObjectFormats / GetMF. All application windows run on
//! one desktop thread. Retain the native selection mask there and flatten
//! it to the current paper color only when publishing a bitmap or picture.
use super::*;
use std::cell::RefCell;

struct Clip {
    bitmap: Canvas,
    paper: Color,
    picture: bool,
}

thread_local! {
    static CLIP: RefCell<Option<Clip>> = const {RefCell::new(None)};
}

pub fn clear_clipboard() {
    CLIP.with_borrow_mut(|clip| *clip = None);
}

pub fn set_clipboard_bitmap(c: Canvas) {
    put(c, WHITE, false);
}

pub(super) fn put(c: Canvas, paper: Color, picture: bool) {
    if document::acceptable(c.w, c.h) && c.pixels.len() == (c.w * c.h) as usize {
        CLIP.with_borrow_mut(|clip| {
            *clip = Some(Clip {
                bitmap: c,
                paper,
                picture,
            })
        });
    }
}

/// Keep our native lasso mask when the host returned the same image.
/// A new image from another Mac application replaces all older formats.
pub(super) fn receive(p: &mut Paint, image: Canvas) {
    let same = CLIP.with_borrow(|clip| {
        clip.as_ref().is_some_and(|old| {
            let bitmap = &old.bitmap;
            bitmap.w == image.w
                && bitmap.h == image.h
                && bitmap
                    .pixels
                    .iter()
                    .zip(&image.pixels)
                    .all(|(&a, &b)| (if a == TRANSPARENT { old.paper } else { a }) == b)
        })
    });
    if !same {
        set_clipboard_bitmap(image);
    }
    CLIP.with_borrow(|clip| {
        if let Some(image) = clip {
            p.place_clip(&image.bitmap);
        }
    });
}

pub fn clipboard_bitmap() -> Option<Canvas> {
    CLIP.with_borrow(|clip| {
        let clip = clip.as_ref()?;
        let mut bitmap = clip.bitmap.clone();
        for c in &mut bitmap.pixels {
            if *c == TRANSPARENT {
                *c = clip.paper;
            }
        }
        Some(bitmap)
    })
}

/// Mirrors GetMF's SetWindowOrg, SetWindowExt and StretchBlt calls.
/// CF_METAFILEPICT is optional. Produce its raw Win3.x metafile stream
/// on demand, so a normal Copy does not allocate a second large bitmap.
pub fn clipboard_picture() -> Option<Vec<u8>> {
    if !CLIP.with_borrow(|clip| clip.as_ref().is_some_and(|c| c.picture)) {
        return None;
    }
    let image = clipboard_bitmap()?;
    let (w, h) = (image.w as u16, image.h as u16);
    let stride = (3 * u32::from(w) + 3) & !3;
    let bytes = stride * u32::from(h);
    let blit_words = 13 + (40 + bytes) / 2;
    let words = 9 + 5 + 5 + blit_words + 3;
    let mut data = Vec::with_capacity(words as usize * 2);
    let mut word = |v: u16| data.extend_from_slice(&v.to_le_bytes());
    for n in [
        1,
        9,
        0x0300,
        words as u16,
        (words >> 16) as u16,
        0,
        blit_words as u16,
        (blit_words >> 16) as u16,
        0,
        5,
        0,
        0x020b,
        0,
        0, // META_SETWINDOWORG
        5,
        0,
        0x020c,
        h,
        w, // META_SETWINDOWEXT
        blit_words as u16,
        (blit_words >> 16) as u16,
        0x0b41,
        0x0020,
        0x00cc, // META_DIBSTRETCHBLT SRCCOPY
        h,
        w,
        0,
        0,
        h,
        w,
        0,
        0,
        40,
        0,
        w,
        0,
        h,
        0,
        1,
        24,
        0,
        0,
        bytes as u16,
        (bytes >> 16) as u16,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
    ] {
        word(n);
    }
    for row in image.pixels.chunks_exact(w as usize).rev() {
        let end = data.len() + stride as usize;
        for pixel in row {
            data.extend_from_slice(&pixel.to_le_bytes()[..3]);
        }
        data.resize(end, 0);
    }
    data.extend_from_slice(&[3, 0, 0, 0, 0, 0]); // META_EOF
    debug_assert_eq!(data.len(), 2 * words as usize);
    Some(data)
}
