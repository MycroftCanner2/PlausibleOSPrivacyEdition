#!/usr/bin/env python3
"""Run the VGA tests and build the self-contained dist/Compare.html.

Run with python3 scripts/compare.py. Only the original PNGs and fresh outputs
from this test invocation are embedded. Cargo logs stay on the terminal.
"""

import base64
import csv
import hashlib
import json
import os
from pathlib import Path
import re
import struct
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
FIXTURES = ROOT / "tests/vga"
SCREENS = ROOT / "target/screens"
OUTPUT = ROOT / "dist/Compare.html"
# This table controls labels and ordering only. Discovery is file-based.
LABELS = {
    "Desktop": {
        "desktop_pointer": "Desktop with pointer",
        "stockvga": "Program Manager",
        "stockacc": "Accessories",
        "stockpit": "Tiled program groups",
        "stockstart": "StartUp group",
        "stockgames": "Games group",
        "stockgamesright": "Select next shortcut",
        "stockgamessol": "Solitaire shortcut properties",
        "stockgamesprops": "Minesweeper shortcut properties",
        "stocka": "Arranged accessories",
        "stockmax": "Maximized group",
        "stockbkg": "Minimized Program Manager",
        "stockrun2": "Run dialog",
        "stockexit": "Exit Windows",
        "stockfile": "File menu",
        "stockoptions": "Options menu",
        "stockwindow": "Window menu",
        "stockhelp": "Help menu",
        "stocksystem": "Group system menu",
    },
    "Applications": {
        "np": "Notepad",
        "npdirty": "Save changes",
        "calc": "Calculator",
        "sci": "Scientific calculator",
        "paint": "Paintbrush",
        "write": "Write",
        "cards": "Cardfile",
        "clip": "Clipboard Viewer",
        "ctrlres": "Control Panel",
        "packfull": "Object Packager",
        "pif": "PIF Editor",
        "print": "Print Manager",
        "recorder": "Recorder",
        "tty": "Terminal",
    },
    "Printer installed": {
        "printtty_npf10": "Notepad File menu",
        "printtty_pbfile": "Paintbrush File menu",
        "printtty_wfile": "Write File menu",
        "printtty_helpnpfile": "Help File menu",
    },
    "Multimedia": {
        "wavemedia": "Media Player",
        "waveplayerloaded": "Wave file loaded",
        "waveplayerscale": "Scale menu",
        "waveplayertime": "Time scale",
        "wavesound": "Sound Recorder",
        "waverec11": "11 kHz recording",
    },
    "On the desktop": {
        "stocknp": "Notepad",
        "stockcalculator": "Calculator",
        "stockpaint": "Paintbrush",
        "stockwm": "Write",
        "stockclip": "Clipboard Viewer",
        "stockcontrol": "Control Panel",
        "stockpif": "PIF Editor",
        "stockprint": "Print Manager",
    },
    "Window controls": {
        "stockparentsys": "Desktop system menu",
        "stockparenticon": "Minimized menu",
        "stockparenttask": "Task List",
        "stockparentmove": "Move outline",
        "stockparentupleft": "Move up and left",
        "stockparentmoved": "After moving",
        "stockparentsize": "Resize outline",
        "stocknpparentmove": "Move Notepad",
        "stocknpparentsize": "Resize Notepad",
        "stocknpsystem": "Notepad system menu",
        "stocknpswitch": "Switch from Notepad",
    },
    "Notepad controls": {
        "npsystem": "System menu",
        "npmaxsys": "Maximized menu",
        "npiconsys": "Minimized menu",
        "npmove": "Move outline",
        "npsize": "Resize outline",
        "npsizestart": "Start sizing",
        "npsizing": "Resize from top left",
        "nptaskmove": "Move Task List",
        "npswitch": "Task List",
    },
    "Program Manager": {
        "stocknew": "New",
        "stockgrp": "New group",
        "stocknpi": "New program item",
        "stockpropc": "Properties",
        "stockmove": "Move item",
        "stockcopy": "Copy item",
        "stockdel": "Delete confirmation",
        "stockdrop": "Move destination",
    },
    "Notepad": {
        "nptext": "Two lines of text",
        "npf10": "File menu",
        "npmenus": "Find",
        "nppage": "Page setup",
        "npwrap": "Word wrap",
        "npprint": "Printer message",
        "npswitchdown": "Task selection",
        "npswitchsys": "Task List menu",
        "npswitchtab": "Task List focus",
        "npswitchtab2": "Next button",
        "nptaskmoved": "Task List moved",
    },
    "Paintbrush": {
        "pbbrush": "Brush shapes",
        "painttab": "Keyboard focus",
        "pbbrushtab": "Brush via keyboard",
        "pbpick": "Pick menu",
        "pbpicktool": "Pick tool",
        "pbcolors": "Edit colors",
        "pbcolorstab": "Edit colors with Tab",
        "pbcursor": "Cursor position",
        "pbimagesecond": "Image size via keyboard",
        "pbpage": "Page setup",
        "pbzoomin": "Aim zoom",
        "pbzoomdone": "Magnified view",
        "pbzoomout": "Zoom out",
        "pbfile": "File menu",
        "pbopts": "Options menu",
        "pbimage": "Image attributes",
        "pbfnttab": "Typefaces",
    },
    "Write": {
        "wtype": "Two lines of text",
        "wruler": "Ruler",
        "wfilenoprinter": "File menu without a printer",
        "wmenu": "Menu bar",
        "wfind": "Find",
        "wreplace": "Replace",
        "wfonts": "Font",
        "wheader": "Header",
        "wfooter": "Footer",
        "windent": "Indents",
        "wtabs": "Tab stops",
        "wlayout": "Page layout",
        "wgo": "Go to page",
    },
    "Main utilities": {
        "pifstandard": "PIF standard mode",
        "pifadv": "PIF advanced settings",
        "ctrlresDeskMenus": "Settings menu",
        "ctrlresRight": "Next menu",
        "ctrlresMySound": "Sound",
        "ctrlresMyColor": "Colors",
        "ctrlresColorTuned": "Color palette",
    },
    "Calendar and Clock": {
        "cal": "Day view",
        "calm": "Month view",
        "calsave": "Saved appointment",
        "calday": "Day settings",
        "calalarm": "Alarm controls",
        "calmark": "Mark",
        "calremove": "Remove",
        "calshow": "Show",
        "calspecial": "Special time",
        "clock": "Clock",
        "clocka": "Analog display",
        "clockfont": "Clock font",
        "char": "Character Map",
    },
    "Control Panel": {
        "ctrlresActualMouse": "Mouse",
        "ctrlresDeskHost": "Desktop",
        "ctrlresDeskRepeat": "Desktop caret",
        "ctrlresDeskpats": "Edit pattern",
        "ctrlresSetupPastel": "Pastel scheme",
        "ctrlresMixer": "Color mixer",
    },
    "Windows Help": {
        "stockhelpcontents": "Program Manager Help",
        "stockhelpsearch": "Search for Help",
        "stockhelptab": "Keyboard selection",
        "stockhelptopic": "Selected topic",
        "stockhelpmin": "Minimized Help",
        "helpnp": "Notepad Help",
        "helpnphistory": "Notepad topic",
        "helpnptab": "Notepad keyboard focus",
        "helpnpfile": "File menu",
        "helpnpedit": "Edit menu",
        "helpnphmenu": "Help menu",
        "helpnpbook": "Bookmark key",
        "helpnpfirsthist": "First history entry",
        "helpnpcopy": "Copy",
        "helpnpdefine": "Define a bookmark",
        "helpcalcsearch": "Calculator search",
        "helpcalctopic": "Calculator topic",
        "helppaintsearch": "Paintbrush search",
        "helpnpsearch": "Notepad search",
        "helpnpsearchdate": "Search for date",
        "helpnpbookmark": "Bookmarks",
        "helpnphist": "History",
        "helpnpbutton": "Help buttons",
        "helphelp": "How to Use Help",
        "helpcalc": "Calculator Help",
        "helppaint": "Paintbrush Help",
    },
}


def fixtures():
    paths = {path.name[:-len("_clean.png")]: path
             for path in FIXTURES.glob("*_clean.png")}
    if not paths or "desktop_pointer" in paths:
        raise ValueError("The VGA fixture set is empty or ambiguous")
    paths["desktop_pointer"] = FIXTURES / "desktop_pointer.png"
    result = {}
    for key, path in paths.items():
        if not re.fullmatch(r"[a-zA-Z0-9_-]+", key):
            raise ValueError(f"Invalid fixture name {path.name!r}")
        result[key] = path.read_bytes()
    with (FIXTURES / "captures.tsv").open(encoding="utf-8", newline="") as f:
        records = list(csv.DictReader(f, delimiter="\t"))
    hashes = {row["file"]: row["sha256"] for row in records}
    if len(hashes) != len(records) or set(hashes) != {p.name for p in paths.values()}:
        raise ValueError("Reference manifest and original captures disagree")
    for key, data in result.items():
        if hashlib.sha256(data).hexdigest() != hashes[paths[key].name]:
            raise ValueError("Unexpected original capture bytes for " + key)
    return result


def stamp(path):
    try:
        stat = path.stat()
    except FileNotFoundError:
        return None
    return stat.st_ino, stat.st_mtime_ns, stat.st_ctime_ns, stat.st_size


def render(originals):
    paths = {key: SCREENS / f"{key}.png" for key in originals}
    before = {key: stamp(path) for key, path in paths.items()}
    command = ["cargo", "test", "--locked", "--test", "vga", "--", "--nocapture"]
    env = {**os.environ, "SAVE_SCREENS": "1", "CARGO_TERM_COLOR": "never"}
    run = subprocess.run(command, cwd=ROOT, env=env, stdout=subprocess.PIPE, text=True)
    print(run.stdout, end="")
    run.check_returncode()
    if not re.search(r"test result: ok\. [1-9]\d* passed; 0 failed; 0 ignored;", run.stdout):
        raise ValueError("Expected a complete, passing VGA test run")
    if fixtures() != originals:
        raise ValueError("VGA fixtures changed during testing. Run again")
    stale = [key for key, path in paths.items()
             if not path.is_file() or stamp(path) == before[key]]
    if stale:
        raise ValueError("Missing or stale renders for " + ", ".join(sorted(stale)))
    return {key: path.read_bytes() for key, path in paths.items()}


def embed(data, frame=True):
    if not data.startswith(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR") or not data.endswith(b"IEND\xaeB\x60\x82"):
        raise ValueError("Invalid or incomplete PNG")
    if frame and struct.unpack(">II", data[16:24]) != (640, 480):
        raise ValueError("Expected a full 640 by 480 frame")
    return "data:image/png;base64," + base64.b64encode(data).decode("ascii")


def report(originals, renders):
    items = []
    remaining = set(originals)

    def add(key, group, title):
        items.append(dict(key=key, group=group, title=title,
                          original=embed(originals[key]), rust=embed(renders[key])))

    for group, labels in LABELS.items():
        for key, title in labels.items():
            if key in remaining:
                remaining.remove(key)
                add(key, group, title)
    for key in sorted(remaining):
        group = "Windows Help" if "help" in key else "More captures"
        add(key, group, key.replace("_", " ").replace("-", " ").title())
    template = Path(__file__).with_suffix(".html").read_text(encoding="utf-8")
    logo = embed((ROOT / "assets/brand/Janus.png").read_bytes(), frame=False)
    payload = json.dumps(items, separators=(",", ":")).replace("<", r"\u003c")
    return template.replace("{{JANUS}}", logo).replace("{{FRAMES}}", payload)


def main():
    originals = fixtures()
    page = report(originals, render(originals))
    OUTPUT.parent.mkdir(exist_ok=True)
    OUTPUT.write_text(page, encoding="utf-8")
    print(f"Wrote dist/Compare.html with {len(originals)} fresh pairs.")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, subprocess.CalledProcessError) as exc:
        sys.exit(f"Comparison build failed: {exc}")
