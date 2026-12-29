#!/usr/bin/env python3
"""Export the stock six-column Program Manager groups from the local VGA build.

Usage: python3 scripts/import-groups.py /path/to/boot/WINDOWS /output/directory
Machine-specific Pi launchers and their extended tags stay outside the app.
The record offsets of retained items are unchanged. Output contains no EXEs.
"""
from pathlib import Path
import argparse
import struct


def group(source):
    data = bytearray(source.read_bytes())
    word = lambda pos: struct.unpack_from("<H", data, pos)[0]
    if data[:4] != b"PMCC" or not 34 <= word(6) <= len(data):
        raise ValueError(f"Bad GROUPDEF in {source}")
    del data[word(6):]  # discard this machine's optional tag section
    count = word(32)
    offsets = list(struct.unpack_from(f"<{count}H", data, 34))
    if source.stem in ("MAIN", "STARTUP") and offsets:
        first = offsets[0]
        if first and data[word(first + 18):].startswith(b"Pi\0"):
            if not data[word(first + 20):].startswith(b"C:\\PI\\PI.EXE\0"):
                raise ValueError("Unexpected command for Pi")
            offsets = offsets[1:]
            end = offsets[0] if offsets else len(data)
            # Keep the slot and overwrite the discarded bytes, including the icon.
            data[first:end] = bytes(end - first)
            struct.pack_into(f"<{count}H", data, 34, *offsets, 0)
    for i, offset in enumerate(offsets):
        if offset:
            struct.pack_into("<HH", data, offset, 21 + i % 6 * 75, i // 6 * 72)
    struct.pack_into("<H", data, 4, 0)
    total = sum(v for v, in struct.iter_unpack("<H", data[:len(data) // 2 * 2]))
    struct.pack_into("<H", data, 4, -total & 65535)
    return data


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    if args.source.resolve() == args.output.resolve():
        parser.error("Choose a separate output directory")
    args.output.mkdir(parents=True, exist_ok=True)
    for name in ("MAIN.GRP", "ACCESSOR.GRP", "GAMES.GRP", "STARTUP.GRP"):
        (args.output / name).write_bytes(group(args.source / name))


if __name__ == "__main__":
    main()
