"""Disposable, local-only Windows 3.1 sessions. The guest never mounts the source tree."""

from contextlib import contextmanager
from pathlib import Path
import os
import re
import shutil
import subprocess
import tempfile
import time

HERE = Path(__file__).resolve().parent
TEMPLATE = (HERE / "guest.conf").read_text()
APPS = {"NP": (1, 256, 0), "CALC": (32, 288, 0), "PAINT": (100, 100, 11),
        "EMPTY": (0, 0, 0)}


def check(condition, message):
    if not condition:
        raise ValueError(message)


def fields(file):
    lines = file.read_text(encoding="ascii").splitlines()
    data = dict(line.split("=", 1) for line in lines)
    check(len(lines) == len(data), f"Duplicate keys in {file.name}")
    return data


def validate_app(mode, data):
    check(data.get("MODE") == mode and data.get("PASS") == "1"
          and data.get("PHASE") == "done", f"{mode} failed: {data}")
    counts = tuple(int(data[k]) for k in ("ITERATIONS", "ACTIONS", "PROBES"))
    check(counts == APPS[mode], f"{mode} changed workload: {data}")
    observed = data["OBSERVED"].strip()
    expected = {"NP": "length=256 copied=256 buffer=256", "CALC": "579.",
                "PAINT": "client=320x200", "EMPTY": ""}
    check(observed == expected[mode], f"{mode} unexpected output: {observed}")


def prepare(build, root, driver, args, config):
    drive = root / "c"
    shutil.copytree(build / "boot.clean", drive)
    check(not any(drive.glob("*.MRK")) and not (drive / "RESULT.TXT").exists(),
          "Stale markers in input image")
    windows = drive / "WINDOWS"
    (windows / "TEMP").mkdir(exist_ok=True)
    for name in ("NOMOUSE.DRV", "WIN87EM.DLL"):
        shutil.copyfile(build / "d/WIN31/BUILD/NODEBUG" / name, windows / "SYSTEM" / name)
    ini = windows / "SYSTEM.INI"
    data = ini.read_bytes().replace(b"mouse.drv=mouse.drv", b"mouse.drv=nomouse.drv")
    check(b"mouse.drv=nomouse.drv" in data, "Unexpected SYSTEM.INI")
    ini.write_bytes(data)
    shutil.copyfile(driver, drive / driver.name)
    (root / "guest.conf").write_text(TEMPLATE.format(root=root, program=driver.name,
                                                      args=args, **config))
    return drive


def wait_for_guest(proc, drive, timeout=25):
    # Poll solely for a cross-check. The measured interval uses the final
    # APFS change timestamps on original files, before any host copies.
    paths = [drive / name for name in ("START.MRK", "END.MRK", "RESULT.TXT")]
    detected = []
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline and proc.poll() is None:
        if len(detected) < 2 and paths[len(detected)].is_file():
            detected.append(time.monotonic_ns())
            continue
        if paths[2].exists() and b"PASS=" in paths[2].read_bytes():
            check(len(detected) == 2, f"Missing markers: {fields(paths[2])}")
            break
        time.sleep(0.001 if detected else 0.002)
    else:
        log = drive / "DEBUG.TXT"
        raise RuntimeError(f"Guest failed or timed out. {log.read_text() if log.exists() else ''}")
    for path in paths[:2]:
        check(path.read_bytes() == b"1", f"Invalid marker {path.name}")
    start, stop = [p.stat().st_ctime_ns for p in paths[:2]]
    duration = stop - start
    poll_ns = detected[1] - detected[0]
    check(duration > 0 and abs(duration - poll_ns) < max(10_000_000, duration // 10),
          f"Marker timing disagrees with monotonic observation: {duration=} {poll_ns=}")
    return {"ns": duration, "poll_ns": poll_ns, "result": fields(paths[2])}


@contextmanager
def boot(build, dosbox, driver, args, config, inputs):
    with tempfile.TemporaryDirectory(prefix="pos-", dir=driver.parent) as tmp:
        root = Path(tmp).resolve()
        drive = prepare(build, root, driver, args, config)
        for name, content in inputs.items():
            (drive / name).write_bytes(content)
        env = dict(os.environ, HOME=str(root), SDL_AUDIODRIVER="dummy",
                   SDL_VIDEODRIVER="dummy")
        with (root / "host.log").open("wb") as log:
            proc = subprocess.Popen([dosbox, "-conf", str(root / "guest.conf"),
                                     "-fastlaunch", "-nomenu", "-nogui", "-exit"],
                                    cwd=root, env=env, stdout=log, stderr=subprocess.STDOUT)
            try:
                row = wait_for_guest(proc, drive)
            finally:
                if proc.poll() is None:
                    proc.terminate()
                    try:
                        proc.wait(timeout=1)
                    except subprocess.TimeoutExpired:
                        proc.kill()
                        proc.wait()
        logs = (root / "host.log").read_text(errors="replace")
        version = re.search(r"LOG: (DOSBox-X version .*)", logs)
        check(version and "Video dummy, Audio dummy" in logs, "Expected headless DOSBox-X")
        check("[Enhanced mode]" in logs, "Expected 386 enhanced mode")
        row["emulator"] = version[1]
        row["int_0d"] = logs.count("Illegal Unhandled Interrupt Called D\n")
        row["interrupts"] = sorted(set(re.findall(r"Illegal Unhandled Interrupt Called (\w+)", logs)))
        yield drive, row
