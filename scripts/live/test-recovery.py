#!/usr/bin/env python3
"""Fault-inject a temporary copy of a locally built offline ISO, then boot it.

Never submit this fixture as a release image. No NIC or physical disk is used.
"""
import argparse
import gzip
import os
from pathlib import Path
import subprocess
import sys
import tempfile

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("iso", type=Path, help="Trusted offline ISO from LIVE_PRIVACY=0 ./build.sh")
parser.add_argument("--qemu", default="qemu-system-x86_64")
parser.add_argument("--firmware-dir", type=Path)
parser.add_argument("--bios", type=Path)
parser.add_argument("--soak", type=int, default=30)
args = parser.parse_args()
iso = args.iso.resolve(strict=True)
smoke = Path(__file__).with_name("smoke.py").resolve()

with tempfile.TemporaryDirectory(prefix="plausible-recovery.") as name:
    folder = Path(name)
    root = folder / "root"
    root.mkdir()
    archive = folder / "initramfs.gz"
    grub = folder / "grub.cfg"
    subprocess.run(["xorriso", "-osirrox", "on", "-indev", str(iso),
                    "-extract", "/boot/initramfs", str(archive),
                    "-extract", "/boot/grub/grub.cfg", str(grub)], check=True)
    configuration = grub.read_text()
    if "plausible.privacy=1" in configuration:
        parser.error("Use an offline ISO, not the privacy release image")
    # The input is an explicitly trusted, locally built ISO, never a download.
    with gzip.open(archive, "rb") as compressed, (folder / "root.cpio").open("wb") as raw:
        while chunk := compressed.read(1024 * 1024):
            raw.write(chunk)
    with (folder / "root.cpio").open("rb") as raw:
        subprocess.run(["cpio", "-id", "--no-absolute-filenames", "--no-preserve-owner", "--quiet"],
                       cwd=root, stdin=raw, check=True)
    desktop = root / "bin/plausibleos"
    desktop.rename(desktop.with_name("plausibleos-real"))
    desktop.write_text("""#!/bin/busybox sh
if [ ! -f /home/live/.test-first-launch ]; then
    /bin/busybox touch /home/live/.test-first-launch
    exit 99
fi
exec /bin/plausibleos-real "$@"
""")
    desktop.chmod(0o755)
    network = root / "etc/plausible-privacy/net-init"
    network.parent.mkdir()
    network.write_text("""#!/bin/busybox sh
printf 'TEST: simulated failed firewall initialization\\n' >&2
/bin/busybox sleep 15
exit 1
""")
    network.chmod(0o755)
    grub.write_text(configuration.replace("rdinit=/init", "rdinit=/init plausible.privacy=1", 1))
    # Build an archive of the test root, not the original release image.
    files = sorted(root.rglob("*"))
    names = b".\0" + b"".join(os.fsencode(str(path.relative_to(root))) + b"\0" for path in files)
    raw_archive = folder / "fault.cpio"
    with raw_archive.open("wb") as out:
        subprocess.run(["cpio", "--null", "-o", "-H", "newc", "--owner=0:0", "--quiet"],
                       cwd=root, input=names, stdout=out, check=True)
    with raw_archive.open("rb") as raw, gzip.open(archive, "wb", compresslevel=7) as out:
        while chunk := raw.read(1024 * 1024):
            out.write(chunk)
    fixture = folder / "fault.iso"
    subprocess.run(["xorriso", "-indev", str(iso), "-outdev", str(fixture),
                    "-boot_image", "any", "replay",
                    "-map", str(archive), "/boot/initramfs",
                    "-map", str(grub), "/boot/grub/grub.cfg"], check=True)
    command = [sys.executable, str(smoke), str(fixture), "--memory", "768",
               "--soak", str(args.soak), "--expect-restart", "--expect-firewall-unavailable", "--qemu", args.qemu]
    for flag, value in (("--firmware-dir", args.firmware_dir), ("--bios", args.bios)):
        if value:
            command.extend((flag, str(value.resolve(strict=True))))
    subprocess.run(command, check=True)
