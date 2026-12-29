//! The Linux live session presents the original VGA desktop through fbdev.
use crate::{
    api::{HostAction, Input, Key, Mods, Mouse, PrivacyCommand, PrivacyKind},
    desktop::Desktop,
    gdi::Canvas,
    pointer,
};
use std::{
    collections::VecDeque,
    fs::{self, File, OpenOptions},
    io::{self, BufRead, BufReader, Read, Seek, SeekFrom, Write},
    net::Shutdown,
    os::{
        fd::AsRawFd,
        unix::{
            fs::{FileExt, OpenOptionsExt},
            net::UnixStream,
        },
    },
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};

// A disabled virtual COM port can make stderr unwritable. Logging must
// never panic after we have successfully painted the first frame.
macro_rules! live_log {
    ($($arg:tt)*) => {{
        let _ = writeln!(io::stderr().lock(), $($arg)*);
    }};
}

const DESKTOP_W: usize = 640;
const DESKTOP_H: usize = 480;
const FBIOGET_VSCREENINFO: libc::Ioctl = 0x4600;
const FBIOGET_FSCREENINFO: libc::Ioctl = 0x4602;

// Linux UAPI's fixed screen structure contains native alignment and longs.
#[repr(C)]
#[derive(Default)]
struct Fixed {
    id: [u8; 16],
    smem_start: libc::c_ulong,
    smem_len: u32,
    kind: u32,
    aux: u32,
    visual: u32,
    xpanstep: u16,
    ypanstep: u16,
    ywrapstep: u16,
    line_length: u32,
    mmio_start: libc::c_ulong,
    mmio_len: u32,
    accel: u32,
    capabilities: u16,
    reserved: [u16; 2],
}

#[derive(Clone, Copy)]
struct Channel {
    shift: u32,
    max: u32,
}

impl Channel {
    fn new(parts: &[u32], depth: u32) -> io::Result<Self> {
        let [shift, bits, reverse] = [parts[0], parts[1], parts[2]];
        if bits > 16 || reverse != 0 || shift >= depth || bits > depth - shift {
            return Err(io::Error::other("unsupported framebuffer color channels"));
        }
        Ok(Self {
            shift,
            max: (1 << bits) - 1,
        })
    }

    fn pack(self, byte: u32) -> u32 {
        ((byte * self.max + 127) / 255) << self.shift
    }

    fn mask(self) -> u32 {
        self.max << self.shift
    }
}

#[derive(Debug, Clone, Copy)]
struct Fit {
    x: usize,
    y: usize,
    w: usize,
    h: usize,
}

impl Fit {
    fn new(w: usize, h: usize) -> Self {
        // Fit the entire display while preserving the 4:3 VGA aspect.
        // Integer-only scaling left a tiny 640x480 island on 1024x768 VMs.
        let (dw, dh) = if w * DESKTOP_H < h * DESKTOP_W {
            (w, (w * DESKTOP_H / DESKTOP_W).max(1))
        } else {
            ((h * DESKTOP_W / DESKTOP_H).max(1), h)
        };
        Self {
            x: (w - dw) / 2,
            y: (h - dh) / 2,
            w: dw,
            h: dh,
        }
    }

    fn point(self, px: i32, py: i32) -> (i32, i32) {
        let point = |p: i32, start: usize, extent: usize, logical: usize| {
            let p = p.clamp(start as i32, (start + extent - 1) as i32);
            ((p as usize - start) * logical / extent) as i32
        };
        (
            point(px, self.x, self.w, DESKTOP_W),
            point(py, self.y, self.h, DESKTOP_H),
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FrameTransport {
    Positional,
    Seek,
    Map,
}

// Some fbdev implementations do not support positional writes or return a
// partial write. Keep a validated, shared mapping as the final fallback.
struct FrameMapping {
    ptr: std::ptr::NonNull<u8>,
    len: usize,
}
impl FrameMapping {
    fn new(file: &File, len: usize) -> io::Result<Self> {
        // SAFETY: len covers only the validated visible framebuffer and is
        // bounded by smem_len; this never maps the driver's MMIO region.
        let ptr = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                len,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                file.as_raw_fd(),
                0,
            )
        };
        if ptr == libc::MAP_FAILED {
            return Err(io::Error::last_os_error());
        }
        let Some(ptr) = std::ptr::NonNull::new(ptr.cast::<u8>()) else {
            unsafe {
                libc::munmap(ptr, len);
            }
            return Err(io::Error::other("framebuffer mapped at null"));
        };
        Ok(Self { ptr, len })
    }
    fn write_at(&mut self, offset: usize, data: &[u8]) -> io::Result<()> {
        if offset
            .checked_add(data.len())
            .is_none_or(|end| end > self.len)
        {
            return Err(io::Error::other("framebuffer mapping bounds"));
        }
        // SAFETY: the mapping is live, this row lies inside it, and the
        // source is our disjoint software frame buffer.
        unsafe {
            std::ptr::copy_nonoverlapping(data.as_ptr(), self.ptr.as_ptr().add(offset), data.len());
        }
        Ok(())
    }
}
impl Drop for FrameMapping {
    fn drop(&mut self) {
        unsafe {
            libc::munmap(self.ptr.as_ptr().cast(), self.len);
        }
    }
}

struct Display {
    file: File,
    transport: FrameTransport,
    mapping: Option<FrameMapping>,
    map_len: usize,
    fit: Fit,
    bytes: usize,
    stride: usize,
    width: usize,
    height: usize,
    x_off: usize,
    y_off: usize,
    colors: [Channel; 4],
    frame: Vec<u8>,
}

impl Display {
    fn open() -> io::Result<Self> {
        let file = OpenOptions::new().read(true).write(true).open("/dev/fb0")?;
        let mut fixed = Fixed::default();
        // fb_var_screeninfo consists of exactly 40 consecutive kernel u32s.
        let mut v = [0_u32; 40];
        // SAFETY: The buffers are writable, initialized, and match the exact
        // repr(C) fixed screen and 160-byte variable screen UAPI layouts.
        if unsafe { libc::ioctl(file.as_raw_fd(), FBIOGET_FSCREENINFO, &mut fixed) } < 0
            || unsafe { libc::ioctl(file.as_raw_fd(), FBIOGET_VSCREENINFO, v.as_mut_ptr()) } < 0
        {
            return Err(io::Error::last_os_error());
        }
        let (w, h, bytes) = (v[0] as usize, v[1] as usize, (v[6] / 8) as usize);
        if w == 0
            || h == 0
            || w > 8192
            || h > 8192
            || !matches!(v[6], 16 | 24 | 32)
            || fixed.kind != 0
            || fixed.visual != 2
            || v[7] != 0
            || v[20] != 0
        {
            return Err(io::Error::other("fb0 must use a packed RGB framebuffer"));
        }
        let stride = fixed.line_length as usize;
        let (x_off, y_off) = (v[4] as usize, v[5] as usize);
        let end = (y_off as u64 + h as u64 - 1) * stride as u64
            + (x_off as u64 + w as u64) * bytes as u64;
        if (x_off as u64 + w as u64) * bytes as u64 > stride as u64
            || end > u64::from(fixed.smem_len)
            || stride.checked_mul(h).is_none_or(|n| n > 128 * 1024 * 1024)
        {
            return Err(io::Error::other(
                "fb0 viewport does not fit its video memory",
            ));
        }
        let colors = [
            Channel::new(&v[8..11], v[6])?,
            Channel::new(&v[11..14], v[6])?,
            Channel::new(&v[14..17], v[6])?,
            if v[18] == 0 {
                Channel { shift: 0, max: 0 }
            } else {
                Channel::new(&v[17..20], v[6])?
            },
        ];
        let mut all = 0;
        for (i, c) in colors.iter().enumerate() {
            let mask = c.mask();
            if (i < 3 && mask == 0) || all & mask != 0 {
                return Err(io::Error::other("fb0 has invalid RGB masks"));
            }
            all |= mask;
        }
        // Only use a direct framebuffer mapping when the physical aperture
        // is page-aligned. Linux fbdev may expose an unaligned physical base.
        let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
        let map_len = if page > 0
            && fixed.smem_start % page as libc::c_ulong == 0
            && end <= 128 * 1024 * 1024
        {
            end as usize
        } else {
            0
        };
        let name = fs::read_to_string("/sys/class/graphics/fb0/name").unwrap_or_default();
        live_log!(
            "PlausibleOS: fb0 {} {w}x{h} {}bpp stride={stride} offset={x_off},{y_off} memory={}",
            name.trim(),
            v[6],
            fixed.smem_len
        );
        Ok(Self {
            file,
            transport: FrameTransport::Positional,
            mapping: None,
            map_len,
            fit: Fit::new(w, h),
            bytes,
            stride,
            width: w,
            height: h,
            x_off,
            y_off,
            colors,
            frame: vec![0; stride * h],
        })
    }

    fn show(&mut self, frame: &Canvas, cursor: Option<pointer::Patch>) -> io::Result<()> {
        let Fit { x, y, w, h } = self.fit;
        let [r, g, b, a] = self.colors;
        let alpha = a.mask();
        for j in 0..h {
            let src_y = j * DESKTOP_H / h;
            let dest = (y + j) * self.stride + x * self.bytes;
            for (i, pixel) in self.frame[dest..dest + w * self.bytes]
                .chunks_exact_mut(self.bytes)
                .enumerate()
            {
                let src_x = i * DESKTOP_W / w;
                let source = if let Some(c) = cursor.as_ref()
                    && c.rect.contains(src_x as i32, src_y as i32)
                {
                    c.pixels[(src_y - c.rect.y as usize) * c.rect.w as usize + src_x
                        - c.rect.x as usize]
                } else {
                    frame.pixels[src_y * DESKTOP_W + src_x]
                };
                let packed = r.pack((source >> 16) & 255)
                    | g.pack((source >> 8) & 255)
                    | b.pack(source & 255)
                    | alpha;
                pixel.copy_from_slice(&packed.to_le_bytes()[..self.bytes]);
            }
        }
        self.flush()
    }

    fn flush(&mut self) -> io::Result<()> {
        let first = self.y_off * self.stride + self.x_off * self.bytes;
        let row_bytes = self.width * self.bytes;
        // Slice only visible bytes; some drivers have padding or a panned
        // viewport. Transfer a contiguous frame only when it is truly packed.
        let packed = self.x_off == 0 && row_bytes == self.stride;
        let attempt = |transport, file: &mut File, mapping: &mut Option<FrameMapping>| {
            if transport == FrameTransport::Map && mapping.is_none() {
                if self.map_len == 0 {
                    return Err(io::Error::other("framebuffer cannot be mapped safely"));
                }
                *mapping = Some(FrameMapping::new(file, self.map_len)?);
            }
            let mut write = |offset: usize, bytes: &[u8]| match transport {
                FrameTransport::Positional => file.write_all_at(bytes, offset as u64),
                FrameTransport::Seek => {
                    file.seek(SeekFrom::Start(offset as u64))?;
                    file.write_all(bytes)
                }
                FrameTransport::Map => mapping.as_mut().unwrap().write_at(offset, bytes),
            };
            if packed {
                write(first, &self.frame)
            } else {
                for (j, row) in self.frame.chunks_exact(self.stride).enumerate() {
                    write(first + j * self.stride, &row[..row_bytes])?;
                }
                Ok(())
            }
        };
        match attempt(self.transport, &mut self.file, &mut self.mapping) {
            Ok(()) => return Ok(()),
            Err(error) if self.transport != FrameTransport::Positional => return Err(error),
            Err(error) => live_log!("PlausibleOS: positional framebuffer write failed: {error}"),
        }
        // Restart a partial transfer from the same visible offset, not the
        // driver's possibly advanced file cursor. Remember the working path.
        for transport in [FrameTransport::Seek, FrameTransport::Map] {
            match attempt(transport, &mut self.file, &mut self.mapping) {
                Ok(()) => {
                    self.transport = transport;
                    live_log!("PlausibleOS: using {transport:?} framebuffer transfer");
                    return Ok(());
                }
                Err(error) => {
                    live_log!("PlausibleOS: {transport:?} framebuffer transfer failed: {error}")
                }
            }
        }
        Err(io::Error::other("all framebuffer transfers failed"))
    }
}

#[derive(Clone, Copy, Debug)]
struct AbsAxis {
    min: i32,
    max: i32,
}

impl AbsAxis {
    fn read(file: &File, axis: u16) -> Option<Self> {
        // EVIOCGABS(axis) reads the six i32 fields of Linux input_absinfo.
        let mut info = [0i32; 6];
        let request = 0x80184540_u32 + u32::from(axis);
        // SAFETY: the ioctl writes exactly 24 bytes into our initialized array.
        if unsafe { libc::ioctl(file.as_raw_fd(), request as libc::Ioctl, info.as_mut_ptr()) } < 0
            || info[1] >= info[2]
        {
            return None;
        }
        Some(Self {
            min: info[1],
            max: info[2],
        })
    }
    fn pixel(self, value: i32, extent: usize) -> i32 {
        let range = i64::from(self.max) - i64::from(self.min);
        let value = (i64::from(value) - i64::from(self.min)).clamp(0, range);
        (value * extent.saturating_sub(1) as i64 / range) as i32
    }
}

struct Device {
    path: PathBuf,
    file: File,
    dropping: bool,
    axes: Option<[AbsAxis; 2]>,
}

fn devices(current: &mut Vec<Device>) {
    let grab = std::env::var_os("PLAUSIBLE_LIVE_GRAB_INPUT").is_some_and(|value| value == "1");
    let Ok(entries) = fs::read_dir("/dev/input") else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if !name
            .strip_prefix("event")
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
            || current.iter().any(|d| d.path == path)
        {
            continue;
        }
        if let Ok(file) = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(&path)
        {
            // Read key capabilities to distinguish mouse/tablet axes from
            // unrelated joysticks or sensors. VirtualBox's USB tablet uses
            // ABS_X/ABS_Y rather than REL_X/REL_Y.
            let mut key_bits = [0_u8; 96];
            let fd = file.as_raw_fd();
            let has = |bits: &[u8], code: usize| bits[code / 8] & (1 << (code % 8)) != 0;
            let known =
                unsafe { libc::ioctl(fd, 0x80604521_u32 as libc::Ioctl, key_bits.as_mut_ptr()) }
                    >= 0;
            let pointer = known && has(&key_bits, 272);
            let keyboard = known && has(&key_bits, 30) && has(&key_bits, 44);
            let axes = if pointer {
                AbsAxis::read(&file, 0)
                    .zip(AbsAxis::read(&file, 1))
                    .map(|(x, y)| [x, y])
            } else {
                None
            };
            if grab && (pointer || keyboard) {
                // Closing the file (including after a crash) releases the grab.
                unsafe { libc::ioctl(fd, 0x40044590 as libc::Ioctl, 1_usize) };
            }
            current.push(Device {
                path,
                file,
                dropping: false,
                axes,
            });
        }
    }
}

fn key(code: u16) -> Option<(Key, Option<(char, char)>)> {
    let pair: Option<(&[u8], &[u8], u16)> = match code {
        2..=11 => Some((b"1234567890", b"!@#$%^&*()", code - 2)),
        12..=13 => Some((b"-=", b"_+", code - 12)),
        16..=27 => Some((b"qwertyuiop[]", b"QWERTYUIOP{}", code - 16)),
        30..=41 => Some((b"asdfghjkl;'\x60", b"ASDFGHJKL:\"~", code - 30)),
        43..=53 => Some((b"\\zxcvbnm,./", b"|ZXCVBNM<>?", code - 43)),
        _ => None,
    };
    if let Some((base, shifted, n)) = pair {
        let (base, shifted) = (
            char::from(base[n as usize]),
            char::from(shifted[n as usize]),
        );
        return Some((Key::Char(base), Some((base, shifted))));
    }
    Some((
        match code {
            1 => Key::Escape,
            14 => Key::Backspace,
            15 => Key::Tab,
            28 | 96 => Key::Enter,
            57 => return Some((Key::Space, Some((' ', ' ')))),
            59..=68 => Key::F((code - 58) as u8),
            87..=88 => Key::F((code - 76) as u8),
            102 => Key::Home,
            103 => Key::Up,
            104 => Key::PageUp,
            105 => Key::Left,
            106 => Key::Right,
            107 => Key::End,
            108 => Key::Down,
            109 => Key::PageDown,
            110 => Key::Insert,
            111 => Key::Delete,
            _ => return None,
        },
        None,
    ))
}

struct Session {
    desktop: Desktop,
    pos: (i32, i32),
    buttons: [bool; 3],
    mods: [bool; 8],
    caps: bool,
    text: Option<String>,
    bitmap: Option<Canvas>,
    dirty: bool,
    quit: bool,
    privacy_request: Option<PrivacyKind>,
}

impl Session {
    fn post(&mut self, input: Input) {
        self.dirty |= !matches!(input, Input::Tick(_));
        let mut todo = VecDeque::from(self.desktop.event(input));
        while let Some(action) = todo.pop_front() {
            let reply = match action {
                HostAction::PrivacyBrowser(network) => {
                    self.privacy_request.get_or_insert(network);
                    None
                }
                HostAction::PrivacyRouter(network, command) => {
                    if let Err(error) = privacy_router(network, command) {
                        self.desktop.privacy_error(error);
                    }
                    self.dirty = true;
                    None
                }
                HostAction::Quit => {
                    self.quit = true;
                    return;
                }
                HostAction::Redraw => {
                    self.dirty = true;
                    None
                }
                HostAction::SetClipboard(text) => {
                    self.text = Some(text);
                    None
                }
                HostAction::SetClipboardBitmap(bitmap) => {
                    self.bitmap = Some(bitmap);
                    None
                }
                HostAction::GetClipboard => {
                    if let Some(text) = self.text.clone() {
                        Some(Input::Paste(text))
                    } else {
                        None
                    }
                }
                HostAction::GetClipboardBitmap => {
                    if let Some(bitmap) = self.bitmap.clone() {
                        Some(Input::PasteBitmap(bitmap))
                    } else {
                        None
                    }
                }
                HostAction::Open(_) | HostAction::Folder => Some(Input::Opened(None)),
                HostAction::Save(..) => Some(Input::Saved(None)),
                HostAction::Print(_) | HostAction::PrintSetup => {
                    self.desktop
                        .print_error("Printing is unavailable in the live session.".into());
                    self.dirty = true;
                    None
                }
                HostAction::Browse(_) | HostAction::Beep => None,
            };
            if let Some(reply) = reply {
                todo.extend(self.desktop.event(reply));
                self.dirty = true;
            }
        }
    }

    fn event(
        &mut self,
        kind: u16,
        code: u16,
        value: i32,
        display: &Display,
        axes: Option<[AbsAxis; 2]>,
    ) {
        if kind == 1 {
            if let Some(index) = [42, 54, 29, 97, 56, 100, 125, 126]
                .iter()
                .position(|&k| code == k)
            {
                self.mods[index] = value != 0;
                return;
            }
            if code == 58 {
                if value == 1 {
                    self.caps = !self.caps;
                }
                return;
            }
        }
        let mods = Mods {
            shift: self.mods[0] || self.mods[1],
            ctrl: self.mods[2] || self.mods[3],
            alt: self.mods[4] || self.mods[5],
            cmd: self.mods[6] || self.mods[7],
        };
        let (x, y) = display.fit.point(self.pos.0, self.pos.1);
        match (kind, code) {
            (2, 0 | 1) => {
                let (w, h) = (display.width as i32, display.height as i32);
                if code == 0 {
                    self.pos.0 = self.pos.0.saturating_add(value).clamp(0, w - 1);
                } else {
                    self.pos.1 = self.pos.1.saturating_add(value).clamp(0, h - 1);
                }
                let (nx, ny) = display.fit.point(self.pos.0, self.pos.1);
                if (nx, ny) != (x, y) {
                    self.post(Input::Move(nx, ny, mods));
                }
            }
            (3, 0 | 1) if axes.is_some() => {
                let [ax, ay] = axes.unwrap();
                if code == 0 {
                    self.pos.0 = ax.pixel(value, display.width);
                } else {
                    self.pos.1 = ay.pixel(value, display.height);
                }
                let (nx, ny) = display.fit.point(self.pos.0, self.pos.1);
                if (nx, ny) != (x, y) {
                    self.post(Input::Move(nx, ny, mods));
                }
            }
            (2, 6) => self.post(Input::Scroll(x, y, value, 0, mods)),
            (2, 8) => self.post(Input::Scroll(x, y, 0, value, mods)),
            (1, 272..=274) if matches!(value, 0 | 1) => {
                let button = usize::from(code - 272);
                self.buttons[button] = value == 1;
                let button = [Mouse::Left, Mouse::Right, Mouse::Middle][button];
                self.post(if value == 1 {
                    Input::Down(x, y, button, mods)
                } else {
                    Input::Up(x, y, button, mods)
                });
            }
            (1, 1) if value == 1 && mods.ctrl && mods.alt => self.post(Input::Quit),
            (1, _) if matches!(value, 0..=2) => {
                if let Some((key, chars)) = key(code) {
                    if value == 0 {
                        self.post(Input::KeyUp(key, mods));
                    } else {
                        self.post(Input::Key(key, mods));
                        if !mods.shortcut()
                            && !mods.alt
                            && let Some((base, shifted)) = chars
                        {
                            let shift = mods.shift ^ (self.caps && base.is_ascii_alphabetic());
                            self.post(Input::Text((if shift { shifted } else { base }).into()));
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn reset_input(&mut self, fit: Fit) {
        let (x, y) = fit.point(self.pos.0, self.pos.1);
        for (i, button) in [Mouse::Left, Mouse::Right, Mouse::Middle]
            .into_iter()
            .enumerate()
        {
            if self.buttons[i] {
                self.post(Input::Up(x, y, button, Mods::default()));
            }
        }
        self.buttons = [false; 3];
        self.mods = [false; 8];
        self.post(Input::Blur);
    }
}

const VT: &str = "/sys/class/tty/tty0/active";

fn live_vt() -> Option<bool> {
    fs::read_to_string(VT).ok().map(|tty| tty.trim() == "tty1")
}

fn root_peer(path: &str) -> io::Result<UnixStream> {
    let stream = UnixStream::connect(path)?;
    // The server checks the client UID; verify root ownership of the actual
    // peer as well before sending a request, regardless of pathname metadata.
    let mut cred = libc::ucred {
        pid: 0,
        uid: u32::MAX,
        gid: u32::MAX,
    };
    let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    // SAFETY: SO_PEERCRED fills exactly one ucred and a socklen_t.
    if unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&mut cred as *mut libc::ucred).cast(),
            &mut len,
        )
    } != 0
        || len as usize != std::mem::size_of::<libc::ucred>()
        || cred.uid != 0
    {
        return Err(io::Error::other("privacy service is not owned by root"));
    }
    Ok(stream)
}

fn privacy_router(network: PrivacyKind, command: PrivacyCommand) -> Result<(), String> {
    use PrivacyCommand::*;
    use PrivacyKind::*;
    const DEADLINE: Duration = Duration::from_millis(150);
    let message = match (network, command) {
        (Tor, Start) => b"start tor\n".as_slice(),
        (Tor, Stop) => b"stop tor\n",
        (Tor, Restart) => b"restart tor\n",
        (I2p, Start) => b"start i2p\n",
        (I2p, Stop) => b"stop i2p\n",
        (I2p, Restart) => b"restart i2p\n",
        (I2p, Reseed) => b"reseed i2p\n",
        (Tor, Reseed) => return Err("Reseed is available only for I2P.".into()),
    };
    let unavailable = || "The router control service is unavailable.".to_owned();
    let uncertain =
        || "No router control reply. Check the service status before trying again.".to_owned();
    let mut stream =
        root_peer("/run/plausible-privacy/router-control.sock").map_err(|_| unavailable())?;
    stream
        .set_read_timeout(Some(DEADLINE))
        .map_err(|_| unavailable())?;
    stream
        .set_write_timeout(Some(DEADLINE))
        .map_err(|_| unavailable())?;
    stream.write_all(message).map_err(|_| uncertain())?;
    stream.shutdown(Shutdown::Write).map_err(|_| uncertain())?;
    let mut line = Vec::new();
    BufReader::new(stream.take(16))
        .read_until(b'\n', &mut line)
        .map_err(|_| uncertain())?;
    match line.as_slice() {
        b"queued\n" => Ok(()),
        b"denied\n" => Err("The router control service denied the request.".into()),
        _ => Err(uncertain()),
    }
}

fn privacy_browser(network: PrivacyKind) -> Result<(), String> {
    if live_vt() != Some(true) {
        return Err("The live console is not ready to hand off the display.".into());
    }
    let unavailable =
        || "The private browser service is not available. No other browser was opened.".to_owned();
    let mut stream =
        root_peer("/run/plausible-privacy/browser-request").map_err(|_| unavailable())?;
    stream
        .set_read_timeout(Some(Duration::from_secs(15)))
        .map_err(|_| unavailable())?;
    stream
        .set_write_timeout(Some(Duration::from_secs(1)))
        .map_err(|_| unavailable())?;
    stream
        .write_all(network.broker_message())
        .map_err(|_| unavailable())?;
    stream
        .shutdown(Shutdown::Write)
        .map_err(|_| unavailable())?;
    let mut line = Vec::new();
    BufReader::new(stream.take(32))
        .read_until(b'\n', &mut line)
        .map_err(|_| unavailable())?;
    match line.as_slice() {
        b"OK\n" => Ok(()),
        b"ERR busy\n" => Err("A private browser is already open.".into()),
        b"ERR launch\n" => {
            Err("The private browser could not start. No other browser was opened.".into())
        }
        _ => Err(unavailable()),
    }
}

pub fn run() -> Result<(), String> {
    let mut display = Display::open().map_err(|e| format!("live display /dev/fb0: {e}"))?;
    let classic = fs::read_to_string("/proc/cmdline").is_ok_and(|line| {
        line.split_whitespace()
            .any(|arg| arg == "plausible.classic=1")
    });
    if !classic {
        crate::control::use_brand();
    }
    let mut session = Session {
        desktop: Desktop::live(DESKTOP_W as i32, DESKTOP_H as i32),
        pos: (display.width as i32 / 2, display.height as i32 / 2),
        buttons: [false; 3],
        mods: [false; 8],
        caps: false,
        text: None,
        bitmap: None,
        dirty: true,
        quit: false,
        privacy_request: None,
    };
    let mut input = Vec::new();
    let start = Instant::now();
    let mut scan_at = start;
    let mut announced = false;
    let mut display_suspended = false;
    let mut display_retry_at = start;
    let mut display_failures = 0u32;
    // Linux input_event starts with native timeval, then type, code and value.
    const HEADER: usize = std::mem::size_of::<libc::timeval>();
    let mut data = [0_u8; HEADER + 8];
    while !session.quit {
        let now = Instant::now();
        if live_vt() == Some(false) {
            if !display_suspended {
                input.clear();
                session.reset_input(display.fit);
                display_suspended = true;
            }
            thread::sleep(Duration::from_millis(60));
            continue;
        }
        if display_suspended {
            if now < display_retry_at {
                thread::sleep(Duration::from_millis(60));
                continue;
            }
            match Display::open() {
                Ok(next) => display = next,
                Err(error) => {
                    if display_failures == 0 || display_failures % 8 == 0 {
                        live_log!("PlausibleOS: framebuffer reopen pending: {error}");
                    }
                    display_failures = display_failures.saturating_add(1);
                    display_retry_at = now + Duration::from_secs(1);
                    continue;
                }
            }
            session.pos.0 = session.pos.0.clamp(0, display.width as i32 - 1);
            session.pos.1 = session.pos.1.clamp(0, display.height as i32 - 1);
            session.dirty = true;
            scan_at = now;
            display_suspended = false;
        }
        if now >= scan_at {
            devices(&mut input);
            scan_at = now + Duration::from_secs(1);
        }
        input.retain_mut(|device| {
            // Keep the frame loop responsive under high-rate mouse input.
            for _ in 0..256 {
                match device.file.read(&mut data) {
                    Ok(n) if n == data.len() => {
                        let d = &data[HEADER..];
                        let kind = u16::from_ne_bytes([d[0], d[1]]);
                        let code = u16::from_ne_bytes([d[2], d[3]]);
                        let value = i32::from_ne_bytes([d[4], d[5], d[6], d[7]]);
                        match (kind, code) {
                            (0, 3) => {
                                session.reset_input(display.fit);
                                device.dropping = true;
                            }
                            (0, 0) => device.dropping = false,
                            _ if !device.dropping => {
                                session.event(kind, code, value, &display, device.axes)
                            }
                            _ => {}
                        }
                    }
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => return true,
                    _ => {
                        session.reset_input(display.fit);
                        return false;
                    }
                }
            }
            true
        });
        session.post(Input::Tick(start.elapsed().as_millis() as u64));
        if let Some(network) = session.privacy_request.take() {
            // Closing evdev handles releases every grab before X starts.
            // Nothing is drawn until the broker has replied and tty1 returns.
            input.clear();
            session.reset_input(display.fit);
            display_suspended = true;
            if let Err(error) = privacy_browser(network) {
                session.desktop.privacy_error(error);
            }
            continue;
        }
        if session.dirty && !session.quit && live_vt() != Some(false) {
            let (x, y) = display.fit.point(session.pos.0, session.pos.1);
            let cursor = session.desktop.cursor(x, y);
            let frame = session.desktop.render();
            if let Err(error) = display.show(frame, pointer::overlay(frame, x, y, cursor)) {
                // Survive a transient driver or VT failure without resetting
                // windows, entered text or the user's desktop session.
                display_failures = display_failures.saturating_add(1);
                live_log!(
                    "PlausibleOS: framebuffer transfer failed ({display_failures}): {error}; reopening"
                );
                input.clear();
                session.reset_input(display.fit);
                display_suspended = true;
                display_retry_at = now + Duration::from_secs(1);
                continue;
            }
            if display_failures != 0 {
                live_log!("PlausibleOS: framebuffer recovered");
                display_failures = 0;
            }
            session.dirty = false;
            if !announced {
                live_log!("PlausibleOS live desktop ready");
                announced = true;
            }
        }
        thread::sleep(Duration::from_millis(16));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maximal_aspect_scaling_and_pointer_mapping() {
        let fit = Fit::new(1440, 1000);
        assert_eq!((fit.x, fit.y, fit.w, fit.h), (53, 0, 1333, 1000));
        assert_eq!(fit.point(720, 500), (320, 240));
        assert_eq!(fit.point(9999, -1), (639, 0));
        let vm = Fit::new(1024, 768);
        assert_eq!((vm.x, vm.y, vm.w, vm.h), (0, 0, 1024, 768));
        assert_eq!(vm.point(512, 384), (320, 240));
        let small = Fit::new(320, 240);
        assert_eq!(small.point(160, 120), (320, 240));
    }

    #[test]
    fn absolute_pointer_handles_virtual_tablet_ranges_and_edges() {
        let axis = AbsAxis { min: 0, max: 32767 };
        assert_eq!(axis.pixel(0, 1024), 0);
        assert_eq!(axis.pixel(32767, 1024), 1023);
        assert_eq!(axis.pixel(16384, 1024), 511);
        let signed = AbsAxis {
            min: i32::MIN,
            max: i32::MAX,
        };
        assert_eq!(signed.pixel(i32::MAX, 768), 767);
        assert_eq!(signed.pixel(i32::MIN, 768), 0);
        assert_eq!(axis.pixel(-1, 640), 0);
        assert_eq!(axis.pixel(65535, 640), 639);
    }

    #[test]
    fn framebuffer_rgb565_rounds_channels_and_keys_keep_shifted_text() {
        assert_eq!(Channel::new(&[11, 5, 0], 16).unwrap().pack(255), 0xf800);
        assert_eq!(Channel::new(&[5, 6, 0], 16).unwrap().pack(0), 0);
        assert!(Channel::new(&[13, 5, 0], 16).is_err());
        assert_eq!(key(30), Some((Key::Char('a'), Some(('a', 'A')))));
        assert_eq!(key(41), Some((Key::Char('`'), Some(('`', '~')))));
        assert_eq!(key(88), Some((Key::F(12), None)));
    }
}
