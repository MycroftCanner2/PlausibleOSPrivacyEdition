#!/usr/bin/env python3
"""Tiny fixed-action broker for the two privacy browsers in the live image."""
import dataclasses
import fcntl
import os
import pwd
from pathlib import Path
import re
import secrets
import select
import shutil
import signal
import socket
import stat
import struct
import subprocess
import tempfile
import time

RUN = Path("/run/plausible-privacy")
CONF = Path("/etc/plausible-privacy/browser")
REQUEST = RUN / "browser-request"
TOR = Path("/opt/tor-browser/Browser")
TOR_PROFILE = TOR / "TorBrowser/Data/Browser/profile.default"
FIREFOX = Path("/usr/bin/firefox-esr")
I2P_POLICY = Path("/usr/lib/firefox-esr/distribution/policies.json")
XORG = Path("/usr/lib/xorg/Xorg")
XAUTH = Path("/usr/bin/xauth")
TWM = Path("/usr/bin/twm")
CHVT = Path("/usr/bin/chvt")
SETPRIV = Path("/usr/bin/setpriv")
DBUS_SESSION = Path("/usr/bin/dbus-run-session")
ACTIVE_VT = Path("/sys/class/tty/tty0/active")
DESKTOP_UID = 1000
DISPLAY = ":9"
COMMON_ENV = {"PATH": "/usr/bin:/bin", "LANG": "C.UTF-8"}
UNAVAILABLE = b"ERR unavailable\n"
ACTIONS = {b"tor\n": "tor", b"i2p\n": "i2p"}
BROWSER_UIDS = {"tor": 1103, "i2p": 1104}
PORTS = {"tor": 9050, "i2p": 4444}
stop_requested = False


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
        return (status == "ready" and trusted_path(TOR / "start-tor-browser")
                and trusted_path(TOR_PROFILE, directory=True))
    return (status in {"running", "ready"} and trusted_path(FIREFOX)
            and trusted_path(I2P_POLICY) and trusted_path(CONF / "i2p-policies.json")
            and I2P_POLICY.read_bytes() == (CONF / "i2p-policies.json").read_bytes())


def request(client):
    client.settimeout(0.4)
    try:
        _, uid, _ = struct.unpack("=iII", client.getsockopt(socket.SOL_SOCKET, socket.SO_PEERCRED, 12))
        if uid != DESKTOP_UID:
            return None
        # One fixed action, a newline, and write-half closure by the desktop.
        remaining = 5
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
    if kind == "tor":
        extra = {
            "TOR_SKIP_LAUNCH": "1", "TOR_SOCKS_HOST": "127.0.0.1",
            "TOR_SOCKS_PORT": str(PORTS["tor"]), "TOR_HIDE_UPDATE_CHECK_UI": "1",
        }
        binary = TOR / "start-tor-browser"
        cwd = TOR
    elif kind == "i2p":
        binary = FIREFOX
        cwd = profile.parent
    else:
        raise ValueError("unknown browser")
    return [str(binary), "--no-remote", "--profile", str(profile), "--new-window", "about:blank"], extra, cwd


def wait_vt(vt):
    subprocess.run([CHVT, str(vt)], env=COMMON_ENV, check=True, timeout=2)
    deadline = time.monotonic() + 1
    while ACTIVE_VT.read_text().strip() != f"tty{vt}":
        if time.monotonic() >= deadline:
            raise RuntimeError(f"VT{vt} not active")
        time.sleep(0.025)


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
    xorg: subprocess.Popen = None
    manager: subprocess.Popen = None
    browser: subprocess.Popen = None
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
        for label, proc in (("window manager", self.manager), ("browser", self.browser)):
            self.drain(label, proc)

    def failure(self):
        self.poll_children()
        if not firewall_ready():
            return "privacy firewall is unavailable"
        for label, proc in (("Xorg", self.xorg), ("window manager", self.manager), ("browser", self.browser)):
            if proc is not None and proc.poll() is not None:
                return f"{label} exited with status {proc.returncode}"
        return None

    def startup_diagnostics(self):
        self.poll_children()
        # The startup page is about:blank; copy only short sanitized
        # diagnostics from failed startup, not browser session output.
        for label, buffer in self.launch_output.items():
            if not buffer:
                continue
            message = buffer.decode("utf-8", errors="replace")
            message = "".join(c if c.isprintable() or c == "\n" else "?" for c in message)
            log(f"Privacy browser {label}: {message[:1200]}")

    def launch(self):
        home = self.working / "home"
        home.mkdir(mode=0o700)
        profile = home / "profile"
        if self.kind == "tor":
            shutil.copytree(TOR_PROFILE, profile, ignore=retain_profile)
        else:
            profile.mkdir(mode=0o700)
        for name in (".config", ".cache", ".local/share", "runtime", "Downloads"):
            (home / name).mkdir(mode=0o700, parents=True)
        own_profile(home, self.uid)
        server_auth = self.working / "server.Xauthority"
        server_auth.touch(mode=0o600, exist_ok=False)
        subprocess.run([XAUTH, "-q", "-f", server_auth, "source", "-"],
                       input=f"add {DISPLAY} MIT-MAGIC-COOKIE-1 {secrets.token_hex(16)}\n".encode(),
                       stdout=subprocess.DEVNULL, env=COMMON_ENV, timeout=3, check=True)
        if server_auth.stat().st_size == 0:
            raise RuntimeError("Xauthority was not generated")
        client_auth = self.working / "client.Xauthority"
        shutil.copyfile(server_auth, client_auth)
        os.chown(client_auth, 0, self.uid)
        client_auth.chmod(0o640)
        cfg = self.working / "xorg.conf"
        cfg.write_text((CONF / "xorg.conf").read_text() + xorg_input_config())

        # Switch first so the Rust host releases its evdev handles before Xorg
        # grabs them. The host draws again when we switch back to tty1.
        self.switched = True
        wait_vt(2)
        time.sleep(0.25)
        read_fd, write_fd = os.pipe()
        try:
            try:
                self.xorg = subprocess.Popen([
                    XORG, DISPLAY, "vt2", "-nolisten", "tcp", "-noreset", "-auth", server_auth,
                    "-config", cfg, "-logfile", self.working / "xorg.log",
                    "-displayfd", str(write_fd),
                ], env=COMMON_ENV, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                    stderr=subprocess.DEVNULL, pass_fds=(write_fd,), start_new_session=True)
            finally:
                os.close(write_fd)
            if not select.select([read_fd], [], [], 5)[0] or os.read(read_fd, 16) != b"9\n":
                try:
                    with (self.working / "xorg.log").open("rb") as trace:
                        trace.seek(max(0, os.fstat(trace.fileno()).st_size - 4096))
                        errors = [line for line in trace.read(4096).decode("utf-8", errors="replace").splitlines()
                                  if "(EE)" in line or "(WW)" in line]
                    for line in errors[-6:]:
                        log(f"Privacy browser Xorg: {line[:200]}")
                except OSError:
                    pass
                raise RuntimeError("Xorg did not report ready")
        finally:
            os.close(read_fd)
        if not ready(self.kind) or stop_requested or self.xorg.poll() is not None:
            raise RuntimeError("browser precondition changed")
        user = pwd.getpwuid(self.uid).pw_name
        environment = COMMON_ENV | {
            "HOME": str(home), "USER": user, "LOGNAME": user,
            "XDG_CONFIG_HOME": str(home / ".config"), "XDG_CACHE_HOME": str(home / ".cache"),
            "XDG_DATA_HOME": str(home / ".local/share"), "XDG_RUNTIME_DIR": str(home / "runtime"),
            "DISPLAY": DISPLAY, "XAUTHORITY": str(client_auth),
            "GDK_BACKEND": "x11", "MOZ_ENABLE_WAYLAND": "0",
            "LIBGL_ALWAYS_SOFTWARE": "1",
        }
        self.manager = self.run_client("window manager", [TWM, "-f", CONF / "twmrc"], environment, home)
        time.sleep(0.35)
        self.poll_children()
        if self.manager.poll() is not None and self.xorg.poll() is None and firewall_ready():
            log("Privacy browser: retro window manager failed; retrying its packaged default.")
            self.startup_diagnostics()
            self.manager = self.run_client("window manager", [TWM], environment, home)
            time.sleep(0.35)
        if reason := self.failure():
            self.startup_diagnostics()
            raise RuntimeError(reason)
        command, settings, cwd = browser_command(self.kind, profile)
        # A dedicated local session bus and fresh RAM machine ID support
        # Firefox without a systemd desktop. This does not open an IP socket.
        self.browser = self.run_client("browser", [DBUS_SESSION, "--", *command], environment | settings, cwd)
        deadline = time.monotonic() + 2
        while time.monotonic() < deadline:
            if reason := self.failure():
                self.startup_diagnostics()
                raise RuntimeError(reason)
            time.sleep(0.1)
        self.launch_complete = True
        self.launch_output.clear()

    def ended(self):
        return self.failure() is not None

    def close(self):
        for proc in (self.browser, self.manager, self.xorg):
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
    for setting in ("xorg.conf", "twmrc"):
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
                        kind = request(client)
                        if kind is None:
                            send(client, b"ERR denied\n")
                            continue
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
                        session = Session(kind, work)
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
