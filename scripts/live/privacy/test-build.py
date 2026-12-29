#!/usr/bin/env python3
"""Build-input and boot-gating checks only; never builds an ISO or sets up networking."""
import importlib.util
import io
import os
from pathlib import Path
import subprocess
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
        for host in ("deb.torproject.org", "repo.i2pd.xyz", "packages.mozilla.org"):
            self.assertIn(host,stage)
        self.assertIn('APT::Update::Error-Mode "any"',stage)
        self.assertIn('signed-by=',stage)
        self.assertIn('fetch-tor-browser.py',stage)
        pins=(here/"upstream.preferences").read_text()
        self.assertIn('Pin-Priority: -1',pins)

    def test_installed_upstream_candidate_guard(self):
        with tempfile.TemporaryDirectory() as tmp:
            fake=Path(tmp)
            (fake/"dpkg-query").write_text('#!/bin/sh\nprintf 8.7.6\n')
            (fake/"apt-cache").write_text("""#!/bin/sh
case "$1" in
 policy) printf '  Candidate: %s\n' "${CANDIDATE:-8.7.6}";;
 madison)
  case "$2" in tor) origin=https://deb.torproject.org/torproject.org;; i2pd) origin=https://repo.i2pd.xyz/debian;; firefox-esr) origin=https://packages.mozilla.org/apt;; esac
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
        self.assertLess(init.index("/etc/plausible-privacy/net-init &"), init.index(mark))
        self.assertLess(init.index("if [ -f " + mark + " ]"), init.index("/etc/plausible-privacy/browser/broker.py"))
        self.assertNotIn("udhcpc", init)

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
