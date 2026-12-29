#!/usr/bin/env python3
"""Offline fixtures for the stable Tor Browser download contract."""
import importlib.util
import io
import json
from pathlib import Path
import tempfile
import unittest

SPEC = importlib.util.spec_from_file_location("fetch_tbb", Path(__file__).with_name("fetch-tor-browser.py"))
FETCH = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(FETCH)
ARCHIVE = "https://dist.torproject.org/torbrowser/16.0/tor-browser-linux-x86_64-16.0.tar.xz"
RELEASE = {"version": "16.0", "git_tag": "tbb-16.0-build1", "binary": ARCHIVE, "sig": ARCHIVE + ".asc"}


class FakeOpener:
    def __init__(self, signature=b"fixture signature"):
        self.signature = signature

    def open(self, request, timeout):
        url = request if isinstance(request, str) else request.full_url
        return io.BytesIO({
            FETCH.METADATA: json.dumps(RELEASE).encode(),
            ARCHIVE: b"fixture archive",
            ARCHIVE + ".asc": self.signature,
        }[url])


class TorFetchTest(unittest.TestCase):
    def test_accepts_official_stable_contract(self):
        self.assertEqual(FETCH.parse_release(json.dumps(RELEASE)), (ARCHIVE.rsplit("/", 1)[1], ARCHIVE))

    def test_rejects_versions_and_conflicting_locations(self):
        for field, value in [
            ("version", "16.0a1"), ("version", "16.0\n"), ("version", "１６.０"), ("version", 16),
            ("binary", ARCHIVE.replace("https://", "http://")),
            ("binary", ARCHIVE.replace("dist.torproject.org", "dist.torproject.org.example")),
            ("binary", ARCHIVE.replace("x86_64", "aarch64")),
            ("binary", ARCHIVE.replace("/16.0/", "/15.0/")),
            ("sig", ARCHIVE + ".asc?q=1"),
        ]:
            with self.subTest(field=field, value=value), self.assertRaises(ValueError):
                FETCH.parse_release(json.dumps(RELEASE | {field: value}))
        with self.assertRaises(ValueError):
            FETCH.parse_release('{"version":"16.0","version":"15.0"}')

    def test_saves_pair_only_in_private_work_subdirectory(self):
        with tempfile.TemporaryDirectory() as work:
            path = FETCH.fetch(Path(work), FakeOpener())
            self.assertEqual(path.read_bytes(), b"fixture archive")
            self.assertEqual(Path(str(path) + ".asc").read_bytes(), b"fixture signature")
            self.assertEqual(path.parent.parent, Path(work))
            self.assertEqual(path.parent.stat().st_mode & 0o777, 0o700)

    def test_failed_pair_leaves_no_files(self):
        with tempfile.TemporaryDirectory() as work:
            directory = Path(work)
            with self.assertRaisesRegex(ValueError, "empty"):
                FETCH.fetch(directory, FakeOpener(signature=b""))
            self.assertEqual(list(directory.iterdir()), [])

    def test_redirects_and_oversized_data_are_rejected(self):
        with self.assertRaises(ValueError):
            FETCH.RejectRedirects().redirect_request(None, None, 302, "", {}, ARCHIVE)
        with self.assertRaises(ValueError):
            FETCH.read_bounded(io.BytesIO(b"too large"), 3)


if __name__ == "__main__":
    unittest.main()
