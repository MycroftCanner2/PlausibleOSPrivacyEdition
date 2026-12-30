#!/usr/bin/env python3
"""Integration regression: run only on an empty test X server with TWM."""
import argparse
import os
from pathlib import Path
import subprocess
import sys
import time

from Xlib import X, Xatom, display


def wait_managed(window, root):
    deadline = time.monotonic() + 5
    while time.monotonic() < deadline:
        parent = window.query_tree().parent
        if parent != root and window.get_attributes().map_state == X.IsViewable:
            return parent
        time.sleep(0.05)
    raise AssertionError("Test window was not managed by TWM")


def bounds(window):
    g = window.get_geometry()
    return (g.x, g.y, g.width + 2 * g.border_width, g.height + 2 * g.border_width)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--display", required=True, help="Empty, separate test X display")
    args = parser.parse_args()
    assert os.environ.get("DISPLAY") == args.display
    connection = display.Display(args.display)
    try:
        screen = connection.screen()
        root = screen.root
        size = root.get_geometry()
        browser = root.create_window(size.width - 40, size.height - 30,
                                    size.width + 300, size.height + 200, 0,
                                    screen.root_depth, X.InputOutput, X.CopyFromParent)
        browser.set_wm_class("Navigator", "librewolf")
        browser.set_wm_name("Synthetic Mozilla browser")
        browser.set_wm_normal_hints(flags=(1 << 0) | (1 << 1) | (1 << 4),
                                   min_width=320, min_height=240)
        wm_type = connection.intern_atom("_NET_WM_WINDOW_TYPE")
        browser.change_property(wm_type, Xatom.ATOM, 32,
                                [connection.intern_atom("_NET_WM_WINDOW_TYPE_NORMAL")])
        browser.map()
        connection.sync()
        frame = wait_managed(browser, root)
        before = bounds(frame)
        assert before[0] + before[2] > size.width or before[1] + before[3] > size.height
        dialog = root.create_window(20, 20, 250, 130, 0,
                                   screen.root_depth, X.InputOutput, X.CopyFromParent)
        dialog.set_wm_class("Navigator", "librewolf")
        dialog.set_wm_transient_for(browser)
        dialog.set_wm_name("Synthetic transient dialog")
        dialog.change_property(wm_type, Xatom.ATOM, 32,
                               [connection.intern_atom("_NET_WM_WINDOW_TYPE_DIALOG")])
        dialog.map()
        connection.sync()
        dialog_frame = wait_managed(dialog, root)
        dialog_before = bounds(dialog_frame)
        helper = Path(__file__).with_name("fit-window.py")
        subprocess.run([sys.executable, str(helper)], check=True, timeout=4)
        assert bounds(frame) == (0, 0, size.width, size.height), bounds(frame)
        assert bounds(dialog_frame) == dialog_before
        # Fitting a second time must not toggle or restore the old size.
        subprocess.run([sys.executable, str(helper)], check=True, timeout=4)
        assert bounds(frame) == (0, 0, size.width, size.height)
        print(f"{size.width}x{size.height}: {before} -> {bounds(frame)}; dialog unchanged")
        browser.destroy()
        dialog.destroy()
        connection.sync()
    finally:
        connection.close()


if __name__ == "__main__":
    main()
