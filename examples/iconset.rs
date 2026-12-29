//! Package PDL's existing monochrome Janus mark at the native Finder scales.
use image::{Rgba, RgbaImage, imageops::FilterType};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = std::path::Path::new("target/PlausibleOS.iconset");
    std::fs::create_dir_all(dir)?;
    let source = image::open("assets/brand/Janus.png")?;
    for scale in [1, 2] {
        for points in [16u32, 32, 128, 256, 512] {
            let n = points * scale;
            let mut out = RgbaImage::new(n, n);
            let radius = n as f32 * 0.185;
            let half = n as f32 * 0.415;
            let size = n as f32;
            for (x, y, p) in out.enumerate_pixels_mut() {
                let d = |t: u32| ((t as f32 + 0.5 - size / 2.).abs() - half + radius).max(0.);
                let a = (radius + 0.5 - d(x).hypot(d(y))).clamp(0., 1.);
                *p = Rgba([7, 7, 7, (a * 255.) as u8]);
            }
            let mark = source
                .crop_imm(78, 73, 270, 398)
                .resize(n * 7 / 10, n * 7 / 10, FilterType::Lanczos3)
                .to_luma8();
            let (mx, my) = ((n - mark.width()) / 2, (n - mark.height()) / 2);
            for (x, y, p) in mark.enumerate_pixels() {
                let shade = p.0[0].max(7);
                out.put_pixel(x + mx, y + my, Rgba([shade, shade, shade, 255]));
            }
            let suffix = if scale == 2 { "@2x" } else { "" };
            out.save(dir.join(format!("icon_{points}x{points}{suffix}.png")))?;
        }
    }
    Ok(())
}
