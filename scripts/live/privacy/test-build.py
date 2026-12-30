#!/usr/bin/env python3
"""Build-input and boot-gating checks only; never builds an ISO or sets up networking."""
import importlib.util
import io
import os
from pathlib import Path
import subprocess
import shutil
import stat
import tarfile
import tempfile
import unittest

here = Path(__file__).resolve().parent
repo = here.parents[2]
spec = importlib.util.spec_from_file_location("install_tbb", here / "install-tor-browser.py")
installer = importlib.util.module_from_spec(spec)
spec.loader.exec_module(installer)


class PrivacyBuild(unittest.TestCase):
    def archive(self, path, items):
        with tarfile.open(path, "w:xz") as package:
            for name, data in items:
                member = tarfile.TarInfo(name)
                member.mode = 0o755
                if isinstance(data, str):
                    member.type = tarfile.SYMTYPE
                    member.linkname = data
                    package.addfile(member)
                else:
                    member.size = len(data)
                    package.addfile(member, io.BytesIO(data))

    def test_help_and_fail_before_privileged_build_work(self):
        result = subprocess.run([repo / "build.sh", "--help"], text=True, capture_output=True)
        self.assertEqual(result.returncode, 0)
        self.assertIn("LIVE_TOR_BROWSER_ARCHIVE", result.stdout)
        env = {**os.environ, "LIVE_PRIVACY": "invalid"}
        result = subprocess.run([repo / "build.sh"], env=env, text=True, capture_output=True)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("LIVE_PRIVACY must be 0 or 1", result.stderr)

    def test_update_sources_are_scoped(self):
        stage=(here/"stage-root.sh").read_text()
        for host in ("deb.torproject.org", "repo.i2pd.xyz", "repo.librewolf.net"):
            self.assertIn(host,stage)
        self.assertIn('APT::Update::Error-Mode "any"',stage)
        self.assertIn('signed-by=',stage)
        self.assertIn('fetch-tor-browser.py',stage)
        pins=(here/"upstream.preferences").read_text()
        self.assertIn('Pin-Priority: -1',pins)

    def test_minimal_image_includes_indexed_core_fonts(self):
        stage = (here / "stage-root.sh").read_text()
        self.assertIn("xfonts-base xfonts-75dpi", stage)
        self.assertIn("for directory in misc 75dpi", stage)
        self.assertIn("for index in fonts.dir fonts.alias", stage)
        self.assertIn('[[ -s "$root/usr/share/fonts/X11/$directory/$index" ]]', stage)

    def test_bootstrap_keyrings_are_traversable_with_private_build_tree(self):
        # Exercise the actual stage and its setup hook, without downloads or
        # creating a namespace. Modes represent the unrelated mapped/sqv UID.
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            source = base / "stage"
            source.mkdir()
            for name in ("stage-root.sh", "upstream.preferences", "assert-current.sh"):
                shutil.copy2(here / name, source / name)
            (source / "fetch-tor-browser.py").write_text(
                'import pathlib, sys\n'
                'archive = pathlib.Path(sys.argv[1]) / "test.tar.xz"\n'
                'archive.touch(); archive.with_suffix(".xz.asc").touch()\n'
                'print(archive)\n')
            upstream = source / "upstream-apt.sh"
            upstream.write_text('#!/bin/sh\n'
                                'for vendor in tor librewolf i2pd; do\n'
                                '  printf public > "$1/$vendor.gpg"\n'
                                '  chmod 0644 "$1/$vendor.gpg"\n'
                                'done\n')
            upstream.chmod(0o755)
            work = base / "private-work"
            work.mkdir(mode=0o700)
            root = base / "root"
            root.mkdir()
            bins = base / "bin"
            bins.mkdir()
            # The fixture stops before any real verification or extraction.
            for name in ("gpg", "gpgv", "dpkg-query", "openssl", "curl"):
                stub = bins / name
                stub.write_text("#!/bin/sh\nexit 77\n")
                stub.chmod(0o755)
            captured = base / "key-dir"
            mm = bins / "mmdebstrap"
            mm.write_text("""#!/usr/bin/env python3
import os, pathlib, stat, subprocess, sys
keys = pathlib.Path(os.environ["PLAUSIBLE_APT_KEYS"])
pathlib.Path(os.environ["CAPTURED_KEYS"]).write_text(str(keys))
assert keys.parent == pathlib.Path("/tmp")
for parent in (keys, *keys.parents):
    assert parent.stat().st_mode & stat.S_IXOTH, str(parent)
for item in keys.glob("*.gpg"):
    assert item.stat().st_mode & stat.S_IROTH, str(item)
assert len(list(keys.glob("*.gpg"))) == 3
target = pathlib.Path(os.environ["TEST_GUEST"])
hook = next(v.partition("=")[2] for v in sys.argv if v.startswith("--setup-hook="))
subprocess.run(["sh", "-ec", hook, "fixture", str(target)], check=True)
copied = target / keys.relative_to("/")
assert copied.stat().st_mode & stat.S_IXOTH
for item in copied.glob("*.gpg"):
    assert stat.S_IMODE(item.stat().st_mode) == 0o644
    assert item.read_text() == "public"
assert len(list(copied.glob("*.gpg"))) == 3
assert stat.S_IMODE((copied / "assert-current.sh").stat().st_mode) == 0o755
sys.exit(42)
""")
            mm.chmod(0o755)
            env = {**os.environ, "PATH": str(bins) + ":" + os.environ["PATH"],
                   "CAPTURED_KEYS": str(captured), "TEST_GUEST": str(root)}
            for name in ("LIVE_TOR_BROWSER_ARCHIVE", "LIVE_TOR_BROWSER_SIGNATURE"):
                env.pop(name, None)
            result = subprocess.run([source / "stage-root.sh", root, work, base / "manifest"],
                                    capture_output=True, text=True, env=env)
            self.assertEqual(result.returncode, 42, result.stdout + result.stderr)
            self.assertEqual(stat.S_IMODE(work.stat().st_mode), 0o700)
            self.assertFalse(Path(captured.read_text()).exists(),
                             "Temporary public key directory must be removed on failure")

    def test_librewolf_policy_merge_preserves_vendor_defaults_and_enforces_route(self):
        import json
        vendor = {"policies": {
            "AIControls": {"SmartWindow": {"Value": "blocked"}},
            "ExtensionSettings": {"uBlock0@raymondhill.net": {"installation_mode": "normal_installed"}},
            "FirefoxHome": {"Weather": False, "Stories": False},
            "HttpsOnlyMode": "enabled",
            "Homepage": {"URL": "https://example.com", "Additional": ["https://example.net"]},
            "Proxy": {"Mode": "none", "SOCKSProxy": "other.invalid:1", "Passthrough": "<local>"},
            "WebsiteFilter": {"Block": [], "Exceptions": ["http://example.com/*"]},
            "Preferences": {"unrelated.vendor.pref": {"Value": True, "Status": "locked"}}
        }}
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            original = base / "vendor.json"
            original.write_text(json.dumps(vendor))
            merged = base / "merged.json"
            subprocess.run(["python3", "-I", "-B", here / "merge-librewolf-policy.py",
                            original, here / "browser/i2p-policies.json", merged], check=True)
            result = json.loads(merged.read_text())["policies"]
            expected = json.loads((here / "browser/i2p-policies.json").read_text())["policies"]
            self.assertEqual(result["Proxy"], expected["Proxy"])
            self.assertEqual(result["WebsiteFilter"], expected["WebsiteFilter"])
            self.assertEqual(result["HttpsOnlyMode"], "disallowed")
            self.assertEqual(result["Homepage"], expected["Homepage"])
            for name in ("ExtensionSettings", "AIControls"):
                self.assertEqual(result[name], vendor["policies"][name])
            self.assertFalse(result["FirefoxHome"]["Weather"])
            self.assertFalse(result["FirefoxHome"]["Stories"])
            self.assertEqual(result["Preferences"]["unrelated.vendor.pref"],
                             vendor["policies"]["Preferences"]["unrelated.vendor.pref"])
            self.assertEqual(result["Preferences"]["network.proxy.failover_direct"], {"Value": False, "Status": "locked"})

    def test_installed_upstream_candidate_guard(self):
        with tempfile.TemporaryDirectory() as tmp:
            fake=Path(tmp)
            (fake/"dpkg-query").write_text('#!/bin/sh\nprintf 8.7.6\n')
            (fake/"apt-cache").write_text("""#!/bin/sh
case "$1" in
 policy) printf '  Candidate: %s\n' "${CANDIDATE:-8.7.6}";;
 madison)
  case "$2" in tor) origin=https://deb.torproject.org/torproject.org;; i2pd) origin=https://repo.i2pd.xyz/debian;; librewolf) origin=https://repo.librewolf.net;; esac
  printf '%s | 8.7.6 | %s stable/main amd64 Packages\n' "$2" "${ORIGIN:-$origin}";;
esac
""")
            for f in fake.iterdir(): f.chmod(0o755)
            env={**os.environ,"PATH":str(fake)+":"+os.environ["PATH"]}
            args=["sh",here/"assert-current.sh"]
            self.assertEqual(subprocess.run(args,env=env,capture_output=True).returncode,0)
            self.assertNotEqual(subprocess.run(args,env={**env,"CANDIDATE":"9.0"},capture_output=True).returncode,0)
            self.assertNotEqual(subprocess.run(args,env={**env,"ORIGIN":"https://deb.debian.org/debian"},capture_output=True).returncode,0)

    def test_broker_waits_for_root_firewall_marker(self):
        init = (repo / "scripts/live/init").read_text()
        mark = "/run/plausible-privacy/firewall-ready"
        self.assertLess(init.index("/etc/plausible-privacy/net-init &"), init.index("start_broker", init.index("/etc/plausible-privacy/net-init &")))
        self.assertLess(init.index("while [ ! -f " + mark + " ]"), init.index("/etc/plausible-privacy/browser/broker.py"))
        self.assertNotIn("udhcpc", init)

    def test_offline_recovery_does_not_request_privacy_network(self):
        grub = (repo / "scripts/live/grub.cfg").read_text()
        recovery = grub.split('menuentry "PlausibleOS Live (offline recovery)"', 1)[1].split("}", 1)[0]
        self.assertNotIn("@PRIVACY@", recovery)
        self.assertNotIn("plausible.privacy=1", recovery)
        init = (repo / "scripts/live/init").read_text()
        marker = '*" plausible.privacy=1 "*)'
        self.assertLess(init.index(marker), init.index("/etc/plausible-privacy/net-init &"))
        self.assertIn("grant_live_devices", init)
        self.assertIn("Restarting in 5 seconds", init)

    def test_extraction_rejects_wrong_roots_links_and_architecture(self):
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            archive = base / "browser.tar.xz"
            self.archive(archive, [("tor-browser/../../outside", b"bad")])
            with self.assertRaisesRegex(ValueError, "Unexpected"):
                installer.unpack(archive, base / "bad-root")
            self.archive(archive, [("tor-browser/Browser/start-tor-browser", "/bin/sh")])
            with self.assertRaises(tarfile.FilterError):
                installer.unpack(archive, base / "bad-link")
            self.archive(archive, [("tor-browser/Browser/start-tor-browser", b"script"),
                                   ("tor-browser/Browser/firefox.real", b"not an executable")])
            with self.assertRaisesRegex(ValueError, "x86-64"):
                installer.unpack(archive, base / "bad-platform")

    def test_signed_private_bundle_is_accessible_to_unrelated_browser_uid(self):
        # Reproduce owner-only upstream archive modes. The cpio is root-owned
        # while the broker launches the browser with a different UID and GID.
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            archive = base / "browser.tar.xz"
            elf = b"\x7fELF\x02\x01" + b"\0" * 12 + b"\x3e\x00"
            with tarfile.open(archive, "w:xz") as package:
                for name in ("tor-browser", "tor-browser/Browser", "tor-browser/Browser/TorBrowser"):
                    member = tarfile.TarInfo(name)
                    member.type = tarfile.DIRTYPE
                    member.mode = 0o700
                    package.addfile(member)
                for name, data, mode in (
                        ("start-tor-browser", b"#!/bin/sh\nexit 0\n", 0o700),
                        ("firefox.real", elf, 0o700),
                        ("TorBrowser/config.ini", b"configuration", 0o600)):
                    member = tarfile.TarInfo("tor-browser/Browser/" + name)
                    member.mode = mode
                    member.size = len(data)
                    package.addfile(member, io.BytesIO(data))
                link = tarfile.TarInfo("tor-browser/Browser/launcher")
                link.type = tarfile.SYMTYPE
                link.linkname = "start-tor-browser"
                package.addfile(link)
            installer.unpack(archive, base / "good")
            bundle = base / "good/tor-browser"
            browser = bundle / "Browser"
            for directory in (bundle, browser, browser / "TorBrowser"):
                self.assertEqual(stat.S_IMODE(directory.stat().st_mode), 0o755)
            for executable in ("start-tor-browser", "firefox.real"):
                self.assertEqual(stat.S_IMODE((browser / executable).stat().st_mode), 0o755)
            self.assertEqual(stat.S_IMODE((browser / "TorBrowser/config.ini").stat().st_mode), 0o644)
            self.assertTrue((browser / "launcher").is_symlink())
            self.assertEqual((browser / "launcher").readlink(), Path("start-tor-browser"))
            def mapped(map_name, identity):
                return any(start <= identity < start + count
                           for start, _, count in
                           (map(int, line.split()) for line in Path("/proc/self/" + map_name).read_text().splitlines()))
            if os.geteuid() == 0 and mapped("uid_map", 1103) and mapped("gid_map", 1103):
                base.chmod(0o755)
                result = subprocess.run([browser / "start-tor-browser"], cwd=browser,
                                        user=1103, group=1103, extra_groups=(),
                                        capture_output=True, text=True)
                self.assertEqual(result.returncode, 0, result.stderr)

    def test_signed_bundle_expected_layout_after_verification(self):
        # Tests archive layout only. install() additionally calls gpgv before unpack().
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            archive = base / "browser.tar.xz"
            valid_elf_header = b"\x7fELF\x02\x01" + b"\0" * 12 + b"\x3e\x00"
            self.archive(archive, [("tor-browser/Browser/start-tor-browser", b"script"),
                                   ("tor-browser/Browser/firefox.real", valid_elf_header)])
            installer.unpack(archive, base / "good")
            self.assertTrue((base / "good/tor-browser/Browser/firefox.real").exists())


if __name__ == "__main__":
    unittest.main()
