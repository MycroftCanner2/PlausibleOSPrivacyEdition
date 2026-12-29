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
parser.add_argument("--timeout", type=int, default=180)
parser.add_argument("--memory", type=int, default=4096, help="Guest RAM in MiB (privacy image needs more than the old offline image)")
parser.add_argument("--soak", type=int, default=30, help="Seconds to hold the desktop open before checking input again")
parser.add_argument("--expect-restart", action="store_true", help="For an injected-failure test image, require a logged automatic desktop restart")
parser.add_argument("--expect-firewall-unavailable", action="store_true", help="Require the injected firewall failure to disable the browser broker")
args = parser.parse_args()
iso = args.iso.resolve(strict=True)
if args.memory < 256 or args.timeout < 1 or args.soak < 0:
    parser.error("invalid memory, timeout or soak")

with tempfile.TemporaryDirectory(prefix="plausible-smoke.") as temp:
    root = Path(temp)
    log = root / "serial.txt"
    before, after = root / "desktop.ppm", root / "changed.ppm"
    cmd = [
        args.qemu, "-machine", "pc,accel=tcg", "-m", str(args.memory), "-vga", "std",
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
                        if args.expect_restart and "desktop stopped (status " not in serial:
                            raise RuntimeError("Expected an injected desktop failure and automatic restart")
                        break
                    if "Kernel panic" in serial or "No framebuffer." in serial or "No Linux virtual console." in serial:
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
            def changed_by(action, baseline, error):
                # A rendered frame is not proof that evdev has enumerated.
                # Retry actual input while the guest grants access to late nodes.
                for _ in range(10):
                    action()
                    time.sleep(1.0)
                    request("screendump", {"filename": str(after)})
                    image = after.read_bytes()
                    if image != baseline:
                        return image
                raise RuntimeError(error)

            # Mouse events should move the PlausibleOS software pointer.
            def mouse_move(dx, dy):
                request("input-send-event", {"events": [
                    {"type": "rel", "data": {"axis": "x", "value": dx}},
                    {"type": "rel", "data": {"axis": "y", "value": dy}},
                ]})

            mouse = changed_by(lambda: mouse_move(56, 32), pixels,
                               "Desktop pixels did not respond to mouse movement")
            # F1 opens the built-in Help window.
            changed_by(lambda: request("send-key", {"keys": [{"type": "qcode", "data": "f1"}]}),
                       mouse, "Desktop pixels did not respond to F1")
            # Verify the machine remains interactive, not merely that it once drew a frame.
            deadline = time.monotonic() + args.soak
            restarts = log.read_text(errors="replace").count("desktop stopped (status ")
            while time.monotonic() < deadline:
                if process.poll() is not None:
                    raise RuntimeError("QEMU stopped during desktop soak")
                if request("query-status")["status"] != "running":
                    raise RuntimeError("Guest stopped running during desktop soak")
                serial = log.read_text(errors="replace")
                if "Kernel panic" in serial or serial.count("desktop stopped (status ") != restarts:
                    raise RuntimeError("Unexpected desktop failure during soak")
                time.sleep(min(1, max(0, deadline - time.monotonic())))
            request("screendump", {"filename": str(before)})
            changed_by(lambda: mouse_move(-28, -12), before.read_bytes(),
                       "Desktop was unresponsive after soak")
            if args.expect_firewall_unavailable:
                serial = log.read_text(errors="replace")
                denied = "privacy firewall unavailable; browsers disabled"
                if denied not in serial:
                    raise RuntimeError("Expected failed firewall startup to disable browser launcher")
                if serial.index("PlausibleOS live desktop ready") > serial.index(denied):
                    raise RuntimeError("Desktop was held up by firewall initialization")
            print(("UEFI" if args.firmware else "BIOS") + f": desktop presented; mouse and F1 changed framebuffer; responsive after {args.soak}s soak")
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
