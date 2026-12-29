//! Same DIB and six little-endian WORDs per frame as GDIBENCH.C.
//! Setup, conversion to display colors and readback are outside the timer.
use plausibleos::gdi::{BLACK, Canvas, Color, PALETTE, Rect, Rop3, vga};
use std::{fs, hint::black_box, io, path::Path};

const WIDTH: i32 = 320;
const HEIGHT: i32 = 200;
const SOURCE_W: i32 = 352;
const SOURCE_H: i32 = 224;

struct Step {
    src: Rect,
    brush: Rect,
    px: i32,
    py: i32,
}

pub struct Workload {
    pixels: Vec<Color>,
    canvas: Canvas,
    steps: Vec<Step>,
    samples: Vec<Color>,
}

impl Workload {
    pub fn load(folder: &Path) -> io::Result<Self> {
        let scene = fs::read(folder.join("SCENE.DIB"))?;
        let plan = fs::read(folder.join("STEPS.BIN"))?;
        let invalid = || io::Error::new(io::ErrorKind::InvalidData, "Invalid VGA benchmark input");
        let stride = (SOURCE_W as usize) / 2;
        if scene.len() != 104 + stride * SOURCE_H as usize
            || plan.is_empty()
            || plan.len() > 1024 * 12
            || plan.len() % 12 != 0
        {
            return Err(invalid());
        }
        let word = |offset| u32::from_le_bytes(scene[offset..offset + 4].try_into().unwrap());
        if word(0) != 40
            || word(4) != SOURCE_W as u32
            || word(8) != SOURCE_H as u32
            || word(12) != 0x0004_0001
            || word(16) != 0
        {
            return Err(invalid());
        }
        let palette: [Color; 16] = std::array::from_fn(|i| vga(word(40 + i * 4)));
        if palette != PALETTE {
            return Err(invalid());
        }
        let mut pixels = Vec::with_capacity((SOURCE_W * SOURCE_H) as usize);
        for row in scene[104..].rchunks_exact(stride) {
            for &pair in row {
                pixels.push(palette[(pair >> 4) as usize]);
                pixels.push(palette[(pair & 15) as usize]);
            }
        }
        let mut steps = Vec::with_capacity(plan.len() / 12);
        for row in plan.chunks_exact(12) {
            let [x, y, left, top, px, py] = std::array::from_fn(|i| {
                i32::from(u16::from_le_bytes([row[i * 2], row[i * 2 + 1]]))
            });
            if x + WIDTH > SOURCE_W
                || y + HEIGHT > SOURCE_H
                || left + 13 > WIDTH
                || top + 11 > HEIGHT
                || px >= WIDTH
                || py >= HEIGHT
            {
                return Err(invalid());
            }
            steps.push(Step {
                src: Rect::new(-x, -y, SOURCE_W, SOURCE_H),
                brush: Rect::new(left, top, 13, 11),
                px,
                py,
            });
        }
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        canvas.clear(BLACK);
        let samples = vec![BLACK; steps.len()];
        Ok(Self {
            pixels,
            canvas,
            steps,
            samples,
        })
    }

    pub fn frames(&self) -> usize {
        self.steps.len()
    }

    #[inline(never)]
    pub fn run(&mut self) {
        for (step, sample) in self.steps.iter().zip(&mut self.samples) {
            assert!(
                self.canvas
                    .bit_blt(step.src, &self.pixels, BLACK, Rop3::SRCCOPY)
            );
            assert!(self.canvas.pat_blt(step.brush, 0xffff00, Rop3::PATCOPY));
            *sample = self.canvas.get_pixel(step.px, step.py).unwrap();
            // The opaque slice keeps the whole intermediate bitmap observable.
            black_box(self.canvas.pixels.as_slice());
        }
        black_box(self.samples.as_slice());
    }

    pub fn save(&self, folder: &Path) -> io::Result<()> {
        let encode = |pixels: &[Color]| -> Vec<u8> {
            pixels
                .iter()
                .map(|p| PALETTE.iter().position(|v| v == p).expect("Non-VGA color") as u8)
                .collect()
        };
        fs::write(folder.join("FRAME.IDX"), encode(&self.canvas.pixels))?;
        fs::write(folder.join("PROBES.IDX"), encode(&self.samples))
    }
}
