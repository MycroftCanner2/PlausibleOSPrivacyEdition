//! User-initiated exchange with the Mac pasteboard. The normal text path
//! stays on arboard. Bitmap transfers offer both named PNG and TIFF formats,
//! so copying is lossless even between apps that only support one of them.
//! Diagnostics get a private named pasteboard with no link to the general one.
use std::{ffi::CStr, io::Cursor, slice};

use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits, RgbImage};
use objc::{
    msg_send,
    rc::{StrongPtr, autoreleasepool},
    runtime::{BOOL, Class, Object, Sel, YES},
};

use super::appkit::{sel, string};
use crate::{api::Input, gdi::Canvas, paint::clipboard_size_supported};

type Id = *mut Object;
const PNG: &CStr = c"public.png";
const TIFF: &CStr = c"public.tiff";
const TEXT: &CStr = c"public.utf8-plain-text";
const FORMATS: &[(&CStr, ImageFormat)] = &[
    (PNG, ImageFormat::Png),
    (TIFF, ImageFormat::Tiff),
    (c"public.jpeg", ImageFormat::Jpeg),
    (c"com.microsoft.bmp", ImageFormat::Bmp),
];
const MAX_BYTES: usize = 64 * 1024 * 1024;

fn decode(data: &[u8], format: ImageFormat) -> Result<Canvas, String> {
    if data.is_empty() || data.len() > MAX_BYTES {
        return Err("Unsupported bitmap data length".into());
    }
    let mut reader = ImageReader::with_format(Cursor::new(data), format);
    let mut limits = Limits::default();
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(|e| e.to_string())?;
    let (w, h) = decoder.dimensions();
    if !clipboard_size_supported(w as i32, h as i32) || decoder.total_bytes() > 128 * 1024 * 1024 {
        return Err("Clipboard image exceeds Paintbrush dimensions".into());
    }
    let orientation = decoder.orientation().ok();
    let mut image = DynamicImage::from_decoder(decoder).map_err(|e| e.to_string())?;
    if let Some(o) = orientation {
        image.apply_orientation(o);
    }
    let rgba = image.into_rgba8();
    let mut c = Canvas::new(rgba.width() as i32, rgba.height() as i32);
    for (out, pixel) in c.pixels.iter_mut().zip(rgba.pixels()) {
        let [r, g, b, a] = pixel.0;
        // Match Paintbrush's file import onto opaque white paper.
        let matte = |v: u8| 255 - ((255 - u32::from(v)) * u32::from(a) + 127) / 255;
        *out = (matte(r) << 16) | (matte(g) << 8) | matte(b);
    }
    Ok(c)
}

fn encode(c: &Canvas) -> Result<(Vec<u8>, Vec<u8>), String> {
    if !clipboard_size_supported(c.w, c.h) || c.pixels.len() != (c.w * c.h) as usize {
        return Err("Invalid Paintbrush selection dimensions".into());
    }
    let image = RgbImage::from_fn(c.w as u32, c.h as u32, |x, y| {
        let [_, r, g, b] = c.pixels[(y * c.w as u32 + x) as usize].to_be_bytes();
        image::Rgb([r, g, b])
    });
    let write = |fmt| {
        let mut out = Cursor::new(Vec::new());
        image.write_to(&mut out, fmt).map_err(|e| e.to_string())?;
        Ok::<_, String>(out.into_inner())
    };
    Ok((write(ImageFormat::Png)?, write(ImageFormat::Tiff)?))
}

pub(super) enum Clipboard {
    System,
    Private(StrongPtr),
}

impl Clipboard {
    pub fn new(probe: bool) -> Result<Self, String> {
        if !probe && !cfg!(test) {
            return Ok(Self::System);
        }
        // SAFETY: AppKit supplies a fresh autoreleased pasteboard. Retain it
        // until the diagnostic completes and relinquish its name on drop.
        unsafe {
            let board: Id = msg_send![
                Class::get("NSPasteboard").unwrap(),
                pasteboardWithUniqueName
            ];
            if board.is_null() {
                return Err("Private pasteboard unavailable".into());
            }
            Ok(Self::Private(StrongPtr::retain(board)))
        }
    }

    fn board(&self) -> Result<Id, String> {
        let board: Id = match self {
            Self::Private(board) => **board,
            // SAFETY: Only the normal host asks for the general pasteboard,
            // and only after the user chooses a clipboard command.
            Self::System => unsafe {
                msg_send![Class::get("NSPasteboard").unwrap(), generalPasteboard]
            },
        };
        if board.is_null() {
            Err("Pasteboard unavailable".into())
        } else {
            Ok(board)
        }
    }

    pub fn set_text(&self, text: String) -> Result<(), String> {
        match self {
            Self::System => arboard::Clipboard::new()
                .and_then(|mut cb| cb.set_text(text))
                .map_err(|e| e.to_string()),
            Self::Private(_) => self.publish(&[(TEXT, text.as_bytes())]),
        }
    }

    fn text(&self) -> String {
        match self {
            Self::System => arboard::Clipboard::new()
                .and_then(|mut cb| cb.get_text())
                .unwrap_or_default(),
            Self::Private(_) => self
                .read(TEXT, |bytes| {
                    String::from_utf8(bytes.to_vec()).map_err(|e| e.to_string())
                })
                .ok()
                .flatten()
                .unwrap_or_default(),
        }
    }

    pub fn set_bitmap(&self, c: &Canvas) -> Result<(), String> {
        let (png, tiff) = encode(c)?;
        self.publish(&[(PNG, &png), (TIFF, &tiff)])
    }

    pub fn paste(&self, prefer_bitmap: bool) -> Input {
        if prefer_bitmap {
            for &(uti, fmt) in FORMATS {
                match self.read(uti, |data| decode(data, fmt)) {
                    Ok(Some(c)) => return Input::PasteBitmap(c),
                    Ok(None) => {}
                    Err(error) => eprintln!("Clipboard {}: {error}", uti.to_string_lossy()),
                }
            }
        }
        Input::Paste(self.text())
    }

    /// Validate both independent representations on a test-only pasteboard.
    pub fn verify_bitmap(&self, expected: &Canvas) -> Result<(), String> {
        if !matches!(self, Self::Private(_)) {
            return Err("Expected a private pasteboard".into());
        }
        for (uti, fmt) in [(PNG, ImageFormat::Png), (TIFF, ImageFormat::Tiff)] {
            let image = self
                .read(uti, |data| decode(data, fmt))?
                .ok_or_else(|| format!("Missing {fmt:?} representation"))?;
            if image.w != expected.w || image.h != expected.h || image.pixels != expected.pixels {
                return Err(format!("Private {fmt:?} pasteboard altered the selection"));
            }
        }
        Ok(())
    }

    /// Let AppKit consume a private clipboard image and republish only its
    /// own TIFF bytes, as a native Mac drawing app might.
    pub fn appkit_round_trip(&self) -> Result<(), String> {
        let Self::Private(board) = self else {
            return Err("Expected an isolated pasteboard".into());
        };
        autoreleasepool(|| {
            // SAFETY: The rep and TIFF data are held by the current pool.
            // No use of the global pasteboard is permitted in this path.
            unsafe {
                let rep: Id = msg_send![Class::get("NSBitmapImageRep").unwrap(),imageRepWithPasteboard:**board];
                if rep.is_null() {
                    return Err("AppKit rejected the exported selection".into());
                }
                let tiff: Id = msg_send![rep, TIFFRepresentation];
                if tiff.is_null() {
                    return Err("AppKit failed to produce a TIFF".into());
                }
                let kind = string(TIFF);
                let _: isize = msg_send![**board, clearContents];
                let ok: BOOL = msg_send![**board,setData:tiff forType:kind];
                if ok != YES {
                    return Err("AppKit failed to republish its TIFF".into());
                }
                Ok(())
            }
        })
    }

    fn read<T>(
        &self,
        uti: &CStr,
        decode: impl FnOnce(&[u8]) -> Result<T, String>,
    ) -> Result<Option<T>, String> {
        autoreleasepool(|| {
            let board = self.board()?;
            // SAFETY: NSData is immutable and kept alive by this pool. The
            // decoder must return owned data before its byte slice expires.
            unsafe {
                let kind = string(uti);
                let data: Id = msg_send![board,dataForType:kind];
                if data.is_null() {
                    return Ok(None);
                }
                let n: usize = msg_send![data, length];
                if n == 0 {
                    return decode(&[]).map(Some);
                }
                if n > MAX_BYTES {
                    return Err("Pasteboard data exceeds 64 MiB".into());
                }
                let raw: *const u8 = msg_send![data, bytes];
                if raw.is_null() {
                    return Err("No pasteboard bytes".into());
                }
                decode(slice::from_raw_parts(raw, n)).map(Some)
            }
        })
    }

    fn publish(&self, formats: &[(&CStr, &[u8])]) -> Result<(), String> {
        autoreleasepool(|| {
            let board = self.board()?;
            // SAFETY: The retained pasteboard item copies each representation
            // into an NSData before replacing the previous pasteboard entry.
            unsafe {
                let item: Id = msg_send![Class::get("NSPasteboardItem").unwrap(), new];
                if item.is_null() {
                    return Err("Cannot allocate pasteboard item".into());
                }
                let item = StrongPtr::new(item);
                for &(uti, bytes) in formats {
                    let kind = string(uti);
                    let data: Id = msg_send![Class::get("NSData").unwrap(),dataWithBytes:bytes.as_ptr() length:bytes.len()];
                    let ok: BOOL = msg_send![*item,setData:data forType:kind];
                    if ok != YES {
                        return Err("Cannot prepare pasteboard representation".into());
                    }
                }
                let array: Id = msg_send![Class::get("NSArray").unwrap(),arrayWithObject:*item];
                let _: isize = msg_send![board, clearContents];
                let ok: BOOL = msg_send![board,writeObjects:array];
                if ok == YES {
                    Ok(())
                } else {
                    Err("Cannot publish pasteboard item".into())
                }
            }
        })
    }
}

impl Drop for Clipboard {
    fn drop(&mut self) {
        if let Self::Private(board) = self {
            // SAFETY: This board was uniquely created for the current process.
            unsafe {
                let _: () = msg_send![**board, releaseGlobally];
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn png_and_tiff_preserve_non_square_bitmap_and_channel_order() {
        let mut c = Canvas::new(5, 2);
        for (i, px) in c.pixels.iter_mut().enumerate() {
            *px = 0x021402 + i as u32 * 0x10314;
        }
        let (png, tiff) = encode(&c).unwrap();
        for (bytes, format) in [(png, ImageFormat::Png), (tiff, ImageFormat::Tiff)] {
            let actual = decode(&bytes, format).unwrap();
            assert_eq!((actual.w, actual.h), (c.w, c.h));
            assert_eq!(actual.pixels, c.pixels);
        }
    }

    #[test]
    fn alpha_is_composited_on_white_like_a_paintbrush_import() {
        let image =
            image::RgbaImage::from_raw(3, 1, vec![11, 22, 33, 0, 255, 0, 0, 128, 11, 22, 33, 255])
                .unwrap();
        let mut png = Cursor::new(Vec::new());
        image.write_to(&mut png, ImageFormat::Png).unwrap();
        assert_eq!(
            decode(png.get_ref(), ImageFormat::Png).unwrap().pixels,
            [0xffffff, 0xff7f7f, 0x0b1621]
        );
    }

    #[test]
    fn accepts_bmp_and_jpeg_clipboard_sources() {
        let source = RgbImage::from_pixel(17, 7, image::Rgb([47, 47, 47]));
        for format in [ImageFormat::Bmp, ImageFormat::Jpeg] {
            let mut bytes = Cursor::new(Vec::new());
            source.write_to(&mut bytes, format).unwrap();
            let c = decode(bytes.get_ref(), format).unwrap();
            assert_eq!((c.w, c.h), (17, 7));
            for pixel in c.pixels {
                for channel in &pixel.to_be_bytes()[1..] {
                    assert!(channel.abs_diff(47) <= 1);
                }
            }
        }
    }

    #[test]
    fn unsupported_dimensions_and_invalid_data_are_rejected() {
        assert!(encode(&Canvas::new(0, 0)).is_err());
        let mut c = Canvas::new(2, 2);
        c.pixels.pop();
        assert!(encode(&c).is_err());
        let mut png = Cursor::new(Vec::new());
        RgbImage::new(8193, 1)
            .write_to(&mut png, ImageFormat::Png)
            .unwrap();
        assert!(decode(png.get_ref(), ImageFormat::Png).is_err());
        for &(_, fmt) in FORMATS {
            assert!(decode(b"broken", fmt).is_err());
        }
    }
}
