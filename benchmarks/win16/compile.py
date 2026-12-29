#!/usr/bin/env python3
"""Build the 16-bit driver with the original, locally installed Windows SDK."""
import argparse
import os
from pathlib import Path
import shutil
import subprocess
import tempfile


HERE = Path(__file__).resolve().parent
DEFAULT = Path.home() / "work/win31-build"


def compile_driver(build, output, dosbox):
    namebase = output.stem
    if namebase not in ("POSBENCH", "GDIBENCH"):
        raise ValueError("Use POSBENCH.EXE or GDIBENCH.EXE as output name")
    src = build / "d/WIN31"
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=output.parent, prefix="msc-") as scratch:
        scratch = Path(scratch)
        drive = scratch / "c"
        drive.mkdir()
        (drive / "TMP").mkdir()
        for origin, dest in [("DEV/TOOLS", "TOOLS"), ("CORE/INC", "INC"),
                             ("DEV/INC", "INCLUDE")]:
            shutil.copytree(src / origin, drive / dest)
        lib = drive / "LIB"
        lib.mkdir()
        for item in ("CORE/LIBW/LIBW.LIB", "DEV/LIB/SLIBCAW.LIB"):
            shutil.copyfile(src / item, lib / Path(item).name)
        for name in (namebase + ".C", namebase + ".DEF"):
            text = (HERE / name).read_text(encoding="ascii")
            (drive / name).write_bytes(text.replace("\n", "\r\n").encode("ascii"))
        bat = rf"""@echo off
set PATH=C:\TOOLS;Z:\
set LIB=C:\LIB
set INCLUDE=C:\INC;C:\INCLUDE
set TMP=C:\TMP
cl -c -AS -G2sw -Oas -W3 -Zpe {namebase}.C > BUILD.LOG
if errorlevel 1 goto done
link /NOE /NOD {namebase}.OBJ,{namebase}.EXE/al:16,{namebase}.MAP,LIBW SLIBCAW,{namebase}.DEF; >> BUILD.LOG
if errorlevel 1 goto done
echo OK > DONE.OK
:done
"""
        (drive / "BUILD.BAT").write_bytes(bat.replace("\n", "\r\n").encode())
        conf = scratch / "build.conf"
        conf.write_text(f"""[sdl]
output=surface
[dosbox]
memsize=32
fastbioslogo=true
startbanner=false
[cpu]
core=normal
cputype=486
cycles=max
[mixer]
nosound=true
[dos]
ver=5.0
lfn=false
xms=true
ems=true
umb=true
files=120
[autoexec]
mount c "{drive}"
C:
call BUILD.BAT
exit
""")
        env = dict(os.environ, HOME=str(scratch), SDL_AUDIODRIVER="dummy",
                   SDL_VIDEODRIVER="dummy")
        with output.with_suffix(".host.log").open("wb") as log:
            subprocess.run([dosbox, "-conf", str(conf), "-fastlaunch", "-nomenu",
                            "-nogui", "-exit"], cwd=scratch, env=env, stdout=log,
                           stderr=subprocess.STDOUT, timeout=45, check=True)
        trace = (drive / "BUILD.LOG").read_bytes().decode("cp437")
        output.with_suffix(".build.log").write_text(trace)
        print(trace)
        if not (drive / "DONE.OK").exists():
            raise SystemExit("Win16 compiler or linker failed")
        exe = drive / (namebase + ".EXE")
        data = exe.read_bytes()
        offset = int.from_bytes(data[60:64], "little")
        if data[:2] != b"MZ" or data[offset:offset+2] != b"NE":
            raise SystemExit("Compiler output is not a Windows NE executable")
        shutil.copyfile(exe, output)
        print(output, len(data), "bytes")


if __name__ == "__main__":
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--build", type=Path, default=DEFAULT)
    ap.add_argument("--output", type=Path, default=HERE / "out/POSBENCH.EXE")
    ap.add_argument("--dosbox", default=shutil.which("dosbox-x"))
    args = ap.parse_args()
    compile_driver(args.build.expanduser().resolve(), args.output.resolve(), args.dosbox)
