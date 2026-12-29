//! Translated subset of CORE/GDI/PATBLT.C (PatBlt, SimpleBitBlt,
//! BltOutput) and DRIVERS/DISPLAY/4PLANE/BITBLT.ASM. Each Canvas owns its
//! device storage. The source is a checked slice or the same Canvas. The
//! original brush/bitmap locking and x86 code generation are unnecessary.

use super::{BLACK, Canvas, Color, DARK, GRAY, NAVY, Rect, TEAL, TRANSPARENT, WHITE};

// DRIVERS/DISPLAY/4PLANE/VGA/VGA.ASM, DIMapSeg_color_table (R,G,B,I
// plane order). The Mac stores packed RGB. A screen pixel's four logical
// plane bits and its displayed RGB triple are different representations.
const LOGICAL: [Color; 16] = [
    BLACK, 0x800000, 0x008000, 0x808000, 0x000080, 0x800080, 0x008080, 0x808080, 0xc0c0c0,
    0xff0000, 0x00ff00, 0xffff00, 0x0000ff, 0xff00ff, 0x00ffff, WHITE,
];

pub const PALETTE: [Color; 16] = [
    BLACK, 0xaa0055, 0x00aa55, 0xaaaa55, NAVY, 0xaa55aa, TEAL, DARK, GRAY, 0xff0000, 0x00ff00,
    0xffff00, 0x0000ff, 0xff00ff, 0x00ffff, WHITE,
];

/// Convert logical VGA palette entries to the six-bit DAC colors seen in
/// a lossless Windows 3.1 VGA capture. Leave other RGB values untouched.
pub const fn vga(color: Color) -> Color {
    let mut i = 1;
    while i < 9 {
        if LOGICAL[i] == color {
            return PALETTE[i];
        }
        i += 1;
    }
    color
}

/// High-word index in the Win16 raster operation. Bit (4*P + 2*S + D)
/// gives one output bit for a pattern, source, and destination bit.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Rop3(pub u8);

impl Rop3 {
    pub const BLACKNESS: Self = Self(0x00);
    pub const NOTSRCCOPY: Self = Self(0x33);
    pub const DSTINVERT: Self = Self(0x55);
    pub const PATINVERT: Self = Self(0x5a);
    pub const SRCINVERT: Self = Self(0x66);
    pub const SRCAND: Self = Self(0x88);
    pub const SRCCOPY: Self = Self(0xcc);
    pub const SRCPAINT: Self = Self(0xee);
    pub const PATCOPY: Self = Self(0xf0);
    pub const WHITENESS: Self = Self(0xff);

    /// The driver's parse_10 rejects nonzero reserved bits 24..31.
    pub fn from_win16(code: u32) -> Option<Self> {
        u8::try_from(code >> 16).ok().map(Self)
    }

    pub const fn needs_source(self) -> bool {
        (self.0 ^ (self.0 >> 2)) & 0x33 != 0
    }

    pub const fn needs_pattern(self) -> bool {
        (self.0 ^ (self.0 >> 4)) & 0x0f != 0
    }

    pub const fn needs_destination(self) -> bool {
        (self.0 ^ (self.0 >> 1)) & 0x55 != 0
    }

    /// 4PLANE/ROPDEFS.INC and ROPTABLE.INC encoded 128 operations and
    /// their complements as x86 templates. Evaluate their Boolean functions
    /// in parallel on packed bits. No native instructions are generated.
    fn bits(self, p: u32, s: u32, d: u32) -> u32 {
        match self {
            Self::DSTINVERT => !d,
            Self::SRCAND => s & d,
            Self::SRCPAINT => s | d,
            Self::SRCINVERT => s ^ d,
            Self::PATINVERT => p ^ d,
            Self::NOTSRCCOPY => !s,
            _ => {
                let mut index = self.0;
                let invert = index >= 0x80;
                if invert {
                    index = !index;
                }
                let mut output = 0;
                while index != 0 {
                    let n = index.trailing_zeros();
                    let p_bits = if n & 4 == 0 { !p } else { p };
                    let s_bits = if n & 2 == 0 { !s } else { s };
                    let d_bits = if n & 1 == 0 { !d } else { d };
                    output |= p_bits & s_bits & d_bits;
                    index &= index - 1;
                }
                if invert { !output } else { output }
            }
        }
    }

    pub fn apply(self, pattern: Color, source: Color, dest: Color) -> Color {
        match self {
            Self::PATCOPY => return pattern,
            Self::SRCCOPY => return source,
            Self::BLACKNESS => return BLACK,
            Self::WHITENESS => return WHITE,
            _ => {}
        }
        // An unused operand cannot change the color space of an operation.
        let index = |c, used| {
            if used {
                PALETTE.iter().position(|&v| v == c).map(|i| i as u32)
            } else {
                Some(0)
            }
        };
        if let (Some(p), Some(s), Some(d)) = (
            index(pattern, self.needs_pattern()),
            index(source, self.needs_source()),
            index(dest, self.needs_destination()),
        ) {
            // Windows screen operations combine the plane bits, not RGB
            // bytes. In particular, inverting light gray gives dark gray.
            PALETTE[(self.bits(p, s, d) & 15) as usize]
        } else {
            // Host extension for true-color Paintbrush documents.
            self.bits(pattern, source, dest) & WHITE
        }
    }
}

impl Canvas {
    /// CORE/USER/WINRECT.ASM IFillRect selects a solid brush and calls
    /// PatBlt with PATCOPY. Passing the brush by value avoids DC mutation.
    pub fn fill(&mut self, area: Rect, color: Color) {
        if !area.is_empty() {
            self.pat_blt(area, color, Rop3::PATCOPY);
        }
    }

    pub fn invert(&mut self, area: Rect) {
        self.pat_blt(area, BLACK, Rop3::DSTINVERT);
    }

    /// PatBlt normalizes reversed extents and ignores no-op rectangles.
    /// A pattern-only operation has no source device context.
    pub fn pat_blt(&mut self, area: Rect, pattern: Color, op: Rop3) -> bool {
        if op.needs_source() {
            return false;
        }
        let r = area.ordered().intersect(self.clip);
        for y in r.y..r.bottom() {
            let i = self.index(r.x, y);
            let scan = &mut self.pixels[i..i + r.w as usize];
            match op {
                Rop3::PATCOPY => scan.fill(pattern),
                Rop3::BLACKNESS => scan.fill(BLACK),
                Rop3::WHITENESS => scan.fill(WHITE),
                _ => {
                    for d in scan {
                        *d = op.apply(pattern, BLACK, *d);
                    }
                }
            }
        }
        true
    }

    /// Eight-by-eight Win16 pattern brush. 4PLANE realizes and rotates
    /// four plane masks. Addressing the packed brush relative to the DC
    /// origin gives the same phase even if only a strip survives clipping.
    pub fn pattern_blt(
        &mut self,
        area: Rect,
        pattern: &[Color; 64],
        origin: (i32, i32),
        op: Rop3,
    ) -> bool {
        if op.needs_source() {
            return false;
        }
        if !op.needs_pattern() {
            return self.pat_blt(area, BLACK, op);
        }
        let r = area.ordered().intersect(self.clip);
        let left = (r.x.wrapping_sub(origin.0) & 7) as usize;
        for y in r.y..r.bottom() {
            let row = (y.wrapping_sub(origin.1) & 7) as usize * 8;
            let i = self.index(r.x, y);
            for (dx, d) in self.pixels[i..i + r.w as usize].iter_mut().enumerate() {
                *d = op.apply(pattern[row + ((left + dx) & 7)], BLACK, *d);
            }
        }
        true
    }

    /// One complete tightly packed source bitmap. In place of a Win16
    /// AND mask, our host's reserved transparent color preserves D.
    pub fn blit(&mut self, x: i32, y: i32, w: i32, h: i32, pixels: &[Color]) {
        if w > 0 && h > 0 {
            self.bit_blt(Rect::new(x, y, w, h), pixels, BLACK, Rop3::SRCCOPY);
        }
    }

    pub fn bit_blt(&mut self, area: Rect, pixels: &[Color], pattern: Color, op: Rop3) -> bool {
        if !op.needs_source() {
            return self.pat_blt(area, pattern, op);
        }
        let dst = area.ordered();
        if pixels.len() < dst.w as usize * dst.h as usize {
            return false;
        }
        let r = dst.intersect(self.clip);
        if r.is_empty() {
            return true;
        }
        // BltOutput: cropping the destination shifts the source origin by
        // exactly the same amount, without changing the source scan pitch.
        let sx = (r.x - dst.x) as usize;
        let sy = (r.y - dst.y) as usize;
        for row in 0..r.h {
            let source = (row as usize + sy) * dst.w as usize + sx;
            let start = self.index(r.x, r.y + row);
            let scan = &mut self.pixels[start..start + r.w as usize];
            let src = &pixels[source..source + scan.len()];
            // A copy needs neither a destination read nor an ROP lookup for
            // an opaque scan. Only masked scans preserve individual pixels.
            if op == Rop3::SRCCOPY {
                if src.contains(&TRANSPARENT) {
                    for (d, &s) in scan.iter_mut().zip(src) {
                        *d = if s == TRANSPARENT { *d } else { s };
                    }
                } else {
                    scan.copy_from_slice(src);
                }
                continue;
            }
            for (d, &s) in scan.iter_mut().zip(src) {
                if s != TRANSPARENT {
                    *d = op.apply(pattern, s, *d);
                }
            }
        }
        true
    }

    /// The self-copy branch of SimpleBitBlt. WALKDOWN is cleared for an
    /// overlapping downward move. Rust's copy_within handles WALKRIGHT.
    pub fn copy_within(&mut self, src: Rect, x: i32, y: i32) {
        let src = src.ordered();
        let valid = src.intersect(Rect::new(0, 0, self.w, self.h));
        if valid.is_empty() {
            return;
        }
        let dst = Rect::new(
            x.saturating_add(valid.x - src.x),
            y.saturating_add(valid.y - src.y),
            valid.w,
            valid.h,
        )
        .intersect(self.clip);
        if dst.is_empty() {
            return;
        }
        let sx = src.x + (dst.x - x);
        let sy = src.y + (dst.y - y);
        for row in 0..dst.h {
            let offset = if sy < dst.y { dst.h - 1 - row } else { row };
            let from = self.index(sx, sy + offset);
            let to = self.index(dst.x, dst.y + offset);
            self.pixels.copy_within(from..from + dst.w as usize, to);
        }
    }
}
