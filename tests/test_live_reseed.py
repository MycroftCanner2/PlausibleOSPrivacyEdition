"""Offline SU3 verification, install, and Tor-only transport contract tests."""
import hashlib
import importlib.util
import io
import os
from pathlib import Path
import struct
import subprocess
import tempfile
import time
import unittest
from unittest.mock import patch
import zipfile

CONFIG = Path(os.environ.get(
    "PRIVACY_TEST_CONFIG", Path(__file__).resolve().parents[1] / "scripts/live/privacy"
))
spec = importlib.util.spec_from_file_location("live_reseed", CONFIG / "reseed.py")
reseed = importlib.util.module_from_spec(spec)
spec.loader.exec_module(reseed)
build_spec = importlib.util.spec_from_file_location("build_reseed", CONFIG / "fetch-i2p-build-seed.py")
build_reseed = importlib.util.module_from_spec(build_spec)
build_spec.loader.exec_module(build_reseed)


class Reseed(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.tmp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(cls.tmp.cleanup)
        cls.root = Path(cls.tmp.name)
        cls.key = cls.root / "key.pem"
        cls.signer = "test@example.org"
        cert = cls.root / "test_at_example.org.crt"
        subprocess.run(
            ["/usr/bin/openssl", "req", "-x509", "-newkey", "rsa:4096", "-nodes",
             "-days", "1", "-subj", "/CN=test@example.org",
             "-keyout", str(cls.key), "-out", str(cert)],
            check=True, stderr=subprocess.DEVNULL, capture_output=False, timeout=45,
        )

    def fixture(self, timestamp=None, include_path=False, router_timestamp=None):
        timestamp = timestamp if timestamp is not None else int(time.time())
        version = str(timestamp).encode().ljust(16, b"\0")
        # Real RouterIdentity field layout with dummy keys; i2pd still
        # authenticates each actual RouterInfo separately on consumption.
        router = bytearray(395)
        struct.pack_into(">Q", router, 387, (timestamp if router_timestamp is None else router_timestamp) * 1000)
        signer = self.signer.encode()
        zipped = io.BytesIO()
        with zipfile.ZipFile(zipped, "w", zipfile.ZIP_DEFLATED) as archive:
            for number in range(20):
                archive.writestr(f"routerInfo-A{number}.dat", router)
            if include_path:
                archive.writestr("../escape", b"x")
        z = zipped.getvalue()
        header = bytearray(40)
        header[:6] = b"I2Psu3"
        struct.pack_into(">HH", header, 8, 6, 512)
        header[13], header[15], header[27] = len(version), len(signer), 3
        struct.pack_into(">Q", header, 16, len(z))
        body = header + version + signer + z
        signature = subprocess.check_output(
            ["/usr/bin/openssl", "pkeyutl", "-sign", "-inkey", str(self.key),
             "-pkeyopt", "rsa_padding_mode:pkcs1"],
            input=hashlib.sha512(body).digest(), timeout=5,
        )
        return body + signature

    def test_bundled_provenance(self):
        self.assertEqual(hashlib.sha256(reseed.read_seed(CONFIG / "i2pseeds.su3")).hexdigest(),
                         reseed.BUNDLED_SHA256)

    def test_signature_and_restrictions(self):
        seed = self.fixture()
        self.assertLess(abs(reseed.verify_seed(seed, (self.signer,), certs=self.root) - time.time()), 10)
        with self.assertRaises(reseed.BadSeed):
            reseed.verify_seed(seed, ("other@example.org",), certs=self.root)
        tampered = bytearray(seed)
        tampered[-513] ^= 1
        with self.assertRaises((reseed.BadSeed, subprocess.CalledProcessError)):
            reseed.verify_seed(tampered, (self.signer,), certs=self.root)
        with self.assertRaises(reseed.BadSeed):
            reseed.verify_seed(self.fixture(include_path=True), (self.signer,), certs=self.root)
        with self.assertRaises(reseed.BadSeed):
            reseed.verify_seed(self.fixture(int(time.time()) - reseed.MAX_AGE - 600),
                               (self.signer,), certs=self.root)

    def test_refresh_does_not_replace_on_bad_or_older_seed(self):
        old = self.fixture()
        with tempfile.TemporaryDirectory() as directory, patch.object(reseed, "STATE", Path(directory)):
            reseed.publish(old)
            current = reseed.active_path()
            self.assertEqual(current.read_bytes(), old)
            with patch.object(reseed, "download", return_value=b"bad"), \
                    patch.object(reseed, "SOURCES", (("https://fake.invalid/", (self.signer,)),)):
                with self.assertRaises(reseed.BadSeed):
                    reseed.refresh()
            self.assertEqual(current.read_bytes(), old)
            with patch.object(reseed, "download", return_value=self.fixture(int(time.time()) - 50)), \
                    patch.object(reseed, "SOURCES", (("https://fake.invalid/", (self.signer,)),)), \
                    patch.object(reseed, "CERTS", self.root):
                with self.assertRaises(reseed.BadSeed):
                    reseed.refresh()
            self.assertEqual(current.read_bytes(), old)
            stale_routers = self.fixture(router_timestamp=int(time.time()) - reseed.MAX_AGE - 1)
            with patch.object(reseed, "download", return_value=stale_routers), \
                    patch.object(reseed, "SOURCES", (("https://fake.invalid/", (self.signer,)),)), \
                    patch.object(reseed, "CERTS", self.root):
                with self.assertRaises(reseed.BadSeed):
                    reseed.refresh()
            self.assertEqual(current.read_bytes(), old)

    def test_fresh_build_seed_and_runtime_fallback_are_verified(self):
        seed = self.fixture()
        stale = self.fixture(router_timestamp=int(time.time()) - reseed.MAX_AGE - 1)
        future = self.fixture(router_timestamp=int(time.time()) + reseed.ROUTER_FUTURE_SKEW + 5)
        with self.assertRaises(reseed.BadSeed):
            reseed.verify_fresh_seed(future, (self.signer,), certs=self.root)
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            output = root / "build-seed.su3"
            source = (("https://fixture.invalid/", (self.signer,)),)
            with patch.object(build_reseed, "download", return_value=stale), \
                    patch.object(build_reseed, "SOURCES", source):
                self.assertFalse(build_reseed.prefetch(self.root, output))
            self.assertFalse(output.exists())
            with patch.object(build_reseed, "download", return_value=seed), \
                    patch.object(build_reseed, "SOURCES", source):
                self.assertTrue(build_reseed.prefetch(self.root, output))
            self.assertEqual(output.read_bytes(), seed)
            with patch.object(reseed, "STATE", root), patch.object(reseed, "BUILD_SEED", output), \
                    patch.object(reseed, "SOURCES", source), patch.object(reseed, "CERTS", self.root), \
                    patch.object(reseed, "verify_bundle", return_value=(b"pinned fallback", 0)) as fallback:
                reseed.bundled()
                self.assertEqual(reseed.active_path().read_bytes(), seed)
                fallback.assert_not_called()
                reseed.active_path().unlink()
                output.write_bytes(stale)
                reseed.bundled()
                self.assertEqual(reseed.active_path().read_bytes(), b"pinned fallback")
                fallback.assert_called_once()

    def test_build_download_uses_bounded_https_no_redirect(self):
        def fake_run(cmd, **kwargs):
            self.assertEqual(cmd[cmd.index("--proto") + 1], "=https")
            self.assertEqual(cmd[cmd.index("--max-redirs") + 1], "0")
            self.assertNotIn("--location", cmd)
            self.assertNotIn("--socks5-hostname", cmd)  # build host only
            self.assertEqual(kwargs["timeout"], 18)
            Path(cmd[cmd.index("--output") + 1]).write_bytes(b"fixture")
            return subprocess.CompletedProcess(cmd, 0, stdout="200")
        with patch.object(build_reseed.subprocess, "run", side_effect=fake_run):
            self.assertEqual(build_reseed.download("https://fixture.invalid/"), b"fixture")

    def test_transport_sends_only_socks5h_with_no_direct_fallback(self):
        def fake_run(cmd, **kwargs):
            self.assertIn("--reuid=1105", cmd)
            self.assertIn("--clear-groups", cmd)
            self.assertIn("--no-new-privs", cmd)
            self.assertEqual(cmd[cmd.index("--socks5-hostname") + 1], "127.0.0.1:9050")
            self.assertEqual(cmd[cmd.index("--noproxy") + 1], "")
            self.assertNotIn("http_proxy", kwargs["env"])
            self.assertNotIn("--location", cmd)
            kwargs["stdout"].write(b"fixture")
        with patch.object(reseed.subprocess, "run", side_effect=fake_run):
            self.assertEqual(reseed.download("https://fake.invalid/i2pseeds.su3"), b"fixture")


if __name__ == "__main__":
    unittest.main()
