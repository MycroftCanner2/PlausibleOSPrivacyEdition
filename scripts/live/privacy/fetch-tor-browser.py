#!/usr/bin/env python3
"""Resolve and download the official stable Tor Browser pair for later signature verification."""
import argparse
import json
from pathlib import Path
import re
import sys
import tempfile
from urllib.request import HTTPRedirectHandler, Request, build_opener

METADATA = "https://aus1.torproject.org/torbrowser/update_3/release/download-linux-x86_64.json"
DISTRIBUTION = "https://dist.torproject.org/torbrowser/"
VERSION = re.compile(r"(?:[1-9][0-9]{0,3})(?:\.(?:0|[1-9][0-9]{0,3})){1,2}")
MAX_METADATA = 64 * 1024
MAX_SIGNATURE = 64 * 1024
MAX_ARCHIVE = 1024 * 1024 * 1024


def unique_object(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError("Duplicate field in Tor Browser release metadata")
        result[key] = value
    return result


def parse_release(text):
    data = json.loads(text, object_pairs_hook=unique_object)
    version = data.get("version") if isinstance(data, dict) else None
    if not isinstance(version, str) or VERSION.fullmatch(version) is None:
        raise ValueError("Expected a stable numeric Tor Browser release version")
    filename = f"tor-browser-linux-x86_64-{version}.tar.xz"
    archive = f"{DISTRIBUTION}{version}/{filename}"
    if data.get("binary") != archive or data.get("sig") != archive + ".asc":
        raise ValueError("Tor Browser release metadata does not match official Linux x86-64 URLs")
    return filename, archive


class RejectRedirects(HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        raise ValueError("Unexpected redirect from the official Tor Browser download endpoint")


def read_bounded(response, max_size):
    chunks = []
    count = 0
    while chunk := response.read(1024 * 1024):
        count += len(chunk)
        if count > max_size:
            raise ValueError("Tor Browser response exceeded the download size limit")
        chunks.append(chunk)
    if not count:
        raise ValueError("Tor Browser download response was empty")
    return b"".join(chunks)


def fetch(workdir, opener=None):
    opener = opener if opener is not None else build_opener(RejectRedirects())
    with opener.open(Request(METADATA, headers={"Cache-Control": "no-cache"}), timeout=30) as response:
        filename, archive_url = parse_release(read_bounded(response, MAX_METADATA))
    directory = Path(tempfile.mkdtemp(prefix="tor-browser-download.", dir=workdir.resolve(strict=True)))
    archive = directory / filename
    signature = archive.with_name(filename + ".asc")
    try:
        with opener.open(archive_url + ".asc", timeout=30) as response:
            signature.write_bytes(read_bounded(response, MAX_SIGNATURE))
        with opener.open(archive_url, timeout=60) as response, archive.open("xb") as output:
            size = 0
            while chunk := response.read(1024 * 1024):
                size += len(chunk)
                if size > MAX_ARCHIVE:
                    raise ValueError("Tor Browser archive exceeded the download size limit")
                output.write(chunk)
            if not size:
                raise ValueError("Tor Browser archive was empty")
    except BaseException:
        archive.unlink(missing_ok=True)
        signature.unlink(missing_ok=True)
        directory.rmdir()
        raise
    # The installer verifies the detached signature before opening the archive.
    return archive


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("workdir", type=Path, nargs="?")
    parser.add_argument("--check-local", type=Path)
    args = parser.parse_args()
    try:
        if args.check_local is not None:
            if args.workdir is not None:
                parser.error("choose either WORKDIR or --check-local")
            opener = build_opener(RejectRedirects())
            with opener.open(Request(METADATA, headers={"Cache-Control": "no-cache"}), timeout=30) as response:
                filename, _ = parse_release(read_bounded(response, MAX_METADATA))
            if args.check_local.name != filename or not args.check_local.is_file():
                raise ValueError(f"The current signed archive must be named {filename}")
        else:
            if args.workdir is None:
                parser.error("WORKDIR is required")
            print(fetch(args.workdir))
    except (OSError, ValueError) as error:
        print(f"Cannot download the stable Tor Browser: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
