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
parser.add_argument("--vga", choices=("std", "vmware", "virtio", "qxl"), default="std")
parser.add_argument("--no-serial", action="store_true", help="Boot without COM1; verify actual on-screen interaction")
parser.add_argument("--tablet", action="store_true", help="Use a USB absolute-coordinate mouse like VirtualBox")
parser.add_argument("--serial-log", type=Path, help="Save boot console output, including on failure")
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
if args.no_serial and (args.expect_restart or args.expect_firewall_unavailable or args.serial_log):
    parser.error("serial-log assertions require COM1")
if args.no_serial and not args.tablet:
    parser.error("--no-serial requires --tablet to verify a real window opens")

with tempfile.TemporaryDirectory(prefix="plausible-smoke.") as temp:
    root = Path(temp)
    log = root / "serial.txt"
    before, after = root / "desktop.ppm", root / "changed.ppm"
    cmd = [
        args.qemu, "-machine", "pc,accel=tcg", "-m", str(args.memory), "-vga", args.vga,
        "-display", "none", "-nic", "none", "-no-reboot", "-boot", "d",
        "-cdrom", str(iso), "-monitor", "none", "-serial", "none" if args.no_serial else "file:" + str(log),
        "-qmp", "stdio",
    ]
    if args.tablet:
        cmd += ["-device", "qemu-xhci", "-device", "usb-tablet"]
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
            deadline = time.monotonic() + args.timeout
            restarts = 0
            while time.monotonic() < deadline:
                if process.poll() is not None:
                    raise RuntimeError("QEMU stopped before presenting the desktop")
                if args.no_serial:
                    try:
                        request("screendump", {"filename": str(before)})
                    except RuntimeError:
                        time.sleep(0.25)
                        continue
                    # PlausibleOS's branded VGA title bar and wallpaper mark
                    # an actual compositor frame, not GRUB or a text console.
                    if before.read_bytes().count(b"\x82\xe6\xc2") > 1000:
                        break
                elif log.is_file():
                    serial = log.read_text(errors="replace")
                    if "PlausibleOS live desktop ready" in serial:
                        restarts = serial.count("desktop stopped (status ")
                        if restarts != int(args.expect_restart):
                            raise RuntimeError(f"Unexpected restart count before desktop ready: {restarts}")
                        break
                    if "Kernel panic" in serial or "No framebuffer." in serial or "No Linux virtual console." in serial:
                        raise RuntimeError("Boot stopped before presenting the desktop")
                time.sleep(0.25)
            else:
                raise RuntimeError("Timed out waiting for PlausibleOS")

            request("screendump", {"filename": str(before)})
            pixels = before.read_bytes()
            if args.screenshot:
                args.screenshot.write_bytes(pixels)
            if not pixels.startswith(b"P6\n") or len(pixels) < 640 * 480 * 3:
                raise RuntimeError("Expected a visible VGA-or-larger PPM image")
            def ensure_running():
                if process.poll() is not None or request("query-status")["status"] != "running":
                    raise RuntimeError("Guest stopped running")
                if not args.no_serial:
                    serial = log.read_text(errors="replace")
                    if "Kernel panic" in serial or serial.count("desktop stopped (status ") != restarts:
                        raise RuntimeError("Unexpected desktop failure")

            def changed_by(action, baseline, error, min_changed_bytes=1):
                # A rendered frame is not proof that evdev has enumerated.
                # Retry actual input while the guest grants access to late nodes.
                for _ in range(10):
                    ensure_running()
                    action()
                    time.sleep(1.0)
                    ensure_running()
                    request("screendump", {"filename": str(after)})
                    image = after.read_bytes()
                    if image != baseline and (min_changed_bytes == 1 or
                            sum(a != b for a, b in zip(image, baseline)) >= min_changed_bytes):
                        return image
                raise RuntimeError(error)

            # Mouse events should move the PlausibleOS software pointer.
            def mouse_move(dx, dy):
                request("input-send-event", {"events": [
                    {"type": "rel", "data": {"axis": "x", "value": dx}},
                    {"type": "rel", "data": {"axis": "y", "value": dy}},
                ]})

            def tablet_move(x, y):
                request("input-send-event", {"events": [
                    {"type": "abs", "data": {"axis": "x", "value": x}},
                    {"type": "abs", "data": {"axis": "y", "value": y}},
                ]})

            if args.tablet:
                # The open Privacy group lies at logical 640x480 coordinates.
                # Move to the Tor Manager icon using the actual fit of the desktop.
                _, geometry, _, _ = pixels.split(b"\n", 3)
                width, height = map(int, geometry.split())
                if width * 480 < height * 640:
                    dw, dh = width, width * 480 // 640
                else:
                    dw, dh = height * 640 // 480, height
                x = (width - dw) // 2 + dw * 152 // 640
                y = (height - dh) // 2 + dh * 145 // 480
                mouse = changed_by(lambda: tablet_move(round(x * 32767 / (width - 1)),
                                                        round(y * 32767 / (height - 1))), pixels,
                                   "USB tablet did not move the pointer")
                def double_click():
                    for _ in range(2):
                        for down in (True, False):
                            request("input-send-event", {"events": [
                                {"type": "btn", "data": {"button": "left", "down": down}}]})
                            time.sleep(0.08)
                mouse = changed_by(double_click, mouse,
                                   "USB tablet did not open the Tor Manager", min_changed_bytes=10000)
            else:
                mouse = changed_by(lambda: mouse_move(56, 32), pixels,
                                   "Desktop pixels did not respond to mouse movement")
            # F1 opens the built-in Help window.
            stable = changed_by(lambda: request("send-key", {"keys": [{"type": "qcode", "data": "f1"}]}),
                                mouse, "Desktop pixels did not respond to F1", min_changed_bytes=10000)
            # In a no-COM1 boot, opening a window and keeping it displayed
            # is stronger evidence than a readiness message on a serial port.
            if args.no_serial:
                time.sleep(1)
                request("screendump", {"filename": str(after)})
                stable = after.read_bytes()
            # Verify the machine remains interactive, not merely that it once drew a frame.
            deadline = time.monotonic() + args.soak
            while time.monotonic() < deadline:
                ensure_running()
                if args.no_serial:
                    request("screendump", {"filename": str(before)})
                    if sum(a != b for a, b in zip(before.read_bytes(), stable)) > 10000:
                        raise RuntimeError("Opened window disappeared or changed during soak without COM1")
                time.sleep(min(1, max(0, deadline - time.monotonic())))
            request("screendump", {"filename": str(before)})
            changed_by((lambda: tablet_move(20000, 18000)) if args.tablet else (lambda: mouse_move(-28, -12)),
                       before.read_bytes(), "Desktop was unresponsive after soak")
            if args.expect_firewall_unavailable:
                serial = log.read_text(errors="replace")
                denied = "privacy firewall unavailable; browsers disabled"
                if denied not in serial:
                    raise RuntimeError("Expected failed firewall startup to disable browser launcher")
                if serial.index("PlausibleOS live desktop ready") > serial.index(denied):
                    raise RuntimeError("Desktop was held up by firewall initialization")
            print(("UEFI" if args.firmware else "BIOS") + f" {args.vga}: desktop presented; "
                  + ("USB tablet moved and opened Tor Manager; " if args.tablet else "mouse moved; ")
                  + f"F1 changed framebuffer; responsive after {args.soak}s soak"
                  + (" (COM1 disabled)" if args.no_serial else ""))
        except Exception as exc:
            error.seek(0)
            print(error.read().strip())
            if log.exists():
                print(log.read_text(errors="replace")[-5000:])
            raise SystemExit(str(exc))
        finally:
            if args.serial_log and log.exists():
                args.serial_log.write_bytes(log.read_bytes())
            process.terminate()
            try:
                process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()
