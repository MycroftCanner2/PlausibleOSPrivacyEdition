"""Unit tests for the fixed-action interface; no listener, network, or Xorg."""
import json
from pathlib import Path
import socket
import struct
import tempfile
import unittest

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
                       [b"i2p"], [b"tor\n"], [b"TO", b"R\n", b""]]:
            self.assertIsNone(request(FakeClient(1000, chunks)))

    def test_tor_is_the_pinned_bundle_not_firefox(self):
        profile = Path("/run/plausible-privacy/test/profile")
        command, env, cwd = browser_command("tor", profile)
        self.assertEqual(command[0], str(TOR / "start-tor-browser"))
        self.assertEqual(env["TOR_SKIP_LAUNCH"], "1")
        self.assertEqual(env["TOR_SOCKS_HOST"], "127.0.0.1")
        self.assertEqual(env["TOR_SOCKS_PORT"], str(PORTS["tor"]))
        self.assertEqual(cwd, TOR)
        self.assertEqual(command[command.index("--profile") + 1], str(profile))
        i2p, extra, _ = browser_command("i2p", profile)
        self.assertEqual(i2p[0], "/usr/bin/firefox-esr")
        self.assertEqual(extra, {})
        self.assertNotEqual(BROWSER_UIDS["tor"], BROWSER_UIDS["i2p"])
        with self.assertRaises(ValueError):
            browser_command("../bash", profile)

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
        self.assertEqual(doc["WebsiteFilter"]["Exceptions"], ["http://*.i2p/*", "https://*.i2p/*"])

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
