//! DRIVERS/DISPLAY/4PLANE/{COLORS,DITHERS}.ASM and VGA/VGA.ASM.
//! The device driver works in red, green, blue, intensity plane order.
//! Keep the integer channel permutation and brush counts, then emit
//! the 64 packed pixels in place of WritePBrush's four bitplanes.

use super::{Color, GRAY, PALETTE, WHITE};

/// ComputeSymmetry. Reduce to R >= G >= B. Keeping the original channel
/// masks with the sorted bytes makes ComputePColor's inverse swaps direct.
fn symmetry(mut rgb: [u8; 3]) -> ([u8; 3], [usize; 3]) {
    let mut mask = [1, 2, 4];
    for (i, j) in [(0, 2), (1, 2), (0, 1)] {
        if rgb[i] < rgb[j] {
            rgb.swap(i, j);
            mask.swap(i, j);
        }
    }
    (rgb, mask)
}

fn channels(rgb: Color) -> ([u8; 3], [usize; 3]) {
    let [_, red, green, blue] = rgb.to_be_bytes();
    symmetry([red, green, blue])
}

/// COLORS.ASM rgb_to_ipc. The largest of the three differences selects
/// a VGA.ASM PMatchTable. Ties in SearchLoop keep the earlier entry.
pub fn nearest_color(rgb: Color) -> Color {
    let ([r, g, b], [red, green, _]) = channels(rgb);
    let (_, axis) = symmetry([r - g, g - b, b]);
    let index = match axis[0] {
        1 | 2 => {
            let ink = if axis[0] == 1 { red } else { red | green };
            match r {
                0..=64 => 0,
                65..=191 => ink,
                _ => ink | 8,
            }
        }
        _ => match r {
            0..=64 => 0,
            65..=160 => 7,
            161..=223 => 8,
            _ => 15,
        },
    };
    PALETTE[index]
}

const INTENSITY: [u8; 16] = [0, 2, 3, 6, 1, 4, 5, 7, 255, 10, 11, 14, 9, 12, 13, 15];
const THRESHOLD: [u8; 64] = [
    0, 32, 8, 40, 2, 34, 10, 42, 48, 16, 56, 24, 50, 18, 58, 26, 12, 44, 4, 36, 14, 46, 6, 38, 60,
    28, 52, 20, 62, 30, 54, 22, 3, 35, 11, 43, 1, 33, 9, 41, 51, 19, 59, 27, 49, 17, 57, 25, 15,
    47, 7, 39, 13, 45, 5, 37, 63, 31, 55, 23, 61, 29, 53, 21,
];

/// DITHERS.ASM ColorDither, for a logical RGB color. Origin at (0,0).
pub fn color_dither(rgb: Color) -> [Color; 64] {
    // ROBJECT.ASM realize_solid recognizes two special light gray brushes.
    if rgb == 0xc0c0c0 {
        return [GRAY; 64];
    }
    if rgb == 0x10e0e0e0 {
        return std::array::from_fn(|i| if (i ^ (i >> 3)) & 1 == 0 { GRAY } else { WHITE });
    }

    let (raw, [red, green, _]) = channels(rgb);
    let yellow = red | green;
    // ComputeSubSpace uses eight-bit values. ComputeTransform uses
    // SHR, ADC, SHR, equivalent to (c + 1) / 4 including c == 255.
    let [x, y, z] = raw.map(u16::from);
    let [r, g, b] = raw.map(|c| ((u16::from(c) + 1) / 4) as u8);
    // TransformTable, PColorMap and MakeColorCntTable. Each tetrahedron
    // gives four non-negative counts adding to 64. Arithmetic below uses
    // the same integer grid as the tables, with the base term expanded.
    let mut counts = if x <= 128 {
        [
            (yellow, 2 * (g - b)),
            (0, 64 - 2 * r),
            (red, 2 * (r - g)),
            (7, 2 * b),
        ]
    } else if x + y <= 256 {
        [
            (yellow, 2 * (g - b)),
            (red, 128 - 2 * (r + g)),
            (red | 8, 2 * r - 64),
            (7, 2 * b),
        ]
    } else if x + z <= 256 {
        [
            (yellow, 128 - 2 * (r + b)),
            (red | 8, r - g),
            (yellow | 8, r + g - 64),
            (7, 2 * b),
        ]
    } else {
        [
            (red | 8, r - g),
            (7, 128 - 2 * r),
            (yellow | 8, g - b),
            (15, r + b - 64),
        ]
    };
    // SortColorCntTable and MakeDitherBitmap. A threshold less than the
    // cumulative count claims the pixel unless a darker ink already did.
    counts.sort_unstable_by_key(|&(index, _)| INTENSITY[index]);
    THRESHOLD.map(|mut value| {
        for (index, count) in counts {
            if value < count {
                return PALETTE[index];
            }
            value -= count;
        }
        unreachable!("VGA dither counts must add to 64")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn solid_vga_colors_survive_both_realizers() {
        for (rgb, device) in [
            0, 0x800000, 0x008000, 0x808000, 0x000080, 0x800080, 0x008080, 0x808080, 0xc0c0c0,
            0xff0000, 0x00ff00, 0xffff00, 0x0000ff, 0xff00ff, 0x00ffff, 0xffffff,
        ]
        .into_iter()
        .zip(PALETTE)
        {
            assert_eq!(nearest_color(rgb), device);
            assert_eq!(color_dither(rgb), [device; 64]);
        }
    }

    #[test]
    fn dither_thresholds_and_axis_permutations() {
        for (ink, mask) in [(1, 0x400000), (2, 0x004000), (4, 0x000040)] {
            for (i, px) in color_dither(mask).into_iter().enumerate() {
                assert_eq!(px, PALETTE[if (i ^ (i >> 3)) & 1 == 0 { 0 } else { ink }]);
            }
        }
        for n in [
            0, 1, 2, 3, 63, 64, 65, 126, 127, 128, 129, 130, 131, 190, 191, 192, 253, 254, 255,
        ] {
            for m in 0..=255 {
                for b in [0, 1, 128, 255] {
                    let p = color_dither((n << 16) | (m << 8) | b);
                    assert!(p.iter().all(|px| PALETTE.contains(px)));
                }
            }
        }
    }
}
