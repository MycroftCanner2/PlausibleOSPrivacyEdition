#!/usr/bin/env python3
"""Boot an ISO without disks or a network, then verify actual desktop input."""
import argparse
import json
from pathlib import Path
from queue import Queue
import threading
import subprocess
import tempfile
import time

parser = argparse.ArgumentParser()
parser.add_argument("iso", type=Path)
parser.add_argument("--qemu", default="qemu-system-x86_64")
parser.add_argument("--firmware", type=Path, help="Optional x86-64 OVMF for an EFI boot")
parser.add_argument("--firmware-dir", type=Path, help="Alternate QEMU BIOS/ROM search directory")
parser.add_argument("--bios", type=Path, help="Explicit SeaBIOS path (for unpacked QEMU tools)")
parser.add_argument("--screenshot", type=Path, help="Optional output PPM of the running desktop")
parser.add_argument("--timeout", type=int, default=120)
args = parser.parse_args()
iso = args.iso.resolve(strict=True)

with tempfile.TemporaryDirectory(prefix="plausible-smoke.") as temp:
    root = Path(temp)
    log = root / "serial.txt"
    before, after = root / "desktop.ppm", root / "changed.ppm"
    cmd = [
        args.qemu, "-machine", "pc,accel=tcg", "-m", "768", "-vga", "std",
        "-display", "none", "-nic", "none", "-no-reboot", "-boot", "d",
        "-cdrom", str(iso), "-monitor", "none", "-serial", "file:" + str(log),
        "-qmp", "stdio",
    ]
    if args.firmware_dir:
        cmd += ["-L", str(args.firmware_dir.resolve(strict=True))]
    firmware = args.firmware or args.bios
    if firmware:
        cmd += ["-bios", str(firmware.resolve(strict=True))]
    with (root / "qemu.txt").open("w+") as error:
        process = subprocess.Popen(cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=error)
        messages = Queue()

        def read_qmp():
            try:
                for line in process.stdout:
                    messages.put(json.loads(line))
            finally:
                messages.put(None)

        threading.Thread(target=read_qmp, daemon=True).start()
        try:
            deadline = time.monotonic() + args.timeout
            while time.monotonic() < deadline:
                if process.poll() is not None:
                    raise RuntimeError("QEMU stopped before presenting the desktop")
                if log.is_file():
                    serial = log.read_text(errors="replace")
                    if "PlausibleOS live desktop ready" in serial:
                        break
                    if "Kernel panic" in serial or "Desktop stopped" in serial:
                        raise RuntimeError("Boot stopped before presenting the desktop")
                time.sleep(0.25)
            else:
                raise RuntimeError("Timed out waiting for PlausibleOS")
            if not messages.get(timeout=10):
                raise RuntimeError("No QMP greeting")

            def request(command, options=None):
                payload = {"execute": command}
                if options is not None:
                    payload["arguments"] = options
                process.stdin.write(json.dumps(payload).encode() + b"\n")
                process.stdin.flush()
                while True:
                    msg = messages.get(timeout=10)
                    if msg is None:
                        raise RuntimeError("QMP connection closed")
                    if "error" in msg:
                        raise RuntimeError(str(msg["error"]))
                    if "return" in msg:
                        return msg["return"]

            request("qmp_capabilities")
            request("screendump", {"filename": str(before)})
            pixels = before.read_bytes()
            if args.screenshot:
                args.screenshot.write_bytes(pixels)
            if not pixels.startswith(b"P6\n") or len(pixels) < 640 * 480 * 3:
                raise RuntimeError("Expected a visible VGA-or-larger PPM image")
            # Mouse events should move the PlausibleOS software pointer.
            request("input-send-event", {"events": [
                {"type": "rel", "data": {"axis": "x", "value": 56}},
                {"type": "rel", "data": {"axis": "y", "value": 32}},
            ]})
            time.sleep(1.0)
            request("screendump", {"filename": str(after)})
            mouse = after.read_bytes()
            if mouse == pixels:
                raise RuntimeError("Desktop pixels did not respond to mouse movement")
            # F1 opens the built-in Help window.
            request("send-key", {"keys": [{"type": "qcode", "data": "f1"}]})
            time.sleep(1.0)
            request("screendump", {"filename": str(after)})
            if after.read_bytes() == mouse:
                raise RuntimeError("Desktop pixels did not respond to F1")
            print(("UEFI" if args.firmware else "BIOS") + ": desktop presented; mouse and F1 changed the framebuffer")
        except Exception as exc:
            error.seek(0)
            print(error.read().strip())
            if log.exists():
                print(log.read_text(errors="replace")[-5000:])
            raise SystemExit(str(exc))
        finally:
            process.terminate()
            try:
                process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()
