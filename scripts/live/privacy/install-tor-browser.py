#!/usr/bin/env python3
"""Install only an official, authenticated Linux x86-64 Tor Browser bundle."""
import argparse
import os
import re
from pathlib import Path, PurePosixPath
import shutil
import stat
import subprocess
import tarfile
import tempfile

SIGNER = "EF6E286DDA85EA2A4BA7DE684E2C6E8793298290"
KEY_URL = "https://keys.openpgp.org/vks/v1/by-fingerprint/" + SIGNER


def normalize_bundle_access(bundle: Path) -> None:
    """Make signed public files usable by the unrelated live browser UID.

    tarfile's data filter and the build umask can retain owner-only modes.
    The live initramfs is packed with root ownership, while Tor Browser runs
    as UID 1103. Preserve executable intent; never grant write or set-ID
    privileges to another UID and never chmod a symlink target.
    """
    for directory, subdirs, names in os.walk(bundle, topdown=True, followlinks=False):
        base = Path(directory)
        base.chmod(0o755)
        for name in subdirs + names:
            item = base / name
            mode = item.lstat().st_mode
            if stat.S_ISLNK(mode):
                continue
            if stat.S_ISDIR(mode):
                item.chmod(0o755)
            elif stat.S_ISREG(mode):
                item.chmod(0o755 if mode & 0o111 else 0o644)
            else:
                raise ValueError(f"Unexpected non-regular Tor Browser file: {item.name}")


def unpack(archive: Path, destination: Path) -> None:
    """Reject unexpected archive roots/paths before copying an authenticated bundle."""
    destination.mkdir(mode=0o755, parents=True, exist_ok=False)
    with tarfile.open(archive, "r:xz") as package:
        contents = package.getmembers()
        if not contents or len(contents) > 50000:
            raise ValueError("Unexpected Tor Browser archive size")
        for member in contents:
            name = PurePosixPath(member.name)
            if (not name.parts or name.parts[0] != "tor-browser" or ".." in name.parts
                or any(ord(c) < 32 for c in member.name) or chr(92) in member.name):
                raise ValueError(f"Unexpected Tor Browser archive path: {member.name!r}")
        # Python's data filter rejects special files and links escaping the target.
        package.extractall(destination, members=contents, filter="data")
    browser = destination / "tor-browser" / "Browser"
    if not os.access(browser / "start-tor-browser", os.X_OK):
        raise ValueError("Missing Tor Browser entry point")
    # Confirm the recorded architecture of the signed executable, not its name.
    executable = browser / "firefox.real"
    if not executable.is_file():
        executable = browser / "firefox"
    if not executable.is_file() or not os.access(executable, os.X_OK):
        raise ValueError("Missing Tor Browser executable")
    with executable.open("rb") as binary:
        header = binary.read(20)
    if header[:6] != b"\x7fELF\x02\x01" or header[18:20] != b"\x3e\x00":
        raise ValueError("Tor Browser must be the Linux x86-64 bundle")
    normalize_bundle_access(destination / "tor-browser")


def install(archive: Path, signature: Path, root: Path, key: Path | None) -> None:
    archive = archive.resolve(strict=True)
    signature = signature.resolve(strict=True)
    release = re.fullmatch(r"tor-browser-linux-x86_64-([0-9]+(?:\.[0-9]+){1,2})\.tar\.xz",archive.name)
    if release is None:
        raise ValueError("Use the current official versioned Tor Browser archive")
    opt = root / "opt"
    opt.mkdir(mode=0o755, exist_ok=True)
    if not opt.is_dir() or opt.is_symlink() or opt.stat().st_mode & 0o022 or not opt.stat().st_mode & stat.S_IXOTH:
        raise ValueError("Tor Browser installation requires a traversable /opt directory")
    with tempfile.TemporaryDirectory(prefix="plausible-tbb.") as scratch:
        work = Path(scratch)
        home = work / "gnupg"
        home.mkdir(mode=0o700)
        ring = work / "tor-browser.gpg"
        if key is None:
            key = work / "torbrowser.asc"
            subprocess.run(["curl", "--fail", "--silent", "--show-error", "--proto", "=https",
                            "--max-time", "30", "--output", os.fspath(key), KEY_URL], check=True)
        gnupg = ["gpg", "--no-options", "--homedir", os.fspath(home), "--batch", "--no-auto-key-retrieve"]
        subprocess.run([*gnupg, "--import", os.fspath(key.resolve(strict=True))], check=True)
        with ring.open("wb") as selected:
            subprocess.run([*gnupg, "--export", SIGNER], stdout=selected, check=True)
        if ring.stat().st_size == 0:
            raise ValueError("The Tor Browser signing key fingerprint did not match")
        # Supply only the pinned primary key and its verified signing subkeys.
        subprocess.run(["gpgv", "--homedir", os.fspath(home), "--keyring", os.fspath(ring), os.fspath(signature), os.fspath(archive)], check=True)
        temp = Path(tempfile.mkdtemp(prefix=".plausible-tbb.", dir=opt))
        try:
            unpack(archive, temp / "payload")
            bundle = temp / "payload" / "tor-browser"
            notes = bundle / "Browser/TorBrowser/Docs/ChangeLog.txt"
            with notes.open("r", encoding="utf-8") as source:
                top = source.readline().strip()
            if not re.match(r"^Tor Browser " + re.escape(release.group(1)) + r"(?:\s|$)", top):
                raise ValueError("Signed bundle version does not match current release metadata")
            # Upstream wrapper switches to package mode for a read-only install.
            marker = bundle / "Browser" / "is-packaged-app"
            if marker.is_symlink() or (marker.exists() and not marker.is_file()):
                raise ValueError("Unexpected Tor Browser package marker")
            marker.touch(exist_ok=True)
            marker.chmod(0o644)
            bundle.rename(opt / "tor-browser")
        finally:
            shutil.rmtree(temp)


def main() -> None:
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("archive", type=Path)
    p.add_argument("signature", type=Path)
    p.add_argument("root", type=Path)
    p.add_argument("--key", type=Path)
    a = p.parse_args()
    install(a.archive, a.signature, a.root, a.key)


if __name__ == "__main__":
    main()
