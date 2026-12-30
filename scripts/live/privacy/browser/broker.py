#!/usr/bin/env python3
"""Tiny fixed-action broker for the two privacy browsers in the live image."""
import dataclasses
import fcntl
import os
import pwd
from pathlib import Path
import re
import secrets
import shutil
import signal
import socket
import stat
import struct
import sys
import subprocess
import tempfile
import time

RUN = Path("/run/plausible-privacy")
CONF = Path("/etc/plausible-privacy/browser")
REQUEST = RUN / "browser-request"
TOR = Path("/opt/tor-browser/Browser")
TOR_PROFILE = TOR / "TorBrowser/Data/Browser/profile.default"
LIBREWOLF = Path("/usr/bin/librewolf")
I2P_POLICY = Path("/usr/share/librewolf/distribution/policies.json")
I2P_START = CONF / "i2p-start.html"
XORG = Path("/usr/lib/xorg/Xorg")
XAUTH = Path("/usr/bin/xauth")
TWM = Path("/usr/bin/twm")
XMESSAGE = Path("/usr/bin/xmessage")
FIT_WINDOW = CONF / "fit-window.py"
CHVT = Path("/usr/bin/chvt")
SETPRIV = Path("/usr/bin/setpriv")
DBUS_SESSION = Path("/usr/bin/dbus-run-session")
DBUS_DAEMON = Path("/usr/bin/dbus-daemon")
SYSTEM_BUS_UID = 1106
ACTIVE_VT = Path("/sys/class/tty/tty0/active")
DESKTOP_UID = 1000
DISPLAY = ":9"
COMMON_ENV = {"PATH": "/usr/bin:/bin", "LANG": "C.UTF-8"}
UNAVAILABLE = b"ERR unavailable\n"
# Fixed routes and palettes only. Keep the old requests as dark-theme
# aliases; neither a launcher path nor arbitrary CSS can cross this socket.
ACTIONS = {
    b"tor\n": ("tor", "dark"),
    b"i2p\n": ("i2p", "dark"),
    b"tor classic\n": ("tor", "classic"),
    b"i2p classic\n": ("i2p", "classic"),
}
THEMES = {
    "dark": ("chrome-dark.css", "twmrc-dark", "#141c23", "#e3ede9"),
    "classic": ("chrome-classic.css", "twmrc", "#c0c0c0", "#000000"),
}
BROWSER_UIDS = {"tor": 1103, "i2p": 1104}
PORTS = {"tor": 9050, "i2p": 4444}
stop_requested = False
# A SOCKS greeting exercises the same local endpoint from the same restricted
# account as Tor Browser. Do not send a target hostname or contact the Internet.
# This is a local transport check, not an end-to-end Tor circuit test.
TOR_SOCKS_PROBE = """
import socket
import sys
try:
    with socket.create_connection(("127.0.0.1", int(sys.argv[1])), timeout=1) as connection:
        connection.sendall(bytes((5, 2, 0, 2)))
        with connection.makefile("rb") as reply:
            valid = reply.read(2) in (bytes((5, 0)), bytes((5, 2)))
except OSError:
    valid = False
raise SystemExit(0 if valid else 1)
"""


def log(message):
    try:
        print(message, flush=True)
    except OSError:
        pass


def trusted_path(path, directory=False):
    """Never trust a broker setting writable by a browser or the desktop."""
    try:
        info = path.resolve(strict=True).stat()
        return (info.st_uid == 0 and not info.st_mode & 0o022
                and (stat.S_ISDIR(info.st_mode) if directory else stat.S_ISREG(info.st_mode)))
    except (OSError, RuntimeError):
        return False


def trusted_public_path(path, directory=False, executable=False):
    """Check access as the dedicated unrelated browser UID, not as root."""
    try:
        resolved = path.resolve(strict=True)
        if not trusted_path(resolved, directory=directory):
            return False
        mode = resolved.stat().st_mode
        required = stat.S_IROTH | (stat.S_IXOTH if directory or executable else 0)
        if mode & required != required:
            return False
        return all(trusted_path(parent, directory=True) and
                   parent.stat().st_mode & stat.S_IXOTH for parent in resolved.parents)
    except (OSError, RuntimeError):
        return False


def trusted_small_text(path):
    if not trusted_path(path):
        return ""
    try:
        with path.open("rb") as source:
            data = source.read(64)
        return data.decode("ascii").strip()
    except (OSError, UnicodeError):
        return ""


def firewall_ready():
    return trusted_small_text(RUN / "firewall-ready") == "ready"


def ready(kind):
    if not firewall_ready():
        return False
    status = trusted_small_text(RUN / kind)
    if kind == "tor":
        if status != "ready":
            return False
        if not (trusted_public_path(TOR / "start-tor-browser", executable=True)
                and trusted_public_path(TOR, directory=True)
                and trusted_path(TOR_PROFILE, directory=True)):
            log("Privacy browser: Tor Browser bundle has invalid ownership or access modes; rebuild the ISO")
            return False
        return True
    return (status in {"running", "ready"} and trusted_path(LIBREWOLF)
            and trusted_public_path(I2P_START)
            and trusted_path(I2P_POLICY) and trusted_path(CONF / "i2p-policies.json")
            and I2P_POLICY.read_bytes() == (CONF / "i2p-policies.json").read_bytes())


def request(client):
    client.settimeout(0.4)
    try:
        _, uid, _ = struct.unpack("=iII", client.getsockopt(socket.SOL_SOCKET, socket.SO_PEERCRED, 12))
        if uid != DESKTOP_UID:
            return None
        # One fixed action, a newline, and write-half closure by the desktop.
        remaining = max(map(len, ACTIONS)) + 1
        payload = b""
        while remaining:
            data = client.recv(remaining)
            if not data:
                return ACTIONS.get(payload)
            payload += data
            remaining -= len(data)
    except (OSError, TimeoutError, struct.error):
        pass
    return None


def browser_command(kind, profile):
    extra = {}
    start_page = "about:blank"
    if kind == "tor":
        extra = {
            # Explicitly select the supported SOCKS-only provider. Tor Browser
            # 16 reports a misleading external-daemon warning when the control
            # port is absent unless this provider is selected.
            "TOR_PROVIDER": "none",
            "TOR_SKIP_LAUNCH": "1", "TOR_SOCKS_HOST": "127.0.0.1",
            "TOR_SOCKS_PORT": str(PORTS["tor"]),
            # The broker has already checked the system router's readiness.
            # Tor Browser must not wait for the deliberately absent control port.
            "TOR_SKIP_CONTROLPORTTEST": "1", "TOR_HIDE_UPDATE_CHECK_UI": "1",
        }
        binary = TOR / "start-tor-browser"
        cwd = TOR
    elif kind == "i2p":
        binary = LIBREWOLF
        cwd = profile.parent
        start_page = I2P_START.as_uri()
    else:
        raise ValueError("unknown browser")
    return [str(binary), "--no-remote", "--profile", str(profile), "--new-window", start_page], extra, cwd


def probe_tor_socks():
    """Check the loopback SOCKS handshake under the actual browser UID."""
    try:
        result = subprocess.run(
            [SETPRIV, "--no-new-privs", sys.executable, "-I", "-B", "-c",
             TOR_SOCKS_PROBE, str(PORTS["tor"])],
            env=COMMON_ENV, user=BROWSER_UIDS["tor"], group=BROWSER_UIDS["tor"],
            extra_groups=(), stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL, timeout=3, check=False,
        )
        return result.returncode == 0
    except (OSError, subprocess.SubprocessError):
        return False


def wait_vt(vt):
    subprocess.run([CHVT, str(vt)], env=COMMON_ENV, check=True, timeout=2)
    deadline = time.monotonic() + 1
    while ACTIVE_VT.read_text().strip() != f"tty{vt}":
        if time.monotonic() >= deadline:
            raise RuntimeError(f"VT{vt} not active")
        time.sleep(0.025)


def x11_setup_request(cookie):
    # X11 little-endian setup packet. The same cookie is supplied to Xorg
    # and to the isolated browser's Xauthority file.
    name = b"MIT-MAGIC-COOKIE-1"
    if len(cookie) != 16:
        raise ValueError("X11 cookie must be 16 bytes")
    return (struct.pack("<BBHHHHH", ord("l"), 0, 11, 0, len(name), len(cookie), 0)
            + name + b"\0" * (-len(name) % 4) + cookie)


def await_display(process, cookie, timeout=20):
    """Wait for a real, authenticated connection to our root Xorg process."""
    deadline = time.monotonic() + timeout
    last = "X11 socket not available"
    while time.monotonic() < deadline and not stop_requested:
        if process.poll() is not None:
            log(f"Privacy browser: Xorg exited with status {process.returncode}")
            return False
        try:
            with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as connection:
                connection.settimeout(0.3)
                connection.connect("/tmp/.X11-unix/X9")
                pid, uid, _ = struct.unpack("=iII", connection.getsockopt(
                    socket.SOL_SOCKET, socket.SO_PEERCRED, 12))
                # Never send the secret cookie to a pre-existing or
                # unprivileged X server at the expected socket address.
                if uid != 0 or pid != process.pid:
                    log("Privacy browser: unexpected X11 socket peer")
                    return False
                connection.sendall(x11_setup_request(cookie))
                reply = bytearray()
                while len(reply) < 8:
                    part = connection.recv(8 - len(reply))
                    if not part:
                        break
                    reply.extend(part)
                if len(reply) == 8 and reply[0] == 1 and struct.unpack_from("<H", reply, 2)[0] == 11:
                    return True
                last = "Xorg rejected the authenticated setup request"
        except (OSError, TimeoutError, struct.error) as error:
            last = str(error)
        time.sleep(0.1)
    log(f"Privacy browser: Xorg readiness deadline expired ({last})")
    return False


def parse_capabilities(value):
    # Linux sysfs prints a big-endian sequence of unsigned-long hex words.
    words = value.split()
    if not words or len(words) > 16 or any(not re.fullmatch("[0-9a-f]{1,16}", w) for w in words):
        return 0
    bits = 0
    for word in words:
        bits = (bits << 64) | int(word, 16)
    return bits


def xorg_input_config(sys_input=Path("/sys/class/input"), dev_input=Path("/dev/input")):
    declarations, pointers, keyboards = [], [], []
    for dev in sorted(sys_input.glob("event*")):
        if not re.fullmatch(r"event[0-9]+", dev.name):
            continue
        node = dev_input / dev.name
        if not node.is_char_device():
            continue
        try:
            caps = dev / "device/capabilities"
            key = parse_capabilities((caps / "key").read_text())
            rel = parse_capabilities((caps / "rel").read_text())
            absolute = parse_capabilities((caps / "abs").read_text())
        except OSError:
            continue
        roles = []
        if key & (1 << 30) and key & (1 << 44):  # KEY_A, KEY_Z
            roles.append(keyboards)
        if key & (1 << 272) and ((rel & 3) == 3 or (absolute & 3) == 3):  # BTN_LEFT, both axes
            roles.append(pointers)
        if not roles:
            continue
        name = f"live-{dev.name}"
        declarations.extend((
            'Section "InputDevice"', f' Identifier "{name}"', ' Driver "evdev"',
            f' Option "Device" "{node}"', ' Option "GrabDevice" "true"', 'EndSection',
        ))
        for group in roles:
            group.append(name)
    if not keyboards or not pointers:
        raise RuntimeError("Xorg requires a local keyboard and mouse")
    layout = ['Section "ServerLayout"', ' Identifier "LiveBrowser"', ' Screen "LiveScreen"']
    for group, core in ((keyboards, "CoreKeyboard"), (pointers, "CorePointer")):
        for i, name in enumerate(group):
            layout.append(f' InputDevice "{name}" "{core if i == 0 else "SendCoreEvents"}"')
    return "\n".join(layout + ['EndSection'] + declarations) + "\n"


def retain_profile(directory, names):
    # Copy only ordinary files/directories from the pristine app profile.
    skip = []
    for name in names:
        path = Path(directory) / name
        mode = path.lstat().st_mode
        if name in {"lock", "parent.lock", ".parentlock"} or not (
                stat.S_ISREG(mode) or stat.S_ISDIR(mode)):
            skip.append(name)
    return skip


def append_regular(path, data):
    # Profiles are new, not user-controlled. Preserve any signed vendor
    # user.js/userChrome.css that already exists, and never follow links.
    if path.exists() or path.is_symlink():
        if not stat.S_ISREG(path.lstat().st_mode):
            raise RuntimeError(f"Unexpected non-regular profile file: {path.name}")
    with path.open("ab") as output:
        output.write(b"\n" + data + b"\n")


def install_chrome(profile, source):
    chrome = profile / "chrome"
    if chrome.exists() or chrome.is_symlink():
        if not stat.S_ISDIR(chrome.lstat().st_mode):
            raise RuntimeError("Unexpected non-directory profile chrome")
    else:
        chrome.mkdir(mode=0o700)
    append_regular(chrome / "userChrome.css", source.read_bytes())
    # This single preference enables chrome-only CSS. Do not modify any
    # content-facing, proxy, security, sandbox or anti-fingerprinting pref.
    append_regular(profile / "user.js",
                   b'user_pref("toolkit.legacyUserProfileCustomizations.stylesheets", true);')


def own_profile(path, uid):
    # Only called before starting the browser. No untrusted process owns it yet.
    for item in (path, *path.rglob("*")):
        os.chown(item, uid, uid, follow_symlinks=False)
        item.chmod(0o700 if item.is_dir() else 0o600)


def stop_process(process):
    if process is None or process.poll() is not None:
        return
    try:
        os.killpg(process.pid, signal.SIGTERM)
        process.wait(timeout=2)
    except subprocess.TimeoutExpired:
        os.killpg(process.pid, signal.SIGKILL)
        process.wait()
    except ProcessLookupError:
        process.poll()


def clear_browser_uid(uid):
    # Dedicated session-only accounts. Use a pidfd before checking ownership so
    # a recycled process ID cannot cause us to signal a different account.
    for pid in Path("/proc").iterdir():
        if not pid.name.isdecimal():
            continue
        fd = None
        try:
            fd = os.pidfd_open(int(pid.name))
            status = (pid / "status").read_text()
            match = re.search(r"^Uid:\s+(\d+)\s+(\d+)\s+(\d+)\s+(\d+)", status, re.M)
            if match and tuple(map(int, match.groups())) == (uid,) * 4:
                signal.pidfd_send_signal(fd, signal.SIGKILL)
        except (OSError, ValueError):
            pass
        finally:
            if fd is not None:
                os.close(fd)


@dataclasses.dataclass
class Session:
    kind: str
    working: Path
    theme: str = "dark"
    xorg: subprocess.Popen = None
    manager: subprocess.Popen = None
    browser: subprocess.Popen = None
    notice: subprocess.Popen = None
    system_bus: subprocess.Popen = None
    switched: bool = False
    launch_output: dict = dataclasses.field(default_factory=dict)
    launch_complete: bool = False

    @property
    def uid(self):
        return BROWSER_UIDS[self.kind]

    def run_client(self, label, command, env, cwd):
        # Capture only bounded launch output in RAM. After launch discard
        # all later output (never persist browser activity or URLs).
        proc = subprocess.Popen([SETPRIV, "--no-new-privs", *command], cwd=cwd, env=env,
                                user=self.uid, group=self.uid, extra_groups=(),
                                stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                                stderr=subprocess.STDOUT, start_new_session=True, umask=0o077)
        os.set_blocking(proc.stdout.fileno(), False)
        self.launch_output[label] = bytearray()
        return proc

    def drain(self, label, proc):
        stream = proc.stdout if proc is not None else None
        if stream is None:
            return
        # Bound work on each poll, even if a faulty child continuously logs.
        for _ in range(8):
            try:
                data = os.read(stream.fileno(), 8192)
            except (BlockingIOError, OSError):
                return
            if not data:
                return
            if not self.launch_complete:
                buffer = self.launch_output.setdefault(label, bytearray())
                buffer.extend(data[:max(0, 4096 - len(buffer))])

    def poll_children(self):
        for label, proc in (("local system bus", self.system_bus), ("window manager", self.manager), ("browser", self.browser), ("startup notice", self.notice)):
            self.drain(label, proc)

    def failure(self):
        self.poll_children()
        if not firewall_ready():
            return "privacy firewall is unavailable"
        for label, proc in (("local system bus", self.system_bus), ("Xorg", self.xorg), ("window manager", self.manager), ("browser", self.browser)):
            if proc is not None and proc.poll() is not None:
                return f"{label} exited with status {proc.returncode}"
        return None

    def startup_diagnostics(self):
        self.poll_children()
        # The startup page is fixed local content; copy only short sanitized
        # diagnostics from failed startup, not browser session output.
        for label, buffer in self.launch_output.items():
            if not buffer:
                continue
            message = buffer.decode("utf-8", errors="replace")
            message = "".join(c if c.isprintable() or c == "\n" else "?" for c in message)
            log(f"Privacy browser {label}: {message[:1200]}")

    def visible_browser(self, env, cwd):
        # Geometry comes from the authenticated X session under the browser UID.
        # Exit 0 means a fitted normal browser, 1 means not yet mapped, and
        # 2 means a mapped browser whose own minimum size prevents a full fit.
        try:
            result = subprocess.run(
                [SETPRIV, "--no-new-privs", sys.executable, "-I", "-B", FIT_WINDOW],
                cwd=cwd, env=env, user=self.uid, group=self.uid, extra_groups=(),
                stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL, timeout=3, check=False)
            if result.returncode == 2:
                log("Privacy browser: window manager could not fit the browser completely")
            return result.returncode in (0, 2)
        except (OSError, subprocess.SubprocessError):
            return False

    def await_browser_window(self, env, cwd, timeout=65):
        """Report success only for a mapped browser; never strand the desktop."""
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            if reason := self.failure():
                self.startup_diagnostics()
                raise RuntimeError(reason)
            if stop_requested or (self.notice is not None and self.notice.poll() == 10):
                raise RuntimeError("browser launch cancelled")
            if self.visible_browser(env, cwd):
                return
            time.sleep(0.5)
        self.startup_diagnostics()
        raise RuntimeError("browser window did not become visible before the startup deadline")

    def start_system_bus(self):
        # Xorg's DBus core needs a responsive local system bus, even with
        # static input devices. Start a separate, unprivileged bus with no
        # service activation, and do not expose any IP listener.
        directory = self.working / "system-bus"
        directory.mkdir(mode=0o755)
        os.chown(directory, SYSTEM_BUS_UID, SYSTEM_BUS_UID)
        directory.chmod(0o755)  # broker's umask is 077; clients must be able to traverse
        address = f"unix:path={directory / 'bus'}"
        self.system_bus = subprocess.Popen(
            [SETPRIV, "--no-new-privs", DBUS_DAEMON, "--nofork", "--nopidfile",
             f"--config-file={CONF / 'system-bus.conf'}", f"--address={address}"],
            user=SYSTEM_BUS_UID, group=SYSTEM_BUS_UID, extra_groups=(), env=COMMON_ENV,
            stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
            start_new_session=True, umask=0o022)
        os.set_blocking(self.system_bus.stdout.fileno(), False)
        deadline = time.monotonic() + 5
        while time.monotonic() < deadline:
            self.drain("local system bus", self.system_bus)
            if self.system_bus.poll() is not None:
                self.startup_diagnostics()
                raise RuntimeError(f"local system bus exited with status {self.system_bus.returncode}")
            try:
                info = (directory / "bus").lstat()
                if stat.S_ISSOCK(info.st_mode) and info.st_uid == SYSTEM_BUS_UID:
                    log("Privacy browser: local system bus ready")
                    return {"DBUS_SYSTEM_BUS_ADDRESS": address}
            except FileNotFoundError:
                pass
            time.sleep(0.1)
        self.startup_diagnostics()
        raise RuntimeError("local system bus did not start")

    def launch(self):
        if self.kind == "tor" and not probe_tor_socks():
            raise RuntimeError("Tor SOCKS listener did not respond to the browser account")
        home = self.working / "home"
        home.mkdir(mode=0o700)
        profile = home / "profile"
        if self.kind == "tor":
            shutil.copytree(TOR_PROFILE, profile, ignore=retain_profile)
        else:
            profile.mkdir(mode=0o700)
        # Select only a fixed shipped theme, the same as the native shell.
        chrome_name, twm_name, notice_bg, notice_fg = THEMES[self.theme]
        chrome_source = CONF / chrome_name
        if not trusted_path(chrome_source) or not trusted_path(CONF / twm_name):
            raise RuntimeError("browser theme is unavailable")
        install_chrome(profile, chrome_source)
        for name in (".config", ".cache", ".local/share", "runtime", "Downloads"):
            (home / name).mkdir(mode=0o700, parents=True)
        own_profile(home, self.uid)
        server_auth = self.working / "server.Xauthority"
        server_auth.touch(mode=0o600, exist_ok=False)
        cookie = secrets.token_bytes(16)
        subprocess.run([XAUTH, "-q", "-f", server_auth, "source", "-"],
                       input=f"add {DISPLAY} MIT-MAGIC-COOKIE-1 {cookie.hex()}\n".encode(),
                       stdout=subprocess.DEVNULL, env=COMMON_ENV, timeout=3, check=True)
        if server_auth.stat().st_size == 0:
            raise RuntimeError("Xauthority was not generated")
        client_auth = self.working / "client.Xauthority"
        shutil.copyfile(server_auth, client_auth)
        os.chown(client_auth, 0, self.uid)
        client_auth.chmod(0o640)
        cfg = self.working / "xorg.conf"
        cfg.write_text((CONF / "xorg.conf").read_text() + xorg_input_config())

        bus_environment = self.start_system_bus()

        # Switch first so the Rust host releases its evdev handles before Xorg
        # grabs them. The host draws again when we switch back to tty1.
        self.switched = True
        wait_vt(2)
        time.sleep(0.25)
        self.xorg = subprocess.Popen([
            XORG, DISPLAY, "vt2", "-nolisten", "tcp", "-noreset", "-auth", server_auth,
            "-config", cfg, "-logfile", self.working / "xorg.log",
        ], env=COMMON_ENV | bus_environment, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL, start_new_session=True)
        if not await_display(self.xorg, cookie):
            try:
                with (self.working / "xorg.log").open("rb") as trace:
                    trace.seek(max(0, os.fstat(trace.fileno()).st_size - 4096))
                    errors = [line for line in trace.read(4096).decode("utf-8", errors="replace").splitlines()
                              if "(EE)" in line or "(WW)" in line]
                for line in errors[-6:]:
                    log(f"Privacy browser Xorg: {line[:200]}")
            except OSError:
                pass
            raise RuntimeError("Xorg did not accept an authenticated client")
        if not ready(self.kind) or stop_requested or self.xorg.poll() is not None:
            raise RuntimeError("browser precondition changed")
        log("Privacy browser: Xorg accepted an authenticated client")
        user = pwd.getpwuid(self.uid).pw_name
        environment = COMMON_ENV | bus_environment | {
            "HOME": str(home), "USER": user, "LOGNAME": user,
            "XDG_CONFIG_HOME": str(home / ".config"), "XDG_CACHE_HOME": str(home / ".cache"),
            "XDG_DATA_HOME": str(home / ".local/share"), "XDG_RUNTIME_DIR": str(home / "runtime"),
            "DISPLAY": DISPLAY, "XAUTHORITY": str(client_auth),
            "GDK_BACKEND": "x11", "MOZ_ENABLE_WAYLAND": "0",
            "LIBGL_ALWAYS_SOFTWARE": "1",
        }
        # TWM's Xlib font-set loader can fail on a minimal UTF-8 image
        # when a required charset has no bitmap font. Local WM decorations
        # and the English startup notice need only the C core font set.
        # Keep the browser's own locale, privacy preferences and routing intact.
        chrome_environment = environment | {"LANG": "C", "LC_ALL": "C"}
        self.manager = self.run_client("window manager", [TWM, "-f", CONF / twm_name], chrome_environment, home)
        time.sleep(0.35)
        self.poll_children()
        if self.manager.poll() is not None and self.xorg.poll() is None and firewall_ready():
            log("Privacy browser: retro window manager failed; retrying its packaged default.")
            self.startup_diagnostics()
            self.manager = self.run_client("window manager", [TWM], chrome_environment, home)
            time.sleep(0.35)
        if reason := self.failure():
            self.startup_diagnostics()
            raise RuntimeError(reason)
        log("Privacy browser: window manager running")
        command, settings, cwd = browser_command(self.kind, profile)
        # A dedicated local session bus and fresh RAM machine ID support
        # Firefox without a systemd desktop. This does not open an IP socket.
        # A slow VM may show a blank X root for many seconds on a first
        # launch. Display an honest local progress notice until a window
        # is mapped. The notice is not a browser or a network fallback.
        try:
            label = "Tor Browser" if self.kind == "tor" else "I2P Browser (LibreWolf)"
            self.notice = self.run_client("startup notice",
                [XMESSAGE, "-center", "-timeout", "75", "-buttons", "Cancel:10",
                 "-title", "PlausibleOS Privacy Browser", "-bg", notice_bg, "-fg", notice_fg,
                 f"Starting {label}...\nPlease wait while the browser loads."],
                chrome_environment, home)
        except OSError:
            pass
        browser_environment = environment | settings
        self.browser = self.run_client("browser", [DBUS_SESSION, "--", *command], browser_environment, cwd)
        log("Privacy browser: browser process running; waiting for its window")
        self.await_browser_window(browser_environment, cwd)
        stop_process(self.notice)
        self.launch_complete = True
        self.launch_output.clear()
        log("Privacy browser: browser window is visible")

    def ended(self):
        return self.failure() is not None

    def close(self):
        for proc in (self.notice, self.browser, self.manager, self.xorg, self.system_bus):
            try:
                stop_process(proc)
            except OSError:
                pass
            finally:
                if proc is not None and proc.stdout is not None:
                    proc.stdout.close()
        clear_browser_uid(self.uid)
        if self.switched:
            try:
                wait_vt(1)
            except (OSError, RuntimeError, subprocess.SubprocessError) as error:
                log(f"Privacy browser: could not return to VT1: {error}")
        shutil.rmtree(self.working)


def signal_stop(_sig, _frame):
    global stop_requested
    stop_requested = True


def send(client, response):
    try:
        client.sendall(response)
    except OSError:
        pass


def main():
    if os.geteuid() != 0 or not trusted_path(RUN, directory=True):
        raise RuntimeError("launch as root from the live init")
    settings = ("xorg.conf", "system-bus.conf", "fit-window.py", *(name for theme in THEMES.values() for name in theme[:2]))
    for setting in settings:
        if not trusted_path(CONF / setting):
            raise RuntimeError("privacy browser settings missing")
    os.umask(0o077)
    session_root = RUN / "browser-sessions"
    session_root.mkdir(mode=0o711, exist_ok=True)
    if not trusted_path(session_root, directory=True):
        raise RuntimeError("invalid browser session directory")
    session_root.chmod(0o711)
    with os.fdopen(os.open(RUN / "browser-lock", os.O_CREAT | os.O_RDWR | os.O_NOFOLLOW, 0o600), "rb") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        if REQUEST.exists() or REQUEST.is_symlink():
            if not stat.S_ISSOCK(REQUEST.lstat().st_mode):
                raise RuntimeError("unexpected browser request path")
            REQUEST.unlink()
        signal.signal(signal.SIGTERM, signal_stop)
        signal.signal(signal.SIGINT, signal_stop)
        session = None
        try:
            with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as listener:
                listener.bind(str(REQUEST))
                os.chown(REQUEST, DESKTOP_UID, DESKTOP_UID)
                REQUEST.chmod(0o600)
                listener.listen(4)
                listener.settimeout(0.3)
                log("Privacy browser broker ready")
                while not stop_requested:
                    if session and session.ended():
                        reason = session.failure()
                        if session.browser and session.browser.returncode not in (None, 0):
                            log(f"Privacy browser: {reason}")
                        session.close()
                        session = None
                    try:
                        client, _ = listener.accept()
                    except TimeoutError:
                        continue
                    with client:
                        action = request(client)
                        if action is None:
                            send(client, b"ERR denied\n")
                            continue
                        kind, theme = action
                        if session:
                            send(client, b"ERR busy\n")
                            continue
                        try:
                            available = ready(kind)
                        except OSError:
                            available = False
                        if not available:
                            send(client, UNAVAILABLE)
                            continue
                        work = Path(tempfile.mkdtemp(prefix="browser-", dir=session_root))
                        work.chmod(0o711)
                        session = Session(kind, work, theme)
                        try:
                            session.launch()
                        except (OSError, RuntimeError, KeyError, subprocess.SubprocessError) as error:
                            log(f"Privacy browser: {error}")
                            session.close()
                            session = None
                            send(client, b"ERR launch\n")
                        else:
                            send(client, b"OK\n")
        finally:
            if session:
                session.close()
            REQUEST.unlink(missing_ok=True)


if __name__ == "__main__":
    main()
