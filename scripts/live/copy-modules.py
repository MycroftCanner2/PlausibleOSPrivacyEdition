#!/usr/bin/env python3
"""Copy the selected kernel modules and their dependencies, without init hooks."""
import argparse
import pathlib
import re
import shutil
import subprocess

p = argparse.ArgumentParser()
p.add_argument("kernel_root", type=pathlib.Path)
p.add_argument("release")
p.add_argument("initramfs", type=pathlib.Path)
p.add_argument("allowlist", type=pathlib.Path)
args = p.parse_args()
source = (args.kernel_root / "lib/modules" / args.release).resolve()
target = args.initramfs / "lib/modules" / args.release
target.mkdir(parents=True, exist_ok=True)
for name in ("modules.builtin", "modules.builtin.modinfo", "modules.order"):
    candidate = source / name
    if candidate.is_file():
        shutil.copyfile(candidate, target / name)
subprocess.run(["depmod", "-b", str(args.kernel_root), args.release], check=True)
seen = set()
for line in args.allowlist.read_text().splitlines():
    name = line.partition("#")[0].strip()
    if not name:
        continue
    if not re.fullmatch(r"[A-Za-z0-9_-]+", name):
        p.error(f"invalid module name {name!r}")
    result = subprocess.run(
        ["modprobe", "--show-depends", "-d", str(args.kernel_root), "-S", args.release, name],
        capture_output=True, text=True,
    )
    if result.returncode:
        print(f"Live module not present in this kernel: {name}")
        continue
    for row in result.stdout.splitlines():
        columns = row.split()
        if len(columns) < 2 or columns[0] != "insmod":
            continue
        path = pathlib.Path(columns[1]).resolve()
        if path in seen:
            continue
        if not path.is_relative_to(source):
            p.error(f"module path outside package: {path}")
        seen.add(path)
        dest = target / path.relative_to(source)
        dest.parent.mkdir(parents=True, exist_ok=True)
        codecs = {".xz": "xz", ".zst": "zstd", ".gz": "gzip"}
        if path.suffix in codecs:
            with dest.with_suffix("").open("wb") as output:
                subprocess.run([codecs[path.suffix], "-dc", str(path)], stdout=output, check=True)
        else:
            shutil.copyfile(path, dest)
subprocess.run(["depmod", "-b", str(args.initramfs), args.release], check=True)
