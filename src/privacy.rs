//! Win3.1-style status panels for the live system's isolated privacy routes.
//! These applications never start services or connect to a network endpoint.
use crate::{api::*, control::system_color as sys, gdi::*};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Status {
    Unavailable,
    Disabled,
    Starting,
    Running,
    Ready,
    Failed,
    Stopped,
}

impl Status {
    fn parse(bytes: &[u8]) -> Self {
        match bytes.strip_suffix(b"\n").unwrap_or(bytes) {
            b"disabled" => Self::Disabled,
            b"starting" => Self::Starting,
            b"running" => Self::Running,
            b"ready" => Self::Ready,
            b"failed" => Self::Failed,
            b"stopped" => Self::Stopped,
            _ => Self::Unavailable,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Unavailable => "Status unavailable",
            Self::Disabled => "Offline (disabled)",
            Self::Starting => "Starting",
            Self::Running => "Local proxy is listening",
            Self::Ready => "Route ready",
            Self::Failed => "Service unavailable (failed)",
            Self::Stopped => "Stopped",
        }
    }

    fn can_control(self, command: PrivacyCommand) -> bool {
        use PrivacyCommand::*;
        match command {
            Start => matches!(self, Self::Stopped | Self::Failed),
            Stop => matches!(self, Self::Starting | Self::Running | Self::Ready),
            Restart => matches!(
                self,
                Self::Running | Self::Ready | Self::Stopped | Self::Failed
            ),
            Reseed => false,
        }
    }

    fn can_open(self, kind: PrivacyKind) -> bool {
        self == Self::Ready || self == Self::Running && kind == PrivacyKind::I2p
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ReseedStatus {
    Unavailable,
    Bundled,
    Waiting,
    Fetching,
    Refreshed,
    Failed,
    Cooldown,
}

impl ReseedStatus {
    fn parse(bytes: &[u8]) -> Self {
        match bytes.strip_suffix(b"\n").unwrap_or(bytes) {
            b"bundled" => Self::Bundled,
            b"waiting" => Self::Waiting,
            b"fetching" => Self::Fetching,
            b"refreshed" => Self::Refreshed,
            b"failed" => Self::Failed,
            b"cooldown" => Self::Cooldown,
            _ => Self::Unavailable,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Unavailable => "Reseed: Status unavailable",
            Self::Bundled => "Reseed: Bundled peer data",
            Self::Waiting => "Reseed: Waiting to start",
            Self::Fetching => "Reseed: Fetching peer data",
            Self::Refreshed => "Reseed: Peer data refreshed",
            Self::Failed => "Reseed: Last attempt failed",
            Self::Cooldown => "Reseed: Retry cooldown",
        }
    }

    fn can_request(self, kind: PrivacyKind, status: Status) -> bool {
        kind == PrivacyKind::I2p
            && matches!(
                status,
                Status::Starting | Status::Running | Status::Ready | Status::Failed
            )
            && matches!(
                self,
                Self::Bundled | Self::Waiting | Self::Refreshed | Self::Failed
            )
    }
}

impl PrivacyKind {
    #[cfg(target_os = "linux")]
    pub(crate) fn broker_message(self, classic: bool) -> &'static [u8] {
        match (self, classic) {
            (Self::Tor, false) => b"tor\n",
            (Self::I2p, false) => b"i2p\n",
            (Self::Tor, true) => b"tor classic\n",
            (Self::I2p, true) => b"i2p classic\n",
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Tor => "Tor",
            Self::I2p => "I2P",
        }
    }

    fn manager(self) -> Kind {
        match self {
            Self::Tor => Kind::TorManager,
            Self::I2p => Kind::I2pManager,
        }
    }
}

pub(crate) fn manager_kind(kind: Kind) -> Option<PrivacyKind> {
    match kind {
        Kind::TorManager | Kind::TorBrowser => Some(PrivacyKind::Tor),
        Kind::I2pManager | Kind::I2pBrowser => Some(PrivacyKind::I2p),
        _ => None,
    }
}

pub(crate) fn browser_kind(kind: Kind) -> Option<PrivacyKind> {
    match kind {
        Kind::TorBrowser => Some(PrivacyKind::Tor),
        Kind::I2pBrowser => Some(PrivacyKind::I2p),
        _ => None,
    }
}

#[cfg(target_os = "linux")]
fn read_status(name: &str) -> Option<Vec<u8>> {
    use std::{
        fs::{OpenOptions, symlink_metadata},
        io::Read,
        os::unix::fs::{MetadataExt, OpenOptionsExt},
        path::Path,
    };

    let base = Path::new("/run/plausible-privacy");
    let dir = symlink_metadata(base).ok()?;
    if !dir.is_dir() || dir.uid() != 0 || dir.mode() & 0o022 != 0 {
        return None;
    }
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
        .open(base.join(name))
        .ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.uid() != 0 || meta.mode() & 0o022 != 0 || meta.len() > 64 {
        return None;
    }
    let mut bytes = Vec::with_capacity(65);
    file.take(65).read_to_end(&mut bytes).ok()?;
    (bytes.len() <= 64).then_some(bytes)
}

#[cfg(not(target_os = "linux"))]
fn read_status(_: &str) -> Option<Vec<u8>> {
    None
}

fn status_file(kind: PrivacyKind) -> Status {
    let name = match kind {
        PrivacyKind::Tor => "tor",
        PrivacyKind::I2p => "i2p",
    };
    Status::parse(read_status(name).as_deref().unwrap_or_default())
}

fn reseed_file(kind: PrivacyKind) -> ReseedStatus {
    if kind != PrivacyKind::I2p {
        return ReseedStatus::Unavailable;
    }
    ReseedStatus::parse(read_status("reseed").as_deref().unwrap_or_default())
}

pub struct Manager {
    network: PrivacyKind,
    status: Status,
    reseed: ReseedStatus,
    focus: usize,
    pressed: Option<usize>,
    checked: u64,
    pending: Option<u64>,
}

impl Manager {
    pub fn new(network: PrivacyKind) -> Self {
        Self {
            network,
            status: status_file(network),
            reseed: reseed_file(network),
            focus: 1,
            pressed: None,
            checked: 0,
            pending: None,
        }
    }

    fn refresh(&mut self) {
        let next = status_file(self.network);
        let reseed = reseed_file(self.network);
        if next != self.status
            || reseed != self.reseed
            || self.pending.is_some_and(|when| self.checked >= when + 4)
        {
            self.pending = None;
        }
        self.status = next;
        self.reseed = reseed;
        if self.focus == 0 && !self.status.can_open(self.network) {
            self.focus = 1;
        }
    }

    fn button(w: i32, h: i32, n: usize) -> Rect {
        let widths = [136, 84, 76];
        let offsets = [0, 144, 236];
        Rect::new((w - 312) / 2 + offsets[n], h - 38, widths[n], 26)
    }

    fn enable(&self, n: usize) -> bool {
        n != 0 || self.status.can_open(self.network)
    }

    fn control(&mut self, command: PrivacyCommand) -> Action {
        self.refresh();
        let enabled = if command == PrivacyCommand::Reseed {
            self.pending.is_none() && self.reseed.can_request(self.network, self.status)
        } else {
            self.status.can_control(command)
        };
        if enabled {
            self.pending = Some(self.checked);
            Action::PrivacyRouter(self.network, command)
        } else {
            Action::None
        }
    }

    fn choose(&mut self, n: usize) -> Action {
        self.refresh();
        match n {
            0 if self.enable(0) => Action::PrivacyBrowser(self.network),
            2 => Action::Close,
            _ => Action::None,
        }
    }
}

impl App for Manager {
    fn title(&self) -> String {
        format!("{} Manager", self.network.name())
    }

    fn menus(&self) -> Vec<Menu> {
        let mut file = vec![
            Item::new("&Open Browser", "open").enabled(self.enable(0)),
            Item::new("&Start Service", "start")
                .enabled(self.status.can_control(PrivacyCommand::Start)),
            Item::new("S&top Service", "stop")
                .enabled(self.status.can_control(PrivacyCommand::Stop)),
            Item::new("Resta&rt Service", "restart")
                .enabled(self.status.can_control(PrivacyCommand::Restart)),
        ];
        if self.network == PrivacyKind::I2p {
            file.push(Item::new("Reseed &I2P", "reseed").enabled(
                self.pending.is_none() && self.reseed.can_request(self.network, self.status),
            ));
        }
        file.extend([
            Item::new("Re&fresh", "refresh"),
            Item::sep(),
            Item::new("E&xit", "close"),
        ]);
        vec![("&File", file)]
    }

    fn draw(&self, c: &mut Canvas, r: Rect, active: bool, _: u64) {
        let client = sys(15);
        let text = sys(18);
        c.fill(r, client);
        crate::icons::draw(c, r.x + 16, r.y + 11, self.network.manager());
        c.text(
            r.x + 57,
            r.y + 11,
            &format!("{} connection", self.network.name()),
            Font::NormalBold,
            text,
        );
        c.text(
            r.x + 57,
            r.y + 25,
            "RAM-only live session. No direct browser fallback.",
            Font::Normal,
            text,
        );
        let panel = Rect::new(r.x + 16, r.y + 52, r.w - 32, 94);
        c.frame(panel, sys(16));
        c.text(
            panel.x + 9,
            panel.y + 8,
            "Service status",
            Font::NormalBold,
            text,
        );
        let light = match self.status {
            Status::Ready => 0x008000,
            Status::Running | Status::Starting => 0x9a6300,
            Status::Failed => 0xb00000,
            _ => sys(16),
        };
        c.fill(Rect::new(panel.x + 10, panel.y + 27, 6, 6), light);
        c.text(
            panel.x + 23,
            panel.y + 23,
            self.status.label(),
            Font::Normal,
            text,
        );
        let lines = match self.network {
            PrivacyKind::Tor => [
                "SOCKS5 proxy: 127.0.0.1:9050",
                "Tor Browser opens only after Tor finishes bootstrapping.",
            ],
            PrivacyKind::I2p => [
                "HTTP proxy: 127.0.0.1:4444",
                "A listening proxy does not prove that I2P tunnels are ready.",
            ],
        };
        for (n, line) in lines.iter().enumerate() {
            c.text(
                panel.x + 9,
                panel.y + 46 + 16 * n as i32,
                line,
                Font::Normal,
                text,
            );
        }
        if self.network == PrivacyKind::I2p {
            c.text(
                panel.x + 9,
                panel.y + 78,
                self.reseed.label(),
                Font::Normal,
                text,
            );
        }
        c.text(
            r.x + 16,
            r.y + 153,
            if self.pending.is_some() {
                "Waiting for service status to update."
            } else {
                "Only this route is used. Closing the browser returns here."
            },
            Font::Normal,
            text,
        );
        let labels = ["Open Browser", "Refresh", "Close"];
        for (n, label) in labels.iter().enumerate() {
            let bounds = Self::button(r.w, r.h, n).offset(r.x, r.y);
            let enabled = self.enable(n);
            c.button_with(
                bounds,
                label,
                ButtonStyle {
                    pressed: self.pressed == Some(n),
                    focused: enabled && active && n == self.focus,
                    disabled: !enabled,
                    ..ButtonStyle::default()
                },
            );
        }
    }

    fn event(&mut self, event: Event, w: i32, h: i32) -> Action {
        let hit = |x, y| (0..3).find(|&n| Self::button(w, h, n).contains(x, y));
        match event {
            Event::Tick(ms) if self.checked != ms / 1000 => {
                self.checked = ms / 1000;
                self.refresh();
            }
            Event::Down(x, y, Mouse::Left, _, _) => {
                self.pressed = hit(x, y).filter(|&n| self.enable(n));
                if let Some(n) = self.pressed {
                    self.focus = n;
                }
            }
            Event::Up(x, y, Mouse::Left, _) => {
                let pressed = self.pressed.take();
                if let Some(n) = pressed
                    && hit(x, y) == Some(n)
                {
                    return self.choose(n);
                }
            }
            Event::Key(Key::Tab, mods) => loop {
                self.focus = (self.focus + if mods.shift { 2 } else { 1 }) % 3;
                if self.enable(self.focus) {
                    break;
                }
            },
            Event::Key(Key::Enter | Key::Space, _) => return self.choose(self.focus),
            Event::Key(Key::Escape, _) | Event::Command("close") => return Action::Close,
            Event::Key(Key::F(5), _) | Event::Command("refresh") => self.refresh(),
            Event::Command("open") => return self.choose(0),
            Event::Command("start") => return self.control(PrivacyCommand::Start),
            Event::Command("stop") => return self.control(PrivacyCommand::Stop),
            Event::Command("restart") => return self.control(PrivacyCommand::Restart),
            Event::Command("reseed") => return self.control(PrivacyCommand::Reseed),
            Event::Blur => self.pressed = None,
            _ => {}
        }
        Action::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reseed_requires_i2p_and_an_eligible_route_state() {
        assert!(ReseedStatus::Bundled.can_request(PrivacyKind::I2p, Status::Running));
        assert!(!ReseedStatus::Bundled.can_request(PrivacyKind::Tor, Status::Ready));
        assert!(!ReseedStatus::Bundled.can_request(PrivacyKind::I2p, Status::Disabled));
        assert!(ReseedStatus::Waiting.can_request(PrivacyKind::I2p, Status::Failed));
        for bytes in [b"fetching".as_slice(), b"cooldown", b"ready\nfailed\n"] {
            assert!(!ReseedStatus::parse(bytes).can_request(PrivacyKind::I2p, Status::Running));
        }
        assert_eq!(ReseedStatus::parse(b"refreshed\n"), ReseedStatus::Refreshed);
        for kind in [PrivacyKind::Tor, PrivacyKind::I2p] {
            let manager = Manager::new(kind);
            assert_eq!(
                manager.menus()[0].1.iter().any(|item| item.command == "reseed"),
                kind == PrivacyKind::I2p,
            );
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn browser_theme_messages_are_fixed_routes() {
        assert_eq!(PrivacyKind::Tor.broker_message(false), b"tor\n");
        assert_eq!(PrivacyKind::I2p.broker_message(false), b"i2p\n");
        assert_eq!(PrivacyKind::Tor.broker_message(true), b"tor classic\n");
        assert_eq!(PrivacyKind::I2p.broker_message(true), b"i2p classic\n");
    }

    #[test]
    fn root_status_enum_is_strict_and_checks_tor_bootstrap() {
        assert_eq!(Status::parse(b"running\n"), Status::Running);
        assert!(!Status::Running.can_open(PrivacyKind::Tor));
        assert!(Status::Running.can_open(PrivacyKind::I2p));
        assert!(Status::Ready.can_open(PrivacyKind::Tor));
        assert!(Status::Stopped.can_control(PrivacyCommand::Start));
        assert!(Status::Ready.can_control(PrivacyCommand::Restart));
        assert!(Status::Starting.can_control(PrivacyCommand::Stop));
        assert!(!Status::Disabled.can_control(PrivacyCommand::Start));
        assert!(!Status::Unavailable.can_control(PrivacyCommand::Restart));
        for unexpected in [b"junk".as_slice(), b"ready\nfailed\n", b" ready", b""] {
            assert_eq!(Status::parse(unexpected), Status::Unavailable);
        }
    }
}
