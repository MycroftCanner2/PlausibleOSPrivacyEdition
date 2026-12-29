#!/usr/bin/env python3
"""Reproduce the source-built Windows 3.1 vs native ARM64 CPU measurements."""

import argparse
import datetime as dt
import hashlib
import json
from pathlib import Path
import platform
import random
import shutil
import subprocess
import tempfile
import time

from fixture import bitmap
from guest import boot, check, validate_app
import viewport
from win16.compile import compile_driver

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
WORK = ROOT / "target/posbench"
NATIVE = ROOT / "target/release/examples/benchmark"
FRAMES = 128
MODES = ("NP", "PAINT", "GDI")
PROFILES = {
    "fixed": dict(core="normal", cycles="60000", switch="/3", fpu="true"),
    "max": dict(core="normal", cycles="max", switch="/3", fpu="true"),
    "dynamic": dict(core="dynamic", cycles="max", switch="/3", fpu="true"),
    "high": dict(core="normal", cycles="400000", switch="/3", fpu="true"),
    "high_dynamic": dict(core="dynamic", cycles="400000", switch="/3", fpu="true"),
}
SEED = 310103
BINARIES = ("NOTEPAD.EXE", "PBRUSH.EXE", "PBRUSH.DLL", "CALC.EXE", "SYSTEM/GDI.EXE",
            "SYSTEM/KRNL386.EXE", "SYSTEM/USER.EXE", "SYSTEM/VGA.DRV", "SYSTEM/WIN386.EXE")


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def output(*cmd):
    return subprocess.check_output(cmd, cwd=ROOT, text=True).strip()


def provenance(build, drivers, fixture):
    win = build / "boot.clean/WINDOWS"
    tree = build / "d/WIN31"
    sysfiles = tree / "BUILD/NODEBUG"
    version = (tree / "CORE/INC/VERSION.H").read_text(encoding="latin1")
    check("3,10,0,103" in version, "Unexpected Windows build")
    hashes = {}
    for name in BINARIES:
        path = win / name
        hashes[name] = digest(path)
        check(hashes[name] == digest(sysfiles / path.name), f"{name} differs from NODEBUG")
    for name in ("WIN87EM.DLL", "NOMOUSE.DRV"):
        hashes["SYSTEM/" + name] = digest(sysfiles / name)
    hashes["WIN.COM"] = digest(win / "WIN.COM")
    check(platform.system() == "Darwin" and platform.machine() == "arm64", "Run on Apple Silicon")
    check("arm64" in output("file", str(NATIVE)), "Expected an ARM64 benchmark")
    files = [*drivers.values(), NATIVE, *(fixture / f for f in ("BENCH.BMP", "SCENE.DIB", "STEPS.BIN"))]
    code = [HERE / name for name in ("run.py", "guest.py", "guest.conf", "viewport.py", "fixture.py")]
    code += list((HERE / "win16").glob("*.*"))
    code += [ROOT / "examples/benchmark.rs", ROOT / "examples/benchmark/viewport.rs"]
    return {
        "harness_sha256": {str(f.relative_to(ROOT)): digest(f) for f in sorted(code) if f.is_file()},
        "utc": dt.datetime.now(dt.timezone.utc).isoformat(timespec="seconds"),
        "chip": output("sysctl", "-n", "machdep.cpu.brand_string"),
        "arch": platform.machine(), "macos": output("sw_vers", "-productVersion"),
        "rustc": output("rustc", "--version"), "python": platform.python_version(),
        "revision": output("git", "rev-parse", "HEAD"),
        "app_tree": output("git", "rev-parse", "HEAD:src"),
        "windows": "3.10.0.103 NODEBUG source build", "windows_sha256": hashes,
        "sha256": {f.name: digest(f) for f in files},
        "profiles": PROFILES, "seed": SEED, "frames": FRAMES,
    }


def native(mode, folder, executable=NATIVE):
    arg = folder / "BENCH.BMP" if mode == "PAINT" else folder
    if mode == "GDI":
        for f in ("FRAME.IDX", "PROBES.IDX"):
            (folder / f).unlink(missing_ok=True)
    label, ns = output(str(executable), mode, str(arg)).split()
    check(label == mode and int(ns) > 0, f"Bad native result {label} {ns}")
    row = {"ns": int(ns)}
    if mode == "GDI":
        row["image"] = viewport.verify(folder, FRAMES, native=True)
    return row


def guest(build, dosbox, drivers, inputs, mode, profile):
    gdi = mode == "GDI"
    driver = drivers["GDI" if gdi else "APP"]
    with boot(build, dosbox, driver, "" if gdi else mode, PROFILES[profile],
              inputs if gdi or mode == "PAINT" else {}) as (drive, row):
        data = row["result"]
        if gdi:
            check(data.get("MODE") == mode and data.get("PHASE") == "done"
                  and data.get("PASS") == "1" and data.get("OBSERVED") == "320x200"
                  and int(data["ITERATIONS"]) == int(data["PROBES"]) == FRAMES
                  and int(data["ACTIONS"]) == FRAMES * 3, f"GDI failed: {data}")
            row["image"] = viewport.verify(drive, FRAMES)
        else:
            validate_app(mode, data)
        if mode != "CALC":
            check(set(row["interrupts"]) <= {"68", "5C"}, f"Unexpected interrupt: {row}")
        return row


def schedule(rounds, control=False):
    rng = random.Random(SEED)
    for r in range(rounds + 1):
        tasks = [(m, host) for m in MODES for host in ("native", *PROFILES)]
        tasks += [("EMPTY", host) for host in PROFILES]
        if control:
            tasks += [(m, "control") for m in MODES]
        rng.shuffle(tasks)
        for mode, host in tasks:
            yield r, mode, host


def run(build, dosbox, rounds, outfile, control=None):
    check(rounds > 0, "Need at least one measured round")
    check(not outfile.exists(), "Output exists. Choose a new filename.")
    check(shutil.which(dosbox) is not None, "Install DOSBox-X first")
    check(not output("git", "status", "--porcelain", "--", "src", "assets", "Cargo.toml",
                     "Cargo.lock"), "Commit program changes before measuring")
    WORK.mkdir(parents=True, exist_ok=True)
    drivers = {"APP": WORK / "POSBENCH.EXE", "GDI": WORK / "GDIBENCH.EXE"}
    for path in drivers.values():
        compile_driver(build, path, dosbox)
    subprocess.run(["cargo", "build", "--locked", "--release", "--target-dir", str(ROOT / "target"),
                    "--example", "benchmark"],
                   check=True, cwd=ROOT)
    with tempfile.TemporaryDirectory(dir=WORK) as folder:
        folder = Path(folder)
        viewport.make(folder, FRAMES)
        (folder / "BENCH.BMP").write_bytes(bitmap())
        inputs = {f.name: f.read_bytes() for f in folder.iterdir()}
        meta = provenance(build, drivers, folder)
        if control:
            revision = (control / "revision").read_text().strip()
            check(output("git", "rev-parse", "--verify", revision) == revision,
                  "Unknown control revision")
            check("arm64" in output("file", str(control / "benchmark")), "Expected ARM64 control")
            meta["control"] = {"revision": revision, "sha256": digest(control / "benchmark"),
                               "app_tree": output("git", "rev-parse", revision + ":src")}
        # Check arithmetic separately. The local replacement for WIN87EM.DLL
        # has no FWAIT handler. Do not use those results as performance data.
        calc = guest(build, dosbox, drivers, {}, "CALC", "fixed")
        native("CALC", folder)
        meta["calc_diagnostic"] = {"win16": calc["result"]["OBSERVED"].strip(),
                                   "native": "579.", "int_0d": calc["int_0d"]}
        meta["rounds"] = rounds
        meta["emulator"] = calc["emulator"]
        outfile.parent.mkdir(parents=True, exist_ok=True)
        part = outfile.with_suffix(".partial.jsonl")
        rows = []
        start = time.monotonic()
        with part.open("x") as log:
            print(json.dumps(meta), file=log, flush=True)
            for r, mode, host in schedule(rounds, bool(control)):
                if host == "control":
                    row = native(mode, folder, control / "benchmark")
                elif host == "native":
                    row = native(mode, folder)
                else:
                    row = guest(build, dosbox, drivers, inputs, mode, host)
                    check(row.pop("emulator") == meta["emulator"], "Emulator changed")
                row.update(round=r, mode=mode, host=host)
                rows.append(row)
                print(json.dumps(row), file=log, flush=True)
                print(f"{time.monotonic()-start:6.1f}s  {r:2d}/{rounds}  {host:7s} "
                      f"{mode:6s} {row['ns']/1e6:9.3f} ms", flush=True)
        with outfile.open("x") as out:
            json.dump({"meta": meta, "rows": rows}, out, indent=2)
            out.write("\n")
        part.unlink()


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--build", type=Path, default=Path.home() / "work/win31-build")
    p.add_argument("--rounds", type=int, default=15)
    p.add_argument("--dosbox", default="dosbox-x")
    p.add_argument("--control", type=Path, help="directory with prior benchmark and revision")
    p.add_argument("--output", type=Path, default=WORK / "measurements.json")
    args = p.parse_args()
    run(args.build.expanduser().resolve(), args.dosbox, args.rounds, args.output.resolve(), args.control)
