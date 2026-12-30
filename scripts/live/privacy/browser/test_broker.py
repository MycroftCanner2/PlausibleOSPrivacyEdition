"""Unit tests for the fixed-action interface; local sockets only, no external network or Xorg."""
import json
import os
import re
from pathlib import Path
import socket
import struct
import subprocess
import sys
import threading
import tempfile
import unittest
import xml.etree.ElementTree as ET
from unittest.mock import patch
from types import SimpleNamespace
import broker

from broker import (
    ACTIONS, BROWSER_UIDS, PORTS, TOR, browser_command, parse_capabilities, request, xorg_input_config,
)


class FakeClient:
    def __init__(self, uid, chunks):
        self.uid = uid
        self.chunks = iter(chunks)

    def settimeout(self, duration):
        assert duration < 1

    def getsockopt(self, level, option, size):
        assert (level, option, size) == (socket.SOL_SOCKET, socket.SO_PEERCRED, 12)
        return struct.pack("=iII", 867, self.uid, self.uid)

    def recv(self, size):
        data = next(self.chunks, None)
        if data is None:
            raise TimeoutError
        assert len(data) <= size
        return data


class BrowserBrokerTests(unittest.TestCase):
    def test_only_desktop_may_make_requests(self):
        for uid in [0, 1101, 1102, 1103, 1104, 2000]:
            self.assertIsNone(request(FakeClient(uid, [b"tor\n", b""])))

    def test_exact_single_action(self):
        for payload, kind in ACTIONS.items():
            self.assertEqual(request(FakeClient(1000, [payload[:1], payload[1:], b""])), kind)
        for chunks in [[b""], [b"i2p\n", b"x"], [b"tor\n", b"\n"], [b"root\n"],
                       [b"i2p"], [b"tor\n"], [b"TO", b"R\n", b""], [b"tor classic\n", b"x"], [b"i2p ../dark\n", b""], [b"tor light\n", b""]]:
            self.assertIsNone(request(FakeClient(1000, chunks)))

    def test_tor_is_the_pinned_bundle_not_firefox(self):
        profile = Path("/run/plausible-privacy/test/profile")
        command, env, cwd = browser_command("tor", profile)
        self.assertEqual(command[0], str(TOR / "start-tor-browser"))
        self.assertEqual(env["TOR_PROVIDER"], "none")
        self.assertEqual(env["TOR_SKIP_LAUNCH"], "1")
        self.assertEqual(env["TOR_SKIP_CONTROLPORTTEST"], "1")
        self.assertEqual(env["TOR_SOCKS_HOST"], "127.0.0.1")
        self.assertEqual(env["TOR_SOCKS_PORT"], str(PORTS["tor"]))
        self.assertEqual(cwd, TOR)
        self.assertEqual(command[command.index("--profile") + 1], str(profile))
        i2p, extra, _ = browser_command("i2p", profile)
        self.assertEqual(i2p[0], "/usr/bin/librewolf")
        self.assertEqual(extra, {})
        self.assertEqual(i2p[-1], broker.I2P_START.as_uri())
        self.assertEqual(command[-1], "about:blank")
        self.assertNotEqual(BROWSER_UIDS["tor"], BROWSER_UIDS["i2p"])
        with self.assertRaises(ValueError):
            browser_command("../bash", profile)

    def test_tor_probe_checks_a_real_local_socks_greeting(self):
        for response, expected in ((b"\x05\x00", 0), (b"\x05\x02", 0),
                                   (b"\x05\xff", 1), (b"OK", 1), (b"", 1)):
            received = []
            with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as server:
                server.bind(("127.0.0.1", 0))
                server.listen()
                server.settimeout(3)
                port = server.getsockname()[1]
                def respond():
                    with server.accept()[0] as client:
                        client.settimeout(3)
                        with client.makefile("rb") as greeting:
                            received.append(greeting.read(4))
                            client.sendall(response)
                            client.shutdown(socket.SHUT_WR)
                            received.append(greeting.read())
                worker = threading.Thread(target=respond)
                worker.start()
                result = subprocess.run([sys.executable, "-I", "-B", "-c",
                                         broker.TOR_SOCKS_PROBE, str(port)], timeout=3)
                worker.join(timeout=4)
                self.assertFalse(worker.is_alive())
                self.assertEqual(result.returncode, expected)
                # No DNS, hostname, network request or SOCKS authentication
                # payload leaves the probe; only local method negotiation.
                self.assertEqual(received, [b"\x05\x02\x00\x02", b""])

    def test_tor_probe_runs_under_browser_uid_and_fails_closed(self):
        with patch.object(broker.subprocess, "run", return_value=SimpleNamespace(returncode=0)) as run:
            self.assertTrue(broker.probe_tor_socks())
            self.assertEqual(run.call_args.kwargs["user"], BROWSER_UIDS["tor"])
            self.assertEqual(run.call_args.kwargs["group"], BROWSER_UIDS["tor"])
            self.assertEqual(run.call_args.kwargs["extra_groups"], ())
            self.assertEqual(run.call_args.args[0][-1], "9050")
        with patch.object(broker.subprocess, "run", side_effect=subprocess.TimeoutExpired("probe", 3)):
            self.assertFalse(broker.probe_tor_socks())
        session = broker.Session("tor", Path("/does-not-exist"))
        with patch.object(broker, "probe_tor_socks", return_value=False):
            with self.assertRaisesRegex(RuntimeError, "Tor SOCKS listener"):
                session.launch()

    def test_browser_bundle_preflight_checks_unrelated_uid_access(self):
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            base.chmod(0o755)
            directory = base / "Browser"
            directory.mkdir(mode=0o755)
            launcher = directory / "start-tor-browser"
            launcher.write_text("#!/bin/sh\nexit 0\n")
            launcher.chmod(0o700)
            # The fixture belongs to the test runner rather than root.
            # Check actual modes without claiming elevated test privileges.
            with patch.object(broker, "trusted_path", return_value=True):
                self.assertFalse(broker.trusted_public_path(launcher, executable=True))
                launcher.chmod(0o755)
                self.assertTrue(broker.trusted_public_path(launcher, executable=True))
                directory.chmod(0o700)
                self.assertFalse(broker.trusted_public_path(launcher, executable=True))

    def test_chrome_theme_preserves_vendor_profile_and_is_scoped(self):
        for theme in broker.THEMES:
            with tempfile.TemporaryDirectory() as tmp:
                profile = Path(tmp)
                chrome = profile / "chrome"
                chrome.mkdir()
                (chrome / "userChrome.css").write_text("/* upstream chrome */\n")
                (profile / "user.js").write_text('user_pref("privacy.resistFingerprinting", true);\n')
                (profile / "userContent.css").write_text("/* upstream content */")
                source = Path(__file__).with_name(broker.THEMES[theme][0])
                broker.install_chrome(profile, source)
                self.assertIn("/* upstream chrome */", (chrome / "userChrome.css").read_text())
                self.assertIn(source.read_text(), (chrome / "userChrome.css").read_text())
                self.assertIn('user_pref("privacy.resistFingerprinting", true);', (profile / "user.js").read_text())
                self.assertIn('user_pref("toolkit.legacyUserProfileCustomizations.stylesheets", true);',
                              (profile / "user.js").read_text())
                self.assertEqual((profile / "userContent.css").read_text(), "/* upstream content */")
                self.assertIn('@-moz-document url("chrome://browser/content/browser.xhtml")', source.read_text())
                for forbidden in ("@import", "http://", "https://", "min-width:", "min-height:",
                                  "font-size:", "display:", "visibility:", "zoom:", "#appcontent", "#identity-box"):
                    self.assertNotIn(forbidden, source.read_text())
        self.assertEqual(broker.ACTIONS[b"tor classic\n"], ("tor", "classic"))
        self.assertEqual(broker.ACTIONS[b"i2p\n"], ("i2p", "dark"))

    def test_theme_colors_keep_browser_text_legible(self):
        def luminance(color):
            rgb = [int(color[i:i+2], 16) / 255 for i in (0, 2, 4)]
            linear = [v / 12.92 if v <= 0.04045 else ((v + 0.055) / 1.055) ** 2.4 for v in rgb]
            return sum(v * w for v, w in zip(linear, (0.2126, 0.7152, 0.0722)))
        for css_name, *_ in broker.THEMES.values():
            css = Path(__file__).with_name(css_name).read_text()
            palette = dict(re.findall(r"--po-([a-z-]+): #([0-9a-f]{6});", css))
            for fg, bg in (("text", "field"), ("text", "toolbar"), ("text", "surface"),
                           ("muted", "field"), ("selected-text", "selected")):
                high, low = sorted((luminance(palette[fg]), luminance(palette[bg])), reverse=True)
                self.assertGreaterEqual((high + 0.05) / (low + 0.05), 4.5, (css_name, fg, bg))
            for key, value in (("toolbar-field-text-color-focus", "text"),
                               ("toolbar-field-border-color-focus", "selected"),
                               ("urlbarview-background-color-selected", "selected"),
                               ("urlbarview-text-color-selected", "selected-text")):
                self.assertIn(f"--{key}: var(--po-{value}) !important;", css)

    def test_themes_declare_every_core_bitmap_font(self):
        # TWM falls back to "variable" for omitted font settings; Debian
        # minbase previously installed misc but not the Helvetica aliases.
        for _, (_, config, _, _) in broker.THEMES.items():
            theme = Path(__file__).with_name(config).read_text()
            for name in ("TitleFont", "MenuFont", "IconFont", "IconManagerFont", "ResizeFont"):
                self.assertIn(f'{name} "fixed"', theme.splitlines())
            self.assertIn('UsePPosition "on"', theme.splitlines())
            self.assertIn('DontMoveOff', theme.splitlines())
            self.assertIn('RightTitleButton ":resize" = f.fullzoom', theme.splitlines())
            self.assertIn('"F10" = m : all : f.fullzoom', theme.splitlines())
        xorg = Path(__file__).with_name("xorg.conf").read_text()
        for path in ("/usr/share/fonts/X11/misc", "/usr/share/fonts/X11/75dpi", "built-ins"):
            self.assertIn(f'FontPath "{path}"', xorg)

    def test_x11_ready_requires_root_server_identity_and_correct_protocol(self):
        cookie = bytes(range(16))
        packet = broker.x11_setup_request(cookie)
        self.assertEqual(struct.unpack("<BBHHHHH", packet[:12]), (ord("l"), 0, 11, 0, 18, 16, 0))
        self.assertEqual(packet[12:30], b"MIT-MAGIC-COOKIE-1")
        self.assertEqual(packet[32:], cookie)
        proc = SimpleNamespace(pid=42, poll=lambda: None)
        class Probe:
            def __init__(self, uid, pid):
                self.uid, self.pid, self.sent = uid, pid, []
                self.reply = iter([b"\x01\x00", b"\x0b\x00\x00\x00\x00\x00"])
            def __enter__(self): return self
            def __exit__(self, *args): return False
            def settimeout(self, value): pass
            def connect(self, path): self.path = path
            def getsockopt(self, *args): return struct.pack("=iII", self.pid, self.uid, 0)
            def sendall(self, data): self.sent.append(data)
            def recv(self, amount): return next(self.reply, b"")
        for uid, pid, accepted in [(0, 42, True), (1000, 42, False), (0, 43, False)]:
            probe = Probe(uid, pid)
            with patch.object(broker.socket, "socket", return_value=probe):
                self.assertEqual(broker.await_display(proc, cookie, timeout=0.1), accepted)
            self.assertEqual(probe.sent, [packet] if accepted else [])
            self.assertEqual(probe.path, "/tmp/.X11-unix/X9")

    def test_launch_failure_reports_exact_child_and_firewall_state(self):
        session = broker.Session("i2p", Path("/tmp/unused"))
        def child(code):
            return SimpleNamespace(stdout=None, poll=lambda: code, returncode=code)
        session.xorg = child(None)
        session.manager = child(1)
        with patch.object(broker, "firewall_ready", return_value=True):
            self.assertEqual(session.failure(), "window manager exited with status 1")
            session.manager = child(None)
            session.browser = child(127)
            self.assertEqual(session.failure(), "browser exited with status 127")
            session.browser = child(None)
            self.assertIsNone(session.failure())
        with patch.object(broker, "firewall_ready", return_value=False):
            self.assertEqual(session.failure(), "privacy firewall is unavailable")

    def test_launch_capture_is_bounded_and_discarded_after_start(self):
        session = broker.Session("i2p", Path("/tmp/unused"))
        reader, writer = os.pipe()
        try:
            os.set_blocking(reader, False)
            os.write(writer, b"x" * 6000)
            with os.fdopen(reader, "rb") as stream:
                reader = None
                proc = SimpleNamespace(stdout=stream)
                session.drain("browser", proc)
                self.assertEqual(len(session.launch_output["browser"]), 4096)
                session.launch_output.clear()
                session.launch_complete = True
                os.write(writer, b"discard")
                session.drain("browser", proc)
                self.assertFalse(session.launch_output)
        finally:
            if reader is not None:
                os.close(reader)
            os.close(writer)

    def test_browser_window_readiness_uses_restricted_fit_helper(self):
        session = broker.Session("i2p", Path("/tmp/unused"))
        for status, expected in ((0, True), (1, False), (2, True), (3, False)):
            with patch.object(broker.subprocess, "run",
                              return_value=SimpleNamespace(returncode=status)) as query:
                self.assertEqual(session.visible_browser({}, Path("/tmp")), expected)
                self.assertEqual(query.call_args.kwargs["user"], BROWSER_UIDS["i2p"])
                self.assertEqual(query.call_args.kwargs["group"], BROWSER_UIDS["i2p"])
                self.assertEqual(query.call_args.args[0][-1], broker.FIT_WINDOW)
                self.assertIn("--no-new-privs", query.call_args.args[0])
                self.assertIn("-I", query.call_args.args[0])
        with patch.object(broker.subprocess, "run", side_effect=OSError):
            self.assertFalse(session.visible_browser({}, Path("/tmp")))

    def test_browser_launch_reports_success_only_when_mapped(self):
        session = broker.Session("i2p", Path("/tmp/unused"))
        with patch.object(session, "failure", return_value=None), patch.object(
                session, "visible_browser", side_effect=[False, True]) as visible, patch.object(
                broker.time, "sleep"):
            session.await_browser_window({}, Path("/tmp"), timeout=1)
            self.assertEqual(visible.call_count, 2)
        with patch.object(session, "failure", return_value=None), patch.object(
                session, "visible_browser", return_value=False), patch.object(
                broker.time, "monotonic", side_effect=[0, 0.5, 1]), patch.object(
                broker.time, "sleep"), patch.object(session, "startup_diagnostics"):
            with self.assertRaisesRegex(RuntimeError, "did not become visible"):
                session.await_browser_window({}, Path("/tmp"), timeout=1)
        session.notice = SimpleNamespace(poll=lambda: 10)
        with patch.object(session, "failure", return_value=None), patch.object(
                session, "visible_browser") as visible:
            with self.assertRaisesRegex(RuntimeError, "launch cancelled"):
                session.await_browser_window({}, Path("/tmp"), timeout=1)
            visible.assert_not_called()

    def test_private_system_bus_has_no_service_activation_or_ip_listener(self):
        config = ET.parse(Path(__file__).with_name("system-bus.conf")).getroot()
        self.assertEqual(config.findtext("type"), "system")
        self.assertEqual(config.findtext("auth"), "EXTERNAL")
        self.assertEqual(config.findtext("listen"), "unix:path=/run/plausible-privacy/disabled-system-bus")
        for tag in ("servicedir", "standard_system_servicedirs", "include", "includedir"):
            self.assertIsNone(config.find(tag), tag)
        policy = config.find("policy")
        self.assertEqual({item.get("user") for item in policy.findall("allow") if item.get("user")},
                         {"root", "torbrowser", "i2pbrowser"})
        self.assertEqual([item.get("send_destination") for item in policy.findall("allow")
                          if item.get("send_destination")], ["org.freedesktop.DBus"])
        self.assertTrue(any(item.get("own") == "*" for item in policy.findall("deny")))

    def test_firefox_policy_stays_local_and_locked(self):
        doc = json.loads(Path(__file__).with_name("i2p-policies.json").read_bytes())["policies"]
        port = PORTS["i2p"]
        proxy = doc["Proxy"]
        self.assertEqual(proxy["Mode"], "manual")
        self.assertIs(proxy["Locked"], True)
        self.assertEqual(proxy["HTTPProxy"], f"127.0.0.1:{port}")
        self.assertEqual(proxy["SSLProxy"], f"127.0.0.1:{port}")
        self.assertEqual(proxy["Passthrough"], "")
        self.assertIs(doc["Preferences"]["network.proxy.failover_direct"]["Value"], False)
        self.assertIs(doc["Preferences"]["media.peerconnection.enabled"]["Value"], False)
        self.assertIs(doc["Preferences"]["dom.security.https_first"]["Value"], False)
        self.assertIs(doc["Preferences"]["dom.security.https_only_mode"]["Value"], False)
        self.assertEqual(doc["DNSOverHTTPS"], {"Enabled": False, "Locked": True})
        self.assertEqual(doc["WebsiteFilter"]["Block"], ["<all_urls>"])
        self.assertEqual(doc["WebsiteFilter"]["Exceptions"], ["http://*.i2p/*", "https://*.i2p/*", broker.I2P_START.as_uri()])
        self.assertEqual(doc["Homepage"], {"URL": broker.I2P_START.as_uri(), "Locked": True, "StartPage": "homepage"})
        self.assertEqual(doc["Preferences"]["keyword.enabled"], {"Value": False, "Status": "locked"})
        start = Path(__file__).with_name("i2p-start.html").read_text()
        self.assertIn("I2P network only", start)
        self.assertIn("default-src 'none'", start)
        self.assertNotIn('src="http', start)
        self.assertNotIn('href="http', start)

    def test_input_bitmasks_use_native_64_bit_word_boundaries(self):
        self.assertEqual(parse_capabilities("1 0 0 0 0"), 1 << 256)
        self.assertEqual(parse_capabilities("10000 0 0 0 0"), 1 << 272)
        self.assertEqual(parse_capabilities("3\n"), 3)
        self.assertEqual(parse_capabilities("foo 0"), 0)


    def test_event_devices_become_static_xorg_input(self):
        with tempfile.TemporaryDirectory() as name:
            root = Path(name)
            sys, dev = root / "input-sysfs", root / "input-devices"
            sys.mkdir()
            dev.mkdir()
            for event, keys, rel in (
                ("event0", f"{(1 << 30) | (1 << 44):x}", "0"),
                ("event1", "10000 0 0 0 0", "3"),
            ):
                capabilities = sys / event / "device/capabilities"
                capabilities.mkdir(parents=True)
                for item, value in (("key", keys), ("rel", rel), ("abs", "0")):
                    (capabilities / item).write_text(value)
                # Only the inode type is inspected: no device content is read.
                (dev / event).symlink_to("/dev/null")
            config = xorg_input_config(sys, dev)
            self.assertIn('InputDevice "live-event0" "CoreKeyboard"', config)
            self.assertIn('InputDevice "live-event1" "CorePointer"', config)
            (dev / "event1").unlink()
            with self.assertRaises(RuntimeError):
                xorg_input_config(sys, dev)


if __name__ == "__main__":
    unittest.main()
